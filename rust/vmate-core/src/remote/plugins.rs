//! Optional cryptography plugins behind Cargo features (`proof`).
//!
//! Keeping `vtop-proof` behind a trait here lets the rest of `remote` compile
//! and type-check cleanly with `--no-default-features` while keeping default builds identical.

use std::sync::Arc;

use futures::future::BoxFuture;

use crate::Core;
use crate::remote::account_proof::{ProofSocket, RelayCounters, SecretString, failed};
use vmate_domain::policy::problem::CoreError;

/// Why an [`IdentityProver`] relay fetch failed.
pub(crate) struct ProveError {
    /// True when the prover itself refused the VTOP page (its reason beats the verifier's).
    pub(crate) refused: bool,
    pub(crate) message: String,
    /// An early text message from the verifier before the relay finished (e.g. `challenge_invalid`).
    pub(crate) early_text: Option<String>,
}

/// Locally-verified `/vtop/content` proof holding the ephemeral P-256 scalar until VTOP logout
/// is confirmed. Dropping without calling [`Self::into_reveal_json`] zeroizes the scalar.
pub(crate) trait CapturedReveal: Send {
    /// The registration number proven from `/vtop/content`.
    fn regno(&self) -> Option<&str>;

    /// Serializes `{"reveal":"<64-hex>"}` and consumes `self`, zeroizing the scalar.
    fn into_reveal_json(self: Box<Self>) -> Result<String, CoreError>;
}

/// A prepared proof (statement and root certificates) ready to fetch over an open WebSocket relay.
pub(crate) trait PreparedProof: Send {
    fn fetch<'a>(
        self: Box<Self>,
        socket: Arc<dyn ProofSocket>,
        counters: &'a RelayCounters,
    ) -> BoxFuture<'a, Result<Box<dyn CapturedReveal>, ProveError>>;
}

/// Account-identity proof plugin (Burn-After-Proving when `feature = "proof"`, unavailable stub otherwise).
pub(crate) trait IdentityProver: Send + Sync {
    /// Fails immediately when account proofs are disabled in this build.
    fn check_available(&self) -> Result<(), CoreError>;

    /// Extracts VTOP's `JSESSIONID` if its shape can be carried by the prover.
    fn session_id(&self, cookies: &str) -> Option<SecretString>;

    /// Prepares the proof target, roots and statement before opening the WebSocket.
    fn prepare(
        &self,
        core: &Core,
        ticket: &str,
        device: &str,
        session_id: SecretString,
    ) -> Result<Box<dyn PreparedProof>, CoreError>;
}

/// The active [`IdentityProver`] for this build's feature set.
pub(crate) fn identity_prover() -> &'static dyn IdentityProver {
    #[cfg(feature = "proof")]
    {
        &BurnProver
    }
    #[cfg(not(feature = "proof"))]
    {
        &DisabledProver
    }
}

#[cfg(feature = "proof")]
pub(crate) struct BurnProver;

#[cfg(feature = "proof")]
struct BurnPrepared {
    stmt: vtop_proof::statement::Statement,
    roots: Vec<vtop_proof::CertificateDer<'static>>,
    session_id: SecretString,
}

#[cfg(feature = "proof")]
struct BurnCaptured(vtop_proof::prover::CapturedProof);

#[cfg(feature = "proof")]
impl CapturedReveal for BurnCaptured {
    fn regno(&self) -> Option<&str> {
        self.0.proven.page.get("regno").map(String::as_str)
    }

    fn into_reveal_json(self: Box<Self>) -> Result<String, CoreError> {
        vtop_proof::protocol::RevealMessage::from_scalar(&self.0.scalar)
            .to_json()
            .map_err(|error| {
                tracing::warn!(route = "proof", %error, "could not serialize reveal");
                failed("Couldn't verify your VTOP account right now. Try again in a moment.")
            })
    }
}

#[cfg(feature = "proof")]
struct SocketRelay<'a> {
    socket: Arc<dyn ProofSocket>,
    counters: &'a RelayCounters,
    early_text: Option<String>,
}

#[cfg(feature = "proof")]
impl vtop_proof::prover::RelayTransport for SocketRelay<'_> {
    async fn send_bytes(&mut self, bytes: &[u8]) -> vtop_proof::ProofResult<()> {
        self.counters.count_up(bytes.len());
        self.socket
            .send(crate::remote::account_proof::ProofFrame::Binary {
                data: bytes.to_vec(),
            })
            .await
            .map_err(|error| vtop_proof::ProofError::Transport(error.to_string()))
    }

    async fn recv_bytes(&mut self) -> vtop_proof::ProofResult<Option<Vec<u8>>> {
        match self.socket.receive().await {
            Ok(Some(crate::remote::account_proof::ProofFrame::Binary { data })) => {
                self.counters.count_down(data.len());
                Ok(Some(data))
            }
            Ok(Some(crate::remote::account_proof::ProofFrame::Text { text })) => {
                self.early_text = Some(text);
                Ok(None)
            }
            Ok(None) => Ok(None),
            Err(error) => Err(vtop_proof::ProofError::Transport(error.to_string())),
        }
    }
}

