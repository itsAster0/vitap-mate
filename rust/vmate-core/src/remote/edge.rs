//! Which server the app talks to, and the VTOP session's cookies for the calls that send it.

use vtop_client::{VtopClient, VtopError};

use crate::Core;
use crate::remote::consent;
use vmate_domain::policy::handover_board::{HandoverAsk, HandoverStatus};
use vmate_domain::policy::problem::CoreError;

/// Optional one-line server URL (e.g. `https://vmate.example.com` or `http://127.0.0.1:3210`
/// for a local Convex behind `adb reverse`), read when the server's client is made; an address
/// keeps the server it was made on.
pub(crate) const SERVER_FILE: &str = "forwarding_server";
/// Compile-time default server URL (`VMATE_SERVER_URL`). Unset when compiled without one
/// (sideloaded / local-only build without a server).
const COMPILED_SERVER: Option<&str> = option_env!("VMATE_SERVER_URL");

/// Normalized compile-time server URL, or `None` when built without `VMATE_SERVER_URL`.
pub(crate) fn compiled_server() -> Option<&'static str> {
    COMPILED_SERVER
        .map(|url| url.trim().trim_end_matches('/'))
        .filter(|url| !url.is_empty())
}

/// Compile-time default server URL (empty when compiled without `VMATE_SERVER_URL`).
pub fn default_server() -> String {
    compiled_server().unwrap_or_default().to_owned()
}

impl Core {
    /// Active server URL (user override in [`SERVER_FILE`], else compile-time `VMATE_SERVER_URL`),
    /// or `None` when no server is configured.
    pub(crate) fn configured_server(&self) -> Option<String> {
        self.shared
            .fs
            .read_bytes(&self.at(SERVER_FILE))
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .map(|text| text.trim().trim_end_matches('/').to_string())
            .filter(|text| !text.is_empty())
            .or_else(|| compiled_server().map(str::to_owned))
    }

    pub(crate) fn forwarding_server(&self) -> String {
        self.configured_server().unwrap_or_default()
    }

    /// The signed-in VTOP session's cookies for a connected app's request, after VTOP confirmed
    /// it (signing in again when it had expired). Only once the student approved it on the sheet
    /// ([`consent::allowed_handover`], before any VTOP hit; else `ConsentDenied`); then the app
    /// hears [`HandoverStatus::Fetching`].
    pub(crate) async fn handover_cookies(
        &self,
        flow: &str,
        ask: HandoverAsk,
    ) -> Result<Option<String>, CoreError> {
        self.current()?;
        let (request_id, asker) = (ask.request_id.clone(), ask.asker.clone());
        consent::allowed_handover(&self.shared, flow, ask)
            .await
            .ok_or(CoreError::ConsentDenied)?;
        consent::handover_status(
            &self.shared,
            flow,
            &request_id,
            HandoverStatus::Fetching { asker },
        );
        self.checked_cookies().await
    }

    /// The session's cookies after VTOP confirmed it; only after a consent check said yes.
    async fn checked_cookies(&self) -> Result<Option<String>, CoreError> {
        #[expect(
            clippy::disallowed_methods,
            reason = "the callers' consent check said yes"
        )]
        let cookies = |client: &VtopClient| client.export_persisted_session(0).cookies;
        signed_in!(self, |client| async {
            client.verify_session().await.map(|_| cookies(client))
        })
    }
}
