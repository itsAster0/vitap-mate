//! Pure state machine for this install's server identity (`auth:token` JWT + refresh lifecycle),
//! with no I/O and no clock: the caller passes `now_ms` and runs the returned [`Effect`]s.
//!
//! Two monotonic counters keep async and socket callbacks from clobbering newer state:
//! - `generation`: bumped whenever the identity itself changes (new proof/demo chain, device
//!   removed, signed out, account switched, or server changed). A `device_removed` error carries
//!   the `generation` it ran under; stale ones are ignored.
//! - `jwt_epoch`: bumped on every JWT issue or invalidation (including routine refresh). A
//!   rejected JWT (`unauthenticated` / `AuthError`) carries the `jwt_epoch` it ran under; stale
//!   ones are ignored so concurrent callers don't double-refresh.

use serde::{Deserialize, Serialize};
use tracing::info;

use super::identity::{KeptSignOut, RENEW_AHEAD_MS, Refresh};
use crate::device::EdgeError;
use vmate_domain::foundations::secret::SecretString;
use vmate_domain::policy::server_code::ServerCode;

/// Normalises a server URL so a trailing `/` never hides a kept refresh token.
pub(crate) fn normalize_server(url: &str) -> String {
    url.trim().trim_end_matches('/').to_string()
}

/// Identifies the identity (`generation`) and specific JWT (`jwt_epoch`) a call or watch ran
/// under, so late errors from an earlier one never wipe newer state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub(crate) generation: u64,
    pub(crate) jwt_epoch: u64,
}

/// The live JWT currently set on the server socket, and as kept in `device.json`.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Jwt {
    pub(crate) server: String,
    pub(crate) regno: String,
    pub(crate) token: SecretString,
    /// Unix ms.
    pub(crate) expires_at_ms: i64,
}

/// On-disk JSON shape of [`Jwt`] inside `device.json`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredJwt {
    pub(crate) server: String,
    pub(crate) regno: String,
    pub(crate) token: String,
    pub(crate) expires_at_ms: i64,
}

impl From<StoredJwt> for Jwt {
    fn from(stored: StoredJwt) -> Self {
        Self {
            server: stored.server,
            regno: stored.regno,
            token: SecretString::from(stored.token),
            expires_at_ms: stored.expires_at_ms,
        }
    }
}

impl From<&Jwt> for StoredJwt {
    fn from(jwt: &Jwt) -> Self {
        Self {
            server: jwt.server.clone(),
            regno: jwt.regno.clone(),
            token: jwt.token.expose().to_owned(),
            expires_at_ms: jwt.expires_at_ms,
        }
    }
}

/// Which grant `auth:token` is called with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GrantKind {
    Demo,
    Refresh,
    Proof,
    /// A proved ticket traded in ([`AuthMachine::on_proved`]).
    Ticket,
}

impl GrantKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Demo => "demo",
            Self::Refresh => "refresh",
            Self::Proof => "proof",
            Self::Ticket => "ticket",
        }
    }
}

/// A concrete grant chosen for `auth:token`. No `Debug`: it holds secrets.
pub(crate) enum Grant {
    Demo,
    Refresh(Refresh),
    /// Prove who the student is; the driver hands the ticket back with [`AuthMachine::on_proved`].
    Proof,
    Ticket(SecretString),
}

impl Grant {
    pub(crate) fn kind(&self) -> GrantKind {
        match self {
            Self::Demo => GrantKind::Demo,
            Self::Refresh(_) => GrantKind::Refresh,
            Self::Proof => GrantKind::Proof,
            Self::Ticket(_) => GrantKind::Ticket,
        }
    }
}

/// Why [`AuthMachine::next_step`] cannot obtain a JWT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Blocked {
    NotSignedIn,
    ConsentDenied,
}

/// What the auth driver should do next.
pub(crate) enum Step {
    /// Already holds a live JWT for this `(server, regno)`.
    Ready(Stamp),
    /// Exchange `grant` via `auth:token`.
    FetchToken(Grant),
    /// Cannot proceed without a student sign-in or user-initiated proof.
    Blocked(Blocked),
}

/// Side effect emitted by an [`AuthMachine`] transition; the driver executes these in order
/// outside the state lock.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Set or clear the JWT on the Convex WebSocket (the only path that changes socket auth).
    SetSocketAuth(Option<SecretString>),
    /// Save or clear the refresh token in `device.json`.
    SaveRefresh(Option<Refresh>),
    /// Save or clear the JWT in `device.json`.
    SaveJwt(Option<Jwt>),
    /// Keep a refresh token aside to sign out with later (`server_last_student.json`).
    KeepSignOut(KeptSignOut),
    /// Remove `forwarding.json` because the server removed this install.
    ForgetForwarding,
}