#[cfg(feature = "proof")]
impl BurnProver {
    /// The server proofs are held to and its roots: VTOP's, or a test's fake one.
    fn proof_target(
        core: &Core,
    ) -> Result<(String, Vec<vtop_proof::CertificateDer<'static>>), CoreError> {
        #[cfg(test)]
        {
            let target = core
                .shared
                .proof_target
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            if let Some(target) = target {
                return Ok(target);
            }
        }
        let phone = core
            .shared
            .proof
            .as_ref()
            .map_or_default(|network| network.trust_roots());
        let roots = phone
            .into_iter()
            .map(vtop_proof::CertificateDer::from)
            .collect();
        Ok((vtop_proof::content::VTOP_HOST.into(), roots))
    }
}

#[cfg(feature = "proof")]
impl PreparedProof for BurnPrepared {
    fn fetch<'a>(
        self: Box<Self>,
        socket: Arc<dyn ProofSocket>,
        counters: &'a RelayCounters,
    ) -> BoxFuture<'a, Result<Box<dyn CapturedReveal>, ProveError>> {
        Box::pin(async move {
            let mut relay = SocketRelay {
                socket,
                counters,
                early_text: None,
            };
            match vtop_proof::prover::fetch_over_relay(
                &mut relay,
                &self.stmt,
                &self.session_id,
                &self.roots,
            )
            .await
            {
                Ok(captured) => Ok(Box::new(BurnCaptured(captured)) as Box<dyn CapturedReveal>),
                Err(error) => Err(ProveError {
                    refused: matches!(
                        error,
                        vtop_proof::ProofError::Statement(_)
                            | vtop_proof::ProofError::Http(_)
                            | vtop_proof::ProofError::Pattern(_)
                    ),
                    message: error.to_string(),
                    early_text: relay.early_text,
                }),
            }
        })
    }
}

#[cfg(feature = "proof")]
impl IdentityProver for BurnProver {
    fn check_available(&self) -> Result<(), CoreError> {
        Ok(())
    }

    fn session_id(&self, cookies: &str) -> Option<SecretString> {
        vtop_proof::content::session_id(cookies)
            .ok()
            .map(SecretString::new)
    }

    fn prepare(
        &self,
        core: &Core,
        ticket: &str,
        device: &str,
        session_id: SecretString,
    ) -> Result<Box<dyn PreparedProof>, CoreError> {
        let binding = vtop_proof::content::binding(ticket, device);
        let (host, roots) = Self::proof_target(core)?;
        let stmt = vtop_proof::content::Content { host, binding }
            .statement()
            .map_err(|error| {
                tracing::warn!(route = "proof", %error, "could not build proof statement");
                failed("Couldn't verify your VTOP account right now. Try again in a moment.")
            })?;
        Ok(Box::new(BurnPrepared {
            stmt,
            roots,
            session_id,
        }))
    }
}

#[cfg(any(test, not(feature = "proof")))]
pub(crate) struct DisabledProver;

#[cfg(any(test, not(feature = "proof")))]
impl IdentityProver for DisabledProver {
    fn check_available(&self) -> Result<(), CoreError> {
        Err(failed(
            "Account verification is unavailable in this version of the app.",
        ))
    }

    fn session_id(&self, _cookies: &str) -> Option<SecretString> {
        None
    }

    fn prepare(
        &self,
        _core: &Core,
        _ticket: &str,
        _device: &str,
        _session_id: SecretString,
    ) -> Result<Box<dyn PreparedProof>, CoreError> {
        Err(failed(
            "Account verification is unavailable in this version of the app.",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_prover_returns_unavailable_error() {
        let prover = DisabledProver;
        let err = prover.check_available().unwrap_err();
        assert_eq!(
            err.to_string(),
            "Account verification is unavailable in this version of the app."
        );
        assert!(prover.session_id("JSESSIONID=abc").is_none());
        let core = Core::for_test(std::env::temp_dir());
        let prep_err = prover
            .prepare(&core, "t", "d", SecretString::new("s".into()))
            .err()
            .unwrap();
        assert_eq!(
            prep_err.to_string(),
            "Account verification is unavailable in this version of the app."
        );
    }
}
