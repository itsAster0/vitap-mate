//! This install as the server knows it: an Ed25519 seed that signs `signed` calls
//! (`vmate_shared::device_sig`; the server's id for it is derived from its key), the X25519 key
//! forwarded OTPs are sealed to, the refresh token `auth:token` gave it, and the FCM token. All in
//! `device.json`; nothing of it is ever logged. Calls go through [`crate::remote::backend`].

use std::sync::{MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tracing::{info, warn};
use vmate_shared::{device_sig, mail_seal};

use crate::remote::backend::Jwt;
use crate::remote::backend::Kind;
use crate::remote::backend::auth::StoredJwt;
use crate::remote::backend::identity::{Refresh, StoredRefresh};
use crate::{Core, traced};
use vmate_domain::foundations::secret::SecretString;
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::server_code::ServerCode;

pub(crate) const FILE: &str = "device.json";

/// In-memory device keys and tokens; secrets zeroize on drop and redact in `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Device {
    pub(crate) seed: SecretString,
    pub(crate) seal_secret: SecretString,
    pub(crate) seal_key: String,
    pub(crate) refresh: Option<Refresh>,
    /// The last JWT `auth:token` gave, so a restart goes with it instead of asking again.
    pub(crate) jwt: Option<Jwt>,
    push_token: Option<SecretString>,
    /// Seconds to add to this phone's clock, learnt from a `stale_time` answer.
    pub(crate) clock_offset: i64,
}

/// On-disk JSON shape of `device.json`, kept backward-compatible with older installs.
#[derive(Serialize, Deserialize)]
pub(crate) struct StoredDevice {
    pub(crate) seed: String,
    pub(crate) seal_secret: String,
    pub(crate) seal_key: String,
    #[serde(default)]
    pub(crate) refresh: Option<StoredRefresh>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) jwt: Option<StoredJwt>,
    #[serde(default)]
    pub(crate) push_token: Option<String>,
    #[serde(default)]
    pub(crate) clock_offset: i64,
}

impl From<StoredDevice> for Device {
    fn from(stored: StoredDevice) -> Self {
        Self {
            seed: SecretString::from(stored.seed),
            seal_secret: SecretString::from(stored.seal_secret),
            seal_key: stored.seal_key,
            refresh: stored.refresh.map(Refresh::from),
            jwt: stored.jwt.map(Jwt::from),
            push_token: stored.push_token.map(SecretString::from),
            clock_offset: stored.clock_offset,
        }
    }
}

impl From<&Device> for StoredDevice {
    fn from(device: &Device) -> Self {
        Self {
            seed: device.seed.expose().to_owned(),
            seal_secret: device.seal_secret.expose().to_owned(),
            seal_key: device.seal_key.clone(),
            refresh: device.refresh.as_ref().map(StoredRefresh::from),
            jwt: device.jwt.as_ref().map(StoredJwt::from),
            push_token: device.push_token.as_ref().map(|t| t.expose().to_owned()),
            clock_offset: device.clock_offset,
        }
    }
}

#[derive(Debug)]
pub(crate) enum EdgeError {
    Offline,
    Status { code: ServerCode, message: String },
}

impl EdgeError {
    /// The code as the server spelt it ("offline" with no answer), for the logs.
    pub(crate) fn code(&self) -> &str {
        match self {
            Self::Offline => "offline",
            Self::Status { code, .. } => code.as_str(),
        }
    }

    /// The server's code; None offline.
    pub(crate) fn server_code(&self) -> Option<&ServerCode> {
        match self {
            Self::Offline => None,
            Self::Status { code, .. } => Some(code),
        }
    }

    /// Whether the server answered with `code`.
    pub(crate) fn is(&self, code: &ServerCode) -> bool {
        matches!(self, Self::Status { code: got, .. } if got == code)
    }

    /// What the server said, for the student.
    pub(crate) fn message(&self) -> &str {
        match self {
            Self::Offline => {
                "Can't reach Vitap Mate right now. Check your internet connection and try again."
            }
            Self::Status { message, .. } => message,
        }
    }
}

impl From<EdgeError> for CoreError {
    fn from(error: EdgeError) -> Self {
        match error {
            EdgeError::Offline => Self::Offline,
            EdgeError::Status {
                code: ServerCode::NotInvited,
                message,
            } => Self::NotInvited { reason: message },
            EdgeError::Status { message, .. } => Self::Other { reason: message },
        }
    }
}