impl std::fmt::Debug for Effect {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SetSocketAuth(Some(_)) => formatter.write_str("SetSocketAuth(Some(<redacted>))"),
            Self::SetSocketAuth(None) => formatter.write_str("SetSocketAuth(None)"),
            Self::SaveRefresh(Some(_)) => formatter.write_str("SaveRefresh(Some(<redacted>))"),
            Self::SaveRefresh(None) => formatter.write_str("SaveRefresh(None)"),
            Self::SaveJwt(Some(_)) => formatter.write_str("SaveJwt(Some(<redacted>))"),
            Self::SaveJwt(None) => formatter.write_str("SaveJwt(None)"),
            Self::KeepSignOut(_) => formatter.write_str("KeepSignOut(<redacted>)"),
            Self::ForgetForwarding => formatter.write_str("ForgetForwarding"),
        }
    }
}

/// Inputs from disk and the signed-in session for [`AuthMachine::next_step`].
pub(crate) struct StepInput<'a> {
    pub(crate) server: &'a str,
    pub(crate) regno: Option<&'a str>,
    pub(crate) refresh: Option<&'a Refresh>,
    /// The JWT kept in `device.json`, taken up again after a restart while it is fresh.
    pub(crate) saved_jwt: Option<&'a Jwt>,
    pub(crate) allow_proof: bool,
    pub(crate) now_ms: i64,
}

/// Single state of this install's server identity.
enum Phase {
    /// No live JWT on the socket.
    Unauthenticated,
    /// Live JWT set on the socket.
    Ready(Jwt),
}

impl Phase {
    fn name(&self) -> &'static str {
        match self {
            Self::Unauthenticated => "unauthenticated",
            Self::Ready(_) => "ready",
        }
    }
}

/// How long a proved ticket is traded in again, under the server's 30 minutes
/// (`PROVED_TTL_SECS`) so a clock a little off never tries one it dropped.
pub(crate) const PROVED_TICKET_MS: i64 = 25 * 60_000;

/// A ticket the engine proved, kept until `auth:token` answers for it: on a weak link that answer
/// may be lost, and trading the ticket in again costs no new proof. In memory only. No `Debug`:
/// it holds the ticket.
struct ProvedTicket {
    ticket: SecretString,
    server: String,
    regno: String,
    until_ms: i64,
}

impl ProvedTicket {
    fn holds(&self, server: &str, regno: Option<&str>) -> bool {
        self.server == server && regno.is_some_and(|r| r.eq_ignore_ascii_case(&self.regno))
    }
}

/// Deterministic state machine for the install's server identity.
pub(crate) struct AuthMachine {
    phase: Phase,
    generation: u64,
    jwt_epoch: u64,
    proved: Option<ProvedTicket>,
    /// Generation and server message when this install was removed on the server, so a caller
    /// whose refresh was refused with `DeviceRemoved` reports that instead of `Unauthenticated`.
    removed: Option<(u64, String)>,
}

impl Default for AuthMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl AuthMachine {
    pub(crate) const fn new() -> Self {
        Self {
            phase: Phase::Unauthenticated,
            generation: 1,
            jwt_epoch: 0,
            proved: None,
            removed: None,
        }
    }

    fn assert_invariants(&self) {
        debug_assert!(
            self.generation >= 1,
            "AuthMachine::generation must stay >= 1"
        );
        if let Phase::Ready(jwt) = &self.phase {
            debug_assert!(
                self.jwt_epoch >= 1,
                "AuthMachine::Phase::Ready requires jwt_epoch >= 1"
            );
            debug_assert!(
                !jwt.token.is_empty(),
                "AuthMachine::Phase::Ready requires a non-empty JWT token"
            );
            debug_assert!(
                self.removed.is_none(),
                "AuthMachine::Phase::Ready must not carry a stale removal error"
            );
        }
        if let Some((removed_gen, _)) = &self.removed {
            debug_assert!(
                *removed_gen <= self.generation,
                "AuthMachine::removed generation ({removed_gen}) exceeded current ({})",
                self.generation
            );
        }
    }

    pub(crate) fn stamp(&self) -> Stamp {
        Stamp {
            generation: self.generation,
            jwt_epoch: self.jwt_epoch,
        }
    }

    /// The server's message if this install was removed after `since_generation`.
    pub(crate) fn removed_since(&self, since_generation: u64) -> Option<String> {
        self.removed
            .as_ref()
            .filter(|(generation, _)| *generation > since_generation)
            .map(|(_, message)| message.clone())
    }

