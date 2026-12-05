//! What the edge and the engine say to each other. The engine does VTOP
//! work and holds the vault key; the edge holds everything else. Every
//! call carries `Authorization: Bearer <INTERNAL_TOKEN>`.

use serde::{Deserialize, Serialize};

/// Engine: whose session this is, or whether a cached one still works.
pub const SESSION: &str = "/engine/session";
/// Engine: seals saved credentials for an account.
pub const SEAL: &str = "/engine/seal";
/// Engine: one step of a sign-in with saved credentials (first step with a
/// sealed vault, or resumed with a mailed OTP and sealed pending state).
pub const LOGIN: &str = "/engine/login";
/// Engine: the mailbox owner hash of a proved registration number, keyed by
/// `VAULT_KEY`: `{registrationNumber}` -> `{ownerHash}`.
pub const OWNER_HASH: &str = "/engine/owner-hash";
/// Engine: evicts the MCP server's in-memory session and key caches for the
/// given SHA-256 hex key hashes.
pub const MCP_EVICT: &str = "/engine/mcp/evict";

/// Either fresh cookies from a client, or an account's cached session.
///
/// Custom `Debug` redacts `cookies` and `sealed_session` so session material never lands in logs.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCheck {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cookies: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sealed_session: Option<String>,
    /// The account a sealed session belongs to (its seal is bound to it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Whether to seal and return `sealedSession`; omitted defaults to `true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seal: Option<bool>,
}

impl std::fmt::Debug for SessionCheck {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SessionCheck")
            .field("cookies", &self.cookies.as_ref().map(|_| "<redacted>"))
            .field(
                "sealed_session",
                &self.sealed_session.as_ref().map(|_| "<redacted>"),
            )
            .field("account", &self.account)
            .field("seal", &self.seal)
            .finish()
    }
}

/// Request body of [`MCP_EVICT`]: SHA-256 hex hashes of access keys whose RAM
/// cache entries should be dropped immediately.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpEvict {
    pub key_hashes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    /// VTOP accepts the session.
    Valid,
    /// VTOP rejects it, or a sealed one no longer opens.
    Expired,
    /// VTOP could not be asked.
    Unknown,
}

/// No `Debug`: it holds cookies.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionChecked {
    pub status: SessionStatus,
    /// Whose session it is, when `Valid`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registration_number: Option<String>,
    /// The `Cookie` header, when `Valid`, or `Unknown` for a cached one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cookies: Option<String>,
    /// The CSRF token that goes with [Self::cookies], when the session has
    /// one (a cached session does; bare cookies do not).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub csrf_token: Option<String>,
    /// The session sealed for caching, when `Valid`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sealed_session: Option<String>,
    /// The student's mailbox owner hash, when `Valid`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_hash: Option<String>,
}

/// No `Debug`: it holds a password.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SealVault {
    pub account: String,
    pub username: String,
    pub password: String,
    /// Gmail access, so the engine can read the OTP itself when the
    /// student has no forwarding address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gmail: Option<GmailGrant>,
    /// The OTP auto-fill picked on the phone; none from older phones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub otp: Option<OtpMethod>,
}

/// Where the engine reads the sign-in code: the forwarding address or Gmail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OtpMethod {
    Forwarding,
    Gmail,
}

/// A Gmail refresh token and the OAuth client it was issued to: the app's
/// own on phones (no secret), the student's own on desktop. Vaults sealed
/// by the old bridge spell the fields in snake_case.
/// No `Debug`: it holds the refresh token and maybe a client secret.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GmailGrant {
    #[serde(alias = "refresh_token")]
    pub refresh_token: String,
    #[serde(alias = "client_id")]
    pub client_id: String,
    #[serde(
        default,
        alias = "client_secret",
        skip_serializing_if = "Option::is_none"
    )]
    pub client_secret: Option<String>,
    /// Trash the OTP email once read; otherwise it is only marked read.
    #[serde(default, alias = "delete_after_reading")]
    pub delete_after_reading: bool,
}

