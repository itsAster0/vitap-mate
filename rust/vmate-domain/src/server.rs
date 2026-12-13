//! Server account, connected apps, access keys, live subscription topics and proof connectivity.

use std::fmt;

use serde::Deserialize;

use crate::policy::handover_board::{HandoverAsker, KeyKind};

const REDACTED: &str = "[REDACTED]";

/// Live server subscription topics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum LiveTopic {
    Account,
    MailInbox,
    SessionRequests,
    SignIns,
    Feedback,
    Community,
}

impl LiveTopic {
    /// True for topics that follow a public query without sign-in, feature flags or JWT renewal.
    pub const fn is_public(self) -> bool {
        matches!(self, Self::Community)
    }
}

/// Why a live subscription failed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum LiveError {
    Transient,
    NoIdentity { message: String },
    Stopped { message: String },
}

/// Network capabilities checked before starting a background TLSNotary account proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ProofConnectivity {
    pub unmetered: bool,
    pub validated: bool,
    pub cellular: bool,
}

impl ProofConnectivity {
    /// Unmetered networks always qualify; validated non-cellular networks qualify; validated
    /// cellular networks qualify only when `allow_cellular` (`ProofOnCellular`) is enabled.
    pub const fn allows_proof(self, allow_cellular: bool) -> bool {
        self.unmetered || (self.validated && (!self.cellular || allow_cellular))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ServerSignIn {
    pub at: i64,
    pub by_server: bool,
    pub outcome: SignInOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum SignInOutcome {
    SignedIn,
    Failed { reason: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct LinkedPhone {
    pub id: String,
    pub label: Option<String>,
    pub added_at: i64,
    pub seen_at: i64,
    pub this_phone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct VaultOptions {
    pub always_use_vault: bool,
    pub phone_wait_secs: u32,
    pub vault_ttl_secs: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct MailPhone {
    pub id: String,
    pub label: Option<String>,
    pub added_at: i64,
    pub seen_at: i64,
    pub this_phone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ServerDevice {
    Unregistered {
        label: String,
    },
    Registered {
        id: String,
        label: String,
        push_token: bool,
        registered_at: Option<i64>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum SessionSource {
    Phone,
    Server,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ServerSession {
    None,
    Saved { at: i64, by: SessionSource },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct SavedVault {
    pub at: i64,
    pub expires_at: Option<i64>,
    pub gmail: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ServerStorage {
    Off,
    SessionOnly {
        session: ServerSession,
    },
    OfflineSignIn {
        session: ServerSession,
        vault: SavedVault,
        options: VaultOptions,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ServerLink {
    Unlinked,
    Linked { phones: Vec<LinkedPhone> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ServerAccount {
    pub registration_number: String,
    pub created_at: Option<i64>,
    pub semester_id: Option<String>,
    pub link: ServerLink,
    pub storage: ServerStorage,
    pub forwarding: bool,
    pub credentials_rejected_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct SessionRequest {
    pub request_id: String,
    pub asked_at: Option<i64>,
    pub expires_at: i64,
    pub want_credentials: bool,
    pub asker: Option<HandoverAsker>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct KeyUse {
    pub at: i64,
    pub via: KeyKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct AccessKey {
    pub id: String,
    pub label: String,
    pub kind: KeyKind,
    pub outings: bool,
    pub session: bool,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub uses: Vec<KeyUse>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum KeyOwner {
    Phone {
        id: String,
        label: Option<String>,
        seen_at: i64,
    },
    Unlinked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct KeyPhone {
    pub owner: KeyOwner,
    pub keys: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum ServerPush {
    Token,
    NoToken,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct ConnectedApps {
    pub linked: bool,
    pub keys: Vec<AccessKey>,
    pub elsewhere: Vec<KeyPhone>,
    pub storage: ServerStorage,
    pub semester_id: Option<String>,
    pub push: ServerPush,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct PairApp {
    pub name: String,
    pub host: String,
}

/// Newly created access key (`key` is shown once and redacted in `Debug`).
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct NewKey {
    pub id: String,
    pub key: String,
    pub mcp_url: String,
}

impl fmt::Debug for NewKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewKey")
            .field("id", &self.id)
            .field("key", &REDACTED)
            .field("mcp_url", &self.mcp_url)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_key_redacts_secret_in_debug() {
        let new_key = NewKey {
            id: "k1".into(),
            key: "vmate_secret_key_abc".into(),
            mcp_url: "https://vmate.aster0.dev/mcp".into(),
        };
        assert!(!format!("{new_key:?}").contains("vmate_secret_key_abc"));
    }

    #[test]
    fn proof_connectivity_rules() {
        let cellular = ProofConnectivity {
            unmetered: false,
            validated: true,
            cellular: true,
        };
        assert!(!cellular.allows_proof(false));
        assert!(cellular.allows_proof(true));

        let unmetered = ProofConnectivity {
            unmetered: true,
            validated: false,
            cellular: true,
        };
        assert!(unmetered.allows_proof(false));

        let wifi = ProofConnectivity {
            unmetered: false,
            validated: true,
            cellular: false,
        };
        assert!(wifi.allows_proof(false));

        let unvalidated = ProofConnectivity {
            unmetered: false,
            validated: false,
            cellular: false,
        };
        assert!(!unvalidated.allows_proof(true));
    }
}