    /// The JWT currently set on the socket, if any (for restoring socket auth after a
    /// temporary switch such as `send_kept_sign_out`).
    pub(crate) fn socket_jwt(&self) -> Option<SecretString> {
        match &self.phase {
            Phase::Ready(jwt) => Some(jwt.token.clone()),
            Phase::Unauthenticated => None,
        }
    }

    /// Unix ms when the current JWT should be proactively renewed; None when not `Ready`.
    pub(crate) fn renew_due_ms(&self) -> Option<i64> {
        match &self.phase {
            Phase::Ready(jwt) => Some(jwt.expires_at_ms - RENEW_AHEAD_MS),
            Phase::Unauthenticated => None,
        }
    }

    /// Whether the install holds a server identity it may use unasked for `(server, regno)`
    /// (demo, matching refresh token, or a ready JWT for the student).
    pub(crate) fn has_usable_identity(
        &self,
        server: &str,
        regno: Option<&str>,
        refresh: Option<&Refresh>,
    ) -> bool {
        let server = normalize_server(server);
        let demo = regno.is_some_and(|r| r.eq_ignore_ascii_case(crate::demo::USERNAME));
        if demo
            || matching_refresh(&server, regno, refresh).is_some()
            || self
                .proved
                .as_ref()
                .is_some_and(|proved| proved.holds(&server, regno))
        {
            return true;
        }
        matches!(
            &self.phase,
            Phase::Ready(jwt)
                if jwt.server == server
                    && regno.is_none_or(|r| r.eq_ignore_ascii_case(&jwt.regno))
        )
    }

    /// Decides what the caller should do next to hold a live JWT for `(server, regno)`.
    ///
    /// If a previously `Ready` JWT has expired or belongs to another server/student, transitions
    /// to `Unauthenticated` and emits `SetSocketAuth(None)` so `auth:token` never runs behind an
    /// expired JWT on the WebSocket.
    pub(crate) fn next_step(&mut self, input: &StepInput<'_>) -> (Step, Vec<Effect>) {
        let server = normalize_server(input.server);
        let mut effects = Vec::new();
        if let Phase::Ready(jwt) = &self.phase {
            let server_matches = jwt.server == server;
            let regno_matches = input
                .regno
                .is_none_or(|r| r.eq_ignore_ascii_case(&jwt.regno));
            let fresh = jwt.expires_at_ms - RENEW_AHEAD_MS > input.now_ms;
            if server_matches && regno_matches && fresh {
                return (Step::Ready(self.stamp()), effects);
            }
            let reason = if !server_matches {
                "server_changed"
            } else if !regno_matches {
                "student_changed"
            } else {
                "jwt_expired"
            };
            let new_generation = !server_matches || !regno_matches;
            self.drop_jwt("next_step", reason, new_generation, &mut effects);
        } else if let Some(saved) = input.saved_jwt.filter(|saved| {
            saved.server == server
                && input
                    .regno
                    .is_some_and(|r| r.eq_ignore_ascii_case(&saved.regno))
                && saved.expires_at_ms - RENEW_AHEAD_MS > input.now_ms
        }) {
            // A restart: the JWT from before still holds, so no `auth:token` call.
            self.jwt_epoch = self.jwt_epoch.saturating_add(1);
            self.phase = Phase::Ready(saved.clone());
            self.assert_invariants();
            info!(
                from = "unauthenticated",
                to = self.phase.name(),
                event = "restored",
                gen = self.generation,
                jwt_epoch = self.jwt_epoch,
                "auth transition"
            );
            effects.push(Effect::SetSocketAuth(Some(saved.token.clone())));
            return (Step::Ready(self.stamp()), effects);
        }

        let demo = input
            .regno
            .is_some_and(|r| r.eq_ignore_ascii_case(crate::demo::USERNAME));
        let proved = self
            .proved
            .take()
            .filter(|proved| proved.holds(&server, input.regno) && proved.until_ms > input.now_ms);
        let ticket = proved.as_ref().map(|proved| proved.ticket.clone());
        self.proved = proved;
        let step = if demo {
            Step::FetchToken(Grant::Demo)
        } else if let Some(refresh) = matching_refresh(&server, input.regno, input.refresh) {
            Step::FetchToken(Grant::Refresh(refresh.clone()))
        } else if input.regno.is_none()
            && let Some(refresh) = input
                .refresh
                .filter(|kept| normalize_server(&kept.server) == server)
        {
            // Signed out (`regno_allowed` already refused any signed-in caller whose regno is
            // unknown, so `None` here is signed out): a kept refresh token still works to leave
            // an old address or finish an answer.
            Step::FetchToken(Grant::Refresh(refresh.clone()))
        } else if let Some(ticket) = ticket {
            Step::FetchToken(Grant::Ticket(ticket))
        } else if input.allow_proof && input.regno.is_some() {
            Step::FetchToken(Grant::Proof)
        } else {
            Step::Blocked(if input.allow_proof {
                Blocked::NotSignedIn
            } else {
                Blocked::ConsentDenied
            })
        };
        self.assert_invariants();
        (step, effects)
    }