impl GmailGrant {
    /// The grant with its fields trimmed, or `None` when it cannot be
    /// used at all.
    pub fn usable(self) -> Option<Self> {
        let refresh_token = self.refresh_token.trim().to_string();
        let client_id = self.client_id.trim().to_string();
        if refresh_token.is_empty() || client_id.is_empty() {
            return None;
        }
        Some(Self {
            refresh_token,
            client_id,
            client_secret: self
                .client_secret
                .map(|secret| secret.trim().to_string())
                .filter(|secret| !secret.is_empty()),
            delete_after_reading: self.delete_after_reading,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SealedVault {
    pub sealed_vault: String,
}

/// Request body of [`OWNER_HASH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnerHashRequest {
    pub registration_number: String,
}

/// Response body of [`OWNER_HASH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnerHashResponse {
    pub owner_hash: String,
}

/// One step of a sign-in with saved credentials (`POST /engine/login`): the
/// first (`sealed_vault`, and whether the student has a forwarding address),
/// or the next with the mailed `otp` (`sealed_state` from
/// [`LoginStepped::OtpNeeded`]). No `Debug`: it holds a sealed vault/state
/// and OTP.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginStep {
    pub account: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sealed_vault: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forwarding: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sealed_state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub otp: Option<String>,
}

/// No `Debug`: `Ok` holds cookies.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum LoginOutcome {
    #[serde(rename_all = "camelCase")]
    Ok {
        cookies: String,
        sealed_session: String,
        /// The session's CSRF token, which the app needs to use it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        csrf_token: Option<String>,
    },
    /// VTOP rejected the saved username or password.
    InvalidCredentials,
    /// The saved credentials belong to someone else, or no longer open.
    VaultUnusable,
    /// No forwarding address and no Gmail access, so the OTP cannot be
    /// read.
    ForwardingRequired,
    /// Google refused the saved Gmail access. `sealed_vault` is the same
    /// credentials without it, to keep in place of the old ones.
    #[serde(rename_all = "camelCase")]
    GmailRevoked { sealed_vault: String },
    /// Anything else; the credentials may still be good.
    #[serde(rename_all = "camelCase")]
    Failed {
        /// Structured `snake_case` error code; absent on older wire payloads.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
        reason: String,
    },
}

/// Wire response of `POST /engine/login` (matches `backend/convex/logins.ts`'s
/// `steppedValidator`). Internally tagged by `status` — never `#[serde(untagged)]`.
/// No `Debug`: `Ok` holds cookies.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum LoginStepped {
    #[serde(rename_all = "camelCase")]
    Ok {
        cookies: String,
        sealed_session: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        csrf_token: Option<String>,
    },
    InvalidCredentials,
    VaultUnusable,
    ForwardingRequired,
    #[serde(rename_all = "camelCase")]
    GmailRevoked {
        sealed_vault: String,
    },
    #[serde(rename_all = "camelCase")]
    Failed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
        reason: String,
    },
    #[serde(rename_all = "camelCase")]
    OtpNeeded {
        /// Pending sign-in state, sealed to the account.
        sealed_state: String,
        /// Only mail sent from then on (unix seconds) can hold the code.
        since: u64,
    },
}

