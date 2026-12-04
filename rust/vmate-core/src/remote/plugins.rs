//! Optional cryptography plugins behind Cargo features (`proof`).
//!
//! Keeping `vtop-tlsn` behind a trait here lets the rest of `remote` compile
//! and type-check cleanly with `--no-default-features` while keeping default builds identical.

use futures::channel::mpsc;
use futures::future::BoxFuture;

use crate::Core;
use crate::remote::account_proof::failed;
use vmate_domain::policy::problem::CoreError;

/// One phase of an account proof, for timing logs.
#[cfg_attr(
    not(feature = "proof"),
    expect(
        dead_code,
        reason = "only emitted by TlsnProver when feature \"proof\" is on"
    )
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProofPhase {
    Setup,
    Tls,
    Prove,
    Close,
}

/// Why an [`IdentityProver`] run failed.
pub(crate) struct ProveError {
    /// True when the prover itself refused the page (its reason beats the engine's).
    pub(crate) refused: bool,
    pub(crate) message: String,
}

/// A prepared proof (statement and root certificates) ready to run over an open WebSocket.
pub(crate) trait PreparedProof: Send {
    fn prove<'a>(
        self: Box<Self>,
        from_socket: mpsc::UnboundedReceiver<Vec<u8>>,
        to_socket: mpsc::UnboundedSender<Vec<u8>>,
        on_phase: Box<dyn FnMut(ProofPhase) + Send + 'a>,
    ) -> BoxFuture<'a, Result<(), ProveError>>;
}

/// Account-identity proof plugin (TLSNotary when `feature = "proof"`, unavailable stub otherwise).
pub(crate) trait IdentityProver: Send + Sync {
    /// Fails immediately when account proofs are disabled in this build.
    fn check_available(&self) -> Result<(), CoreError>;

    /// Max bytes coalesced into one outgoing WebSocket binary message.
    fn max_message(&self) -> usize;

    /// Extracts VTOP's `JSESSIONID` if its shape can be carried by the prover.
    fn session_id(&self, cookies: &str) -> Option<String>;

    /// Prepares the proof target, roots and statement before opening the WebSocket.
    fn prepare(
        &self,
        core: &Core,
        ticket: &str,
        device: &str,
        session_id: String,
    ) -> Result<Box<dyn PreparedProof>, CoreError>;
}

/// The active [`IdentityProver`] for this build's feature set.
pub(crate) fn identity_prover() -> &'static dyn IdentityProver {
    #[cfg(feature = "proof")]
    {
        &TlsnProver
    }
    #[cfg(not(feature = "proof"))]
    {
        &DisabledProver
    }
}

#[cfg(feature = "proof")]
pub(crate) struct TlsnProver;

#[cfg(feature = "proof")]
struct TlsnPrepared {
    stmt: vtop_tlsn::statement::Statement,
    roots: vtop_tlsn::RootCertStore,
    session_id: String,
}

#[cfg(feature = "proof")]
impl TlsnProver {
    /// The server proofs are held to and its roots: VTOP's, or a test's fake one.
    fn proof_target(core: &Core) -> Result<(String, vtop_tlsn::RootCertStore), CoreError> {
        #[cfg(test)]
        if let Some(target) = core
            .shared
            .proof_target
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
        {
            return Ok(target);
        }
        let phone = (core.shared.proof.as_ref()).map_or_default(|network| network.trust_roots());
        let roots =
            vtop_tlsn::session::vtop_roots(phone).map_err(|error| failed(format!("{error:#}")))?;
        Ok((vtop_tlsn::content::VTOP_HOST.into(), roots))
    }
}

#[cfg(feature = "proof")]
impl PreparedProof for TlsnPrepared {
    fn prove<'a>(
        self: Box<Self>,
        from_socket: mpsc::UnboundedReceiver<Vec<u8>>,
        to_socket: mpsc::UnboundedSender<Vec<u8>>,
        mut on_phase: Box<dyn FnMut(ProofPhase) + Send + 'a>,
    ) -> BoxFuture<'a, Result<(), ProveError>> {
        use futures::{SinkExt, StreamExt};
        use vtop_tlsn::session::Phase;

        Box::pin(async move {
            let fill = vtop_tlsn::session::Fill {
                values: [("JSESSIONID", self.session_id.as_str())].into(),
            };
            let sink = to_socket.sink_map_err(std::io::Error::other);
            let pipe = vtop_tlsn::session::Pipe::new(from_socket.map(Ok), sink);
            let done = |phase| {
                let mapped = match phase {
                    Phase::Setup => ProofPhase::Setup,
                    Phase::Tls => ProofPhase::Tls,
                    Phase::Prove => ProofPhase::Prove,
                    Phase::Close => ProofPhase::Close,
                };
                on_phase(mapped);
            };
            // On the heap: tlsn's futures are large, and Kotlin's threads' stacks small.
            let proved = Box::pin(vtop_tlsn::session::prove_phased(
                pipe,
                &self.stmt,
                &fill,
                self.roots,
                vtop_client::sync::sleep,
                done,
            ));
            proved.await.map(drop).map_err(|error| ProveError {
                refused: error
                    .downcast_ref::<vtop_tlsn::session::Refused>()
                    .is_some(),
                message: format!("{error:#}"),
            })
        })
    }
}

#[cfg(feature = "proof")]
impl IdentityProver for TlsnProver {
    fn check_available(&self) -> Result<(), CoreError> {
        Ok(())
    }

    fn max_message(&self) -> usize {
        vtop_tlsn::session::MAX_MESSAGE
    }

    fn session_id(&self, cookies: &str) -> Option<String> {
        vtop_tlsn::content::session_id(cookies).ok()
    }

    fn prepare(
        &self,
        core: &Core,
        ticket: &str,
        device: &str,
        session_id: String,
    ) -> Result<Box<dyn PreparedProof>, CoreError> {
        let binding = vtop_tlsn::content::binding(ticket, device);
        let (host, roots) = Self::proof_target(core)?;
        let stmt = vtop_tlsn::content::Content { host, binding }
            .statement()
            .map_err(|error| failed(format!("{error:#}")))?;
        Ok(Box::new(TlsnPrepared {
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
        Err(failed("account proof is unavailable in this build"))
    }

    fn max_message(&self) -> usize {
        64 << 10
    }

    fn session_id(&self, _cookies: &str) -> Option<String> {
        None
    }

    fn prepare(
        &self,
        _core: &Core,
        _ticket: &str,
        _device: &str,
        _session_id: String,
    ) -> Result<Box<dyn PreparedProof>, CoreError> {
        Err(failed("account proof is unavailable in this build"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_prover_returns_unavailable_error() {
        let prover = DisabledProver;
        let err = prover.check_available().unwrap_err();
        assert!(err.to_string().contains("unavailable"), "{err}");
        assert!(prover.session_id("JSESSIONID=abc").is_none());
        let core = Core::for_test(std::env::temp_dir());
        let prep_err = prover.prepare(&core, "t", "d", "s".into()).err().unwrap();
        assert!(prep_err.to_string().contains("unavailable"), "{prep_err}");
    }
}