    /// The engine proved `ticket` for `regno`: it is traded in next, and again after a lost answer.
    pub(crate) fn on_proved(&mut self, server: &str, regno: &str, ticket: String, now_ms: i64) {
        self.proved = Some(ProvedTicket {
            ticket: SecretString::from(ticket),
            server: normalize_server(server),
            regno: regno.to_ascii_uppercase(),
            until_ms: now_ms + PROVED_TICKET_MS,
        });
        self.assert_invariants();
    }

    /// Records a newly issued JWT from `auth:token`, and the refresh token when it sent one (a
    /// renewal sends none).
    pub(crate) fn on_issued(
        &mut self,
        source: GrantKind,
        server: &str,
        regno: &str,
        token: String,
        expires_at_ms: i64,
        refresh_token: Option<String>,
    ) -> (Stamp, Vec<Effect>) {
        let from = self.phase.name();
        let server = normalize_server(server);
        let regno = regno.to_ascii_uppercase();
        if source != GrantKind::Refresh {
            self.generation = self.generation.saturating_add(1);
        }
        self.proved = None;
        self.removed = None;
        self.jwt_epoch = self.jwt_epoch.saturating_add(1);
        let token = SecretString::from(token);
        let jwt = Jwt {
            server: server.clone(),
            regno: regno.clone(),
            token: token.clone(),
            expires_at_ms,
        };
        self.phase = Phase::Ready(jwt.clone());
        self.assert_invariants();
        let stamp = self.stamp();
        info!(
            from,
            to = self.phase.name(),
            event = "issued",
            source = source.as_str(),
            gen = stamp.generation,
            jwt_epoch = stamp.jwt_epoch,
            "auth transition"
        );
        let effects = vec![
            // The refresh token is no longer sent (`renew` is), but its record still says which
            // student this install holds an identity for.
            Effect::SaveRefresh(Some(Refresh {
                server,
                token: SecretString::from(refresh_token.unwrap_or_default()),
                regno,
            })),
            Effect::SaveJwt(Some(jwt)),
            Effect::SetSocketAuth(Some(token)),
        ];
        (stamp, effects)
    }

    /// Handles a failed `auth:token`. Returns `(should_retry, effects)`.
    /// Only a refused token ([`ServerCode::is_token_refused`], on non-proof grants) drops the
    /// rejected grant and retries; transient errors (offline, 5xx) keep the refresh token. A
    /// proved ticket is kept through them too, and while the engine is still on it; any other
    /// answer ends it, with no retry, so a call proves at most once.
    pub(crate) fn on_token_refused(
        &mut self,
        source: GrantKind,
        error: &EdgeError,
    ) -> (bool, Vec<Effect>) {
        if source == GrantKind::Ticket {
            if let EdgeError::Status { code, .. } = error
                && !matches!(code, ServerCode::ProofPending | ServerCode::ServerError)
            {
                self.proved = None;
            }
            return (false, Vec::new());
        }
        let code = match error {
            EdgeError::Status { code, .. } if code.is_token_refused() => code,
            _ => return (false, Vec::new()),
        };
        if source == GrantKind::Proof {
            return (false, Vec::new());
        }
        let mut effects = Vec::new();
        let removed = *code == ServerCode::DeviceRemoved;
        let code = code.as_str();
        self.clear_identity("token_refused", code, removed, &mut effects);
        if removed {
            self.removed = Some((self.generation, error.message().to_string()));
        }
        self.assert_invariants();
        (true, effects)
    }

    /// The server rejected the JWT (`unauthenticated` or socket `AuthError`).
    /// When `jwt_epoch` is `Some(e)` and doesn't match the current epoch, the rejection is stale
    /// (from an earlier JWT) and is ignored.
    pub(crate) fn on_jwt_rejected(&mut self, jwt_epoch: Option<u64>) -> (bool, Vec<Effect>) {
        if let Some(epoch) = jwt_epoch
            && epoch != self.jwt_epoch
        {
            return (false, Vec::new());
        }
        let mut effects = Vec::new();
        let changed = matches!(self.phase, Phase::Ready(_));
        if changed {
            self.drop_jwt("jwt_rejected", "unauthenticated", false, &mut effects);
        }
        (changed, effects)
    }

