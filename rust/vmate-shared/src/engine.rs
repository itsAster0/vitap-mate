//! What the edge and the engine say to each other. The engine does VTOP
//! work and holds the vault key; the edge holds everything else. Every
//! call carries `Authorization: Bearer <INTERNAL_TOKEN>`.

use serde::{Deserialize, Serialize};

/// Engine: whose session this is, or whether a cached one still works.
pub const SESSION: &str = "/engine/session";
/// Engine: seals saved credentials for an account.
pub const SEAL: &str = "/engine/seal";
/// Engine: signs in with saved credentials; answers at once and reports
/// to the edge's [`LOGIN_DONE`] when finished.
pub const LOGIN: &str = "/engine/login";
/// Engine: fetches and parses one page on a phone's session ([`PageFetch`]),
/// answering `{"data": …}`. The edge's `/v1/vtop/fetch` passes it on.
pub const FETCH: &str = "/engine/fetch";
/// Engine: several pages on one session ([`PageBatch`]), answering `{"data": [answer…]}` in
/// the request's order, each `{"data": …}` or `{"code", "error"}`; `401 session_expired` for
/// the whole batch when VTOP ended the session. The edge's `/v1/vtop/fetch-batch` passes it on.
pub const FETCH_BATCH: &str = "/engine/fetch-batch";
/// Engine: signs in with a phone's username and password, keeping nothing.
/// Answers `{"status": "ok", session}`, or `{"status": "otp_required",
/// session, message, issuedAt}` with the half-done session for the phone
/// to send back with the code it asks the student for.
pub const VTOP_LOGIN: &str = "/engine/vtop-login";
/// Engine: finishes a [`VTOP_LOGIN`] with the OTP (`{session, otp}`).
pub const VTOP_LOGIN_OTP: &str = "/engine/vtop-login/otp";
/// Engine: asks VTOP to mail a new OTP for a pending [`VTOP_LOGIN`].
pub const VTOP_LOGIN_RESEND: &str = "/engine/vtop-login/resend";
/// Engine: the mailbox owner hash of a live session, for the edge's
/// mail-otp routes: `{cookies}` answers `{ownerHash, registrationNumber}`,
/// `401` when VTOP refuses it.
pub const MAIL_OWNER: &str = "/internal/mail-otp/owner";
/// Engine: verifies a phone's TLSNotary proof of its regno (vtop-tlsn), a
/// WebSocket the edge opens as `GET ?device=<id>&challenge=<hex>` after it
/// checked and consumed that device's challenge. Binary messages carry the
/// tlsn session both ways; the engine's last message is one text frame, a
/// [`ProofVerdict`], which the edge keeps from the phone.
pub const PROOF_VERIFY: &str = "/engine/proof";
/// Engine: evicts the MCP server's in-memory session and key caches for the
/// given SHA-256 hex key hashes.
pub const MCP_EVICT: &str = "/engine/mcp/evict";
/// Edge: the outcome of a [`LOGIN`].
pub const LOGIN_DONE: &str = "/internal/accounts/login-done";
/// Edge: waits for the next forwarded OTP of a student, sealed to a key.
pub const OTP_AWAIT: &str = "/internal/mail-otp/await";
/// Edge: the UDP gateway's public keys, where it listens, posted by the
/// gateway at start and after each weekly rotation.
pub const UDP_KEYS_INTERNAL: &str = "/internal/udp-keys";

/// Either fresh cookies from a client, or an account's cached session.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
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

/// How a [`PROOF_VERIFY`] ended: the regno it proved and its owner hash, or
/// why there is no proof (never the session: the engine never sees it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ProofVerdict {
    #[serde(rename_all = "camelCase")]
    Ok {
        registration_number: String,
        owner_hash: String,
    },
    Failed {
        reason: String,
    },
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginStart {
    pub account: String,
    pub sealed_vault: String,
    pub request_id: String,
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

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginDone {
    pub account: String,
    pub request_id: String,
    pub outcome: LoginOutcome,
}

/// One page, named as the app names it, read on the phone's own session.
/// No `Debug`: it holds cookies.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageFetch {
    /// `vtop_client::SessionState` as JSON (snake_case fields).
    pub session: serde_json::Value,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semester: Option<String>,
    #[serde(default)]
    pub args: std::collections::BTreeMap<String, String>,
    /// The [`crate::page_dictionary::id`] the phone holds: the page comes
    /// back packed with it when the engine holds the same one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictionary: Option<String>,
}

/// Pages of one semester read on one session, for one round trip. No `Debug`: it holds cookies.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageBatch {
    pub session: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semester: Option<String>,
    pub pages: Vec<BatchPage>,
    /// As [`PageFetch::dictionary`]; the whole answer is packed under
    /// [`crate::wire_page::BATCH`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictionary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchPage {
    pub name: String,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub args: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OtpAwait {
    pub owner_hash: String,
    /// An X25519 public key made for this one sign-in.
    pub public_key: String,
    /// Only mail sent at or after this (unix seconds) counts.
    pub since: u64,
    pub wait_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OtpAwaited {
    /// The mail payload sealed to `public_key`; `None` when nothing came.
    pub sealed: Option<String>,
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
    /// writes back unchanged. The edge checks the same samples against its
    /// types (`engine-api.test.ts`).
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
        round_trips::<LoginStart>(&samples, "LoginStart");
        round_trips::<LoginDone>(&samples, "LoginDone");
        round_trips::<OtpAwait>(&samples, "OtpAwait");
        round_trips::<OtpAwaited>(&samples, "OtpAwaited");
        round_trips::<PageFetch>(&samples, "PageFetch");
        round_trips::<PageBatch>(&samples, "PageBatch");
        round_trips::<McpEvict>(&samples, "McpEvict");
        let names = samples
            .as_object()
            .unwrap()
            .keys()
            .filter(|k| *k != "comment");
        assert_eq!(names.count(), 11);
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
}