impl Core {
    /// This install's keys, made on first use.
    pub(crate) fn device(&self) -> Device {
        let mut kept = self.kept_device();
        if let Some(device) = &*kept {
            return device.clone();
        }
        let (seal_secret, seal_key) = mail_seal::generate_keypair();
        let device = Device {
            seed: SecretString::from(device_sig::generate_seed()),
            seal_secret: SecretString::from(seal_secret),
            seal_key,
            refresh: None,
            jwt: None,
            push_token: None,
            clock_offset: 0,
        };
        self.write_plain(FILE, &StoredDevice::from(&device));
        info!("device keys made");
        *kept = Some(device.clone());
        device
    }

    /// `device.json` as last read or written, read on first use; the guard holds the file's lock.
    fn kept_device(&self) -> MutexGuard<'_, Option<Device>> {
        let mut kept = self
            .shared
            .locks
            .device
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if kept.is_none() {
            *kept = self.read::<StoredDevice>(FILE).map(Device::from);
        }
        kept
    }

    pub(crate) fn keep_jwt(&self, jwt: Option<Jwt>) {
        self.update_device_or_create(false, |d| d.jwt = jwt);
    }

    /// Updates both `refresh` and `jwt` in a single atomic write of `device.json`.
    pub(crate) fn keep_refresh_and_jwt(&self, refresh: Option<Refresh>, jwt: Option<Jwt>) {
        let create = refresh.is_some() || jwt.is_some();
        self.update_device_or_create(create, |d| {
            d.refresh = refresh;
            d.jwt = jwt;
        });
    }

    fn update_device(&self, change: impl FnOnce(&mut Device)) {
        self.update_device_or_create(false, change);
    }

    fn update_device_or_create(&self, create: bool, change: impl FnOnce(&mut Device)) {
        let mut kept = self.kept_device();
        let (mut next, created) = match &*kept {
            Some(device) => (device.clone(), false),
            None if create => {
                let (seal_secret, seal_key) = mail_seal::generate_keypair();
                (
                    Device {
                        seed: SecretString::from(device_sig::generate_seed()),
                        seal_secret: SecretString::from(seal_secret),
                        seal_key,
                        refresh: None,
                        jwt: None,
                        push_token: None,
                        clock_offset: 0,
                    },
                    true,
                )
            }
            None => return,
        };
        change(&mut next);
        if !created && kept.as_ref() == Some(&next) {
            return;
        }
        if let Err(error) = self.try_write_plain(FILE, &StoredDevice::from(&next)) {
            warn!(file = FILE, %error, "not saved");
            return;
        }
        if created {
            info!("device keys made");
        }
        *kept = Some(next);
    }

    /// This install's id on the server (derived from its key) and whether it has an FCM token.
    pub(crate) fn registration(&self) -> (String, bool) {
        let device = self.device();
        let key = device_sig::public_key(device.seed.expose()).unwrap_or_default();
        let id = device_sig::device_id(&key).unwrap_or_default();
        (id, device.push_token.is_some())
    }

    /// Keeps (or, None, drops) the refresh token. Clearing it does not create `device.json` if
    /// none exists yet.
    pub(crate) fn keep_refresh(&self, refresh: Option<Refresh>) {
        self.update_device_or_create(refresh.is_some(), |d| d.refresh = refresh);
    }

    /// Current unix time in seconds adjusted for the server's clock (`unix_now() + clock_offset`).
    pub(crate) fn server_now(&self) -> i64 {
        self.shared
            .unix_now()
            .saturating_add(self.device().clock_offset)
    }

    pub(crate) fn set_clock_offset(&self, offset: i64) {
        self.device();
        self.update_device(|d| d.clock_offset = offset);
    }

    /// `device` for `auth:token`: what the server keeps about this install.
    pub(crate) fn device_info(&self) -> Value {
        let device = self.device();
        let mut info = json!({
            "sealKey": device.seal_key,
            "platform": std::env::consts::OS,
            "label": crate::remote::server::label(&self.shared),
        });
        if let Some(token) = &device.push_token {
            crate::json_set(&mut info, "fcmToken", json!(token.expose()));
        }
        info
    }
}

impl Core {
    /// Saves the FCM token and sends it to the server once this install has an identity there.
    pub async fn set_push_token(&self, flow: String, token: String) -> Result<(), CoreError> {
        traced("set_push_token", &flow, async {
            self.device();
            self.update_device(|d| d.push_token = Some(SecretString::from(token.clone())));
            if !self.feature_flags().connected_apps || !self.has_convex_backend() {
                return Ok(());
            }
            let body = json!({ "fcmToken": token });
            match self
                .device_call(&flow, Kind::Mutation, "devices:update", body)
                .await
            {
                // Sent with the device at the next `auth:token`.
                Err(error) if error.is(&ServerCode::Unauthenticated) => Ok(()),
                sent => sent.map(drop).map_err(CoreError::from),
            }
        })
        .await
    }
}

#[cfg(test)]
mod tests;