    /// The server answered `device_removed` for a call or watch started under `generation`.
    /// Stale errors from an older generation are ignored so they never wipe a newer refresh token.
    pub(crate) fn on_device_removed(&mut self, generation: u64) -> (bool, Vec<Effect>) {
        if generation != self.generation {
            info!(
                stale_gen = generation,
                current_gen = self.generation,
                "ignoring stale device_removed"
            );
            return (false, Vec::new());
        }
        let mut effects = Vec::new();
        self.clear_identity("device_removed", "device_removed", true, &mut effects);
        self.removed = Some((
            self.generation,
            "This phone was removed from your account. Sign in again.".into(),
        ));
        self.assert_invariants();
        (true, effects)
    }

    /// Explicit identity forget (server sign-out, account deleted, device deleted).
    pub(crate) fn on_forget(&mut self, reason: &str) -> Vec<Effect> {
        let mut effects = Vec::new();
        self.clear_identity("forget", reason, false, &mut effects);
        effects
    }

    /// Sets the current refresh token aside for deferred sign-out (`server_last_student.json`,
    /// of every phone on the account with `everywhere`) and clears this install's active
    /// identity.
    pub(crate) fn on_set_aside(
        &mut self,
        current_refresh: Option<Refresh>,
        everywhere: bool,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        if let Some(refresh) = current_refresh {
            effects.push(Effect::KeepSignOut(KeptSignOut {
                refresh,
                everywhere,
            }));
        }
        self.clear_identity(
            "set_aside",
            "student_switched_or_signed_out",
            false,
            &mut effects,
        );
        effects
    }

    /// The Developer server URL changed: drop the active JWT and bump generation so calls on the
    /// old client can't touch the new server's state.
    pub(crate) fn on_server_changed(&mut self) -> Vec<Effect> {
        let from = self.phase.name();
        self.generation = self.generation.saturating_add(1);
        self.jwt_epoch = self.jwt_epoch.saturating_add(1);
        self.phase = Phase::Unauthenticated;
        self.proved = None;
        self.removed = None;
        self.assert_invariants();
        info!(
            from,
            to = self.phase.name(),
            event = "server_changed",
            gen = self.generation,
            jwt_epoch = self.jwt_epoch,
            "auth transition"
        );
        Vec::new()
    }

    fn drop_jwt(
        &mut self,
        event: &str,
        reason: &str,
        bump_generation: bool,
        effects: &mut Vec<Effect>,
    ) {
        let from = self.phase.name();
        if bump_generation {
            self.generation = self.generation.saturating_add(1);
        }
        self.jwt_epoch = self.jwt_epoch.saturating_add(1);
        self.phase = Phase::Unauthenticated;
        self.assert_invariants();
        info!(
            from,
            to = self.phase.name(),
            event,
            reason,
            gen = self.generation,
            jwt_epoch = self.jwt_epoch,
            "auth transition"
        );
        effects.push(Effect::SetSocketAuth(None));
        effects.push(Effect::SaveJwt(None));
    }

    fn clear_identity(
        &mut self,
        event: &str,
        reason: &str,
        forget_forwarding: bool,
        effects: &mut Vec<Effect>,
    ) {
        let from = self.phase.name();
        self.generation = self.generation.saturating_add(1);
        self.jwt_epoch = self.jwt_epoch.saturating_add(1);
        self.phase = Phase::Unauthenticated;
        self.proved = None;
        self.removed = None;
        self.assert_invariants();
        info!(
            from,
            to = self.phase.name(),
            event,
            reason,
            gen = self.generation,
            jwt_epoch = self.jwt_epoch,
            "auth transition"
        );
        effects.push(Effect::SetSocketAuth(None));
        effects.push(Effect::SaveRefresh(None));
        effects.push(Effect::SaveJwt(None));
        if forget_forwarding {
            effects.push(Effect::ForgetForwarding);
        }
    }
}

/// Returns `refresh` only if it belongs to `server` (normalised) and `regno` (case-insensitive).
pub(crate) fn matching_refresh<'a>(
    server: &str,
    regno: Option<&str>,
    refresh: Option<&'a Refresh>,
) -> Option<&'a Refresh> {
    let regno = regno?;
    let server = normalize_server(server);
    refresh.filter(|kept| {
        normalize_server(&kept.server) == server && regno.eq_ignore_ascii_case(&kept.regno)
    })
}

#[cfg(test)]
mod tests;