impl From<LoginOutcome> for LoginStepped {
    fn from(outcome: LoginOutcome) -> Self {
        match outcome {
            LoginOutcome::Ok {
                cookies,
                sealed_session,
                csrf_token,
            } => Self::Ok {
                cookies,
                sealed_session,
                csrf_token,
            },
            LoginOutcome::InvalidCredentials => Self::InvalidCredentials,
            LoginOutcome::VaultUnusable => Self::VaultUnusable,
            LoginOutcome::ForwardingRequired => Self::ForwardingRequired,
            LoginOutcome::GmailRevoked { sealed_vault } => Self::GmailRevoked { sealed_vault },
            LoginOutcome::Failed { code, reason } => Self::Failed { code, reason },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_outcomes_are_tagged() {
        let ok = LoginOutcome::Ok {
            cookies: "A=1".into(),
            sealed_session: "s".into(),
            csrf_token: Some("t".into()),
        };
        assert_eq!(
            serde_json::to_value(&ok).unwrap(),
            serde_json::json!({"status": "ok", "cookies": "A=1", "sealedSession": "s", "csrfToken": "t"})
        );
        let legacy_failed: LoginOutcome =
            serde_json::from_value(serde_json::json!({"status": "failed", "reason": "x"})).unwrap();
        assert!(
            legacy_failed
                == LoginOutcome::Failed {
                    code: None,
                    reason: "x".into()
                }
        );
        let structured_failed = LoginOutcome::Failed {
            code: Some("otp_not_found".into()),
            reason: "the OTP mail did not arrive".into(),
        };
        let structured_json = serde_json::to_value(&structured_failed).unwrap();
        assert_eq!(
            structured_json,
            serde_json::json!({"status": "failed", "code": "otp_not_found", "reason": "the OTP mail did not arrive"})
        );
        assert!(
            serde_json::from_value::<LoginOutcome>(structured_json).unwrap() == structured_failed
        );
        assert_eq!(
            serde_json::to_value(LoginOutcome::ForwardingRequired).unwrap(),
            serde_json::json!({"status": "forwarding_required"})
        );
        assert_eq!(
            serde_json::to_value(LoginOutcome::GmailRevoked {
                sealed_vault: "v".into()
            })
            .unwrap(),
            serde_json::json!({"status": "gmail_revoked", "sealedVault": "v"})
        );
    }

    #[test]
    fn gmail_grants_read_both_spellings() {
        let new: GmailGrant = serde_json::from_value(serde_json::json!(
            {"refreshToken": "r", "clientId": "c", "clientSecret": "s", "deleteAfterReading": true}
        ))
        .unwrap();
        let old: GmailGrant = serde_json::from_value(serde_json::json!(
            {"refresh_token": "r", "client_id": "c", "client_secret": "s", "delete_after_reading": true}
        ))
        .unwrap();
        assert!(new == old);
        let phone: GmailGrant =
            serde_json::from_value(serde_json::json!({"refreshToken": "r", "clientId": "c"}))
                .unwrap();
        assert_eq!(
            serde_json::to_value(&phone).unwrap(),
            serde_json::json!({"refreshToken": "r", "clientId": "c", "deleteAfterReading": false})
        );
    }

    #[test]
    fn blank_gmail_grants_are_unusable() {
        let grant = |token: &str, secret: Option<&str>| GmailGrant {
            refresh_token: token.into(),
            client_id: "c".into(),
            client_secret: secret.map(String::from),
            delete_after_reading: false,
        };
        assert!(grant("r", None).usable().is_some());
        assert!(grant(" ", None).usable().is_none());
        assert_eq!(grant("r", Some(" ")).usable().unwrap().client_secret, None);
    }

    /// Every sample of `name` in `vectors/engine.json` reads as `T` and
    /// writes back unchanged. The backend checks the same samples against its
    /// types (`backend/convex/lib/vectors.test.ts`).
    fn round_trips<T: serde::de::DeserializeOwned + Serialize>(
        samples: &serde_json::Value,
        name: &str,
    ) {
        let list = samples[name].as_array().unwrap();
        assert!(!list.is_empty(), "{name}");
        for sample in list {
            let value: T = serde_json::from_value(sample.clone()).unwrap();
            assert_eq!(&serde_json::to_value(&value).unwrap(), sample, "{name}");
        }
    }

    #[test]
    fn samples_round_trip() {
        let samples: serde_json::Value =
            serde_json::from_str(include_str!("../vectors/engine.json")).unwrap();
        round_trips::<SessionCheck>(&samples, "SessionCheck");
        round_trips::<SessionChecked>(&samples, "SessionChecked");
        round_trips::<SealVault>(&samples, "SealVault");
        round_trips::<SealedVault>(&samples, "SealedVault");
        round_trips::<LoginStep>(&samples, "LoginStep");
        round_trips::<LoginStepped>(&samples, "LoginStepped");
        round_trips::<OwnerHashRequest>(&samples, "OwnerHashRequest");
        round_trips::<OwnerHashResponse>(&samples, "OwnerHashResponse");
        round_trips::<McpEvict>(&samples, "McpEvict");
        let names = samples
            .as_object()
            .unwrap()
            .keys()
            .filter(|k| *k != "comment");
        assert_eq!(names.count(), 9);
    }

    #[test]
    fn session_check_omits_absent_fields() {
        let check = SessionCheck {
            cookies: Some("A=1".into()),
            ..SessionCheck::default()
        };
        assert_eq!(
            serde_json::to_value(&check).unwrap(),
            serde_json::json!({"cookies": "A=1"})
        );
    }

    #[test]
    fn session_check_debug_redacts_cookies_and_sealed_session() {
        let check = SessionCheck {
            cookies: Some("JSESSIONID=super-secret-cookie".into()),
            sealed_session: Some("sealed-blob-secret".into()),
            account: Some("acct1".into()),
            seal: Some(true),
        };
        let shown = format!("{check:?}");
        assert!(!shown.contains("super-secret-cookie"), "{shown}");
        assert!(!shown.contains("sealed-blob-secret"), "{shown}");
        assert!(shown.contains("<redacted>"), "{shown}");
    }
}
