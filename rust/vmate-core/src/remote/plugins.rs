//! Optional transport and cryptography plugins behind Cargo features (`proof`, `udp`).
//!
//! Keeping `vtop-tlsn` and `vm1` behind traits here lets the rest of `remote` compile
//! and type-check cleanly with `--no-default-features` while keeping default builds identical.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::channel::mpsc;
use futures::future::BoxFuture;

use crate::Core;
use crate::remote::account_proof::failed;
use crate::remote::udp::{UdpFetchError, UdpNetwork};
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

/// Inputs for one UDP gateway exchange.
#[cfg_attr(
    not(feature = "udp"),
    expect(
        dead_code,
        reason = "fields are read only by Vm1UdpRoute when feature \"udp\" is on"
    )
)]
pub(crate) struct UdpRequest {
    pub(crate) host: String,
    pub(crate) ports: Vec<u16>,
    pub(crate) server_key: [u8; 32],
    pub(crate) state_dir: PathBuf,
    pub(crate) request_in_handshake: bool,
    pub(crate) body: Vec<u8>,
    pub(crate) timeout: Duration,
}

/// Response and transport metrics from one UDP gateway exchange.
pub(crate) struct UdpResponse {
    pub(crate) body: Vec<u8>,
    pub(crate) handshake: bool,
    pub(crate) elapsed: Duration,
    pub(crate) bytes_up: usize,
    pub(crate) bytes_down: usize,
    pub(crate) retries: usize,
}

/// Why a UDP gateway exchange failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UdpRouteError {
    /// The gateway rejected our server key; caller refreshes `udp:keys` once.
    #[cfg_attr(
        not(feature = "udp"),
        expect(
            dead_code,
            reason = "only returned by Vm1UdpRoute when feature \"udp\" is on"
        )
    )]
    WrongKey,
    Transport(String),
}

/// UDP gateway transport plugin (vm1 over `vm1` when `feature = "udp"`, unavailable stub
/// otherwise).
pub(crate) trait UdpRoute: Send + Sync {
    /// Fails immediately when the UDP route is disabled in this build.
    fn check_available(&self) -> Result<(), UdpFetchError>;

    /// Sends one encoded request to the UDP gateway and returns its response.
    fn exchange<'a>(
        &'a self,
        network: Arc<dyn UdpNetwork>,
        request: UdpRequest,
    ) -> BoxFuture<'a, Result<UdpResponse, UdpRouteError>>;
}

/// The active [`UdpRoute`] for this build's feature set.
pub(crate) fn udp_route() -> &'static dyn UdpRoute {
    #[cfg(feature = "udp")]
    {
        &Vm1UdpRoute
    }
    #[cfg(not(feature = "udp"))]
    {
        &DisabledUdpRoute
    }
}

#[cfg(feature = "udp")]
pub(crate) struct Vm1UdpRoute;

#[cfg(feature = "udp")]
mod vm1_udp {
    use std::fs::{self, File, OpenOptions};
    use std::io::{self, Read, Seek, SeekFrom, Write};
    use std::net::{IpAddr, SocketAddr};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use vm1::client::{self as wire, ClientConfig, SessionSlot, StateStore, WireError};

    use super::{UdpRequest, UdpResponse, UdpRoute, UdpRouteError, Vm1UdpRoute};
    use crate::remote::udp::{UdpFetchError, UdpNetwork, UdpSocket};
    use crate::store::write_atomic;
    use futures::future::BoxFuture;

    /// On-disk `vm1::client::StateStore` over `udp/*`, using the app's single `write_atomic`
    /// implementation for key-value files and OS-locked `session.N` files for concurrent runs.
    pub(super) struct DirStore(pub(super) PathBuf);

    pub(super) struct FileSlot(File);

    impl SessionSlot for FileSlot {
        fn read(&mut self) -> io::Result<Option<Vec<u8>>> {
            self.0.seek(SeekFrom::Start(0))?;
            let mut bytes = Vec::new();
            self.0.read_to_end(&mut bytes)?;
            Ok((!bytes.is_empty()).then_some(bytes))
        }

        fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
            self.0.set_len(0)?;
            self.0.seek(SeekFrom::Start(0))?;
            self.0.write_all(bytes)?;
            self.0.sync_all()
        }
    }

    impl StateStore for DirStore {
        type Slot = FileSlot;

        fn load(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
            match fs::read(self.0.join(name)) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(error),
            }
        }

        fn save(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
            fs::create_dir_all(&self.0)?;
            write_atomic(&self.0.join(name), bytes)
        }

        fn claim_slot(&self, slots: usize) -> Option<Self::Slot> {
            fs::create_dir_all(&self.0).ok()?;
            (0..slots).find_map(|i| {
                let file = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create(true)
                    .truncate(false)
                    .open(self.0.join(format!("session.{i}")))
                    .ok()?;
                file.try_lock().ok()?;
                Some(FileSlot(file))
            })
        }
    }

    struct Foreign(Arc<dyn UdpNetwork>);

    /// Closed when the fetch drops it.
    struct Opened(Arc<dyn UdpSocket>);

    impl Drop for Opened {
        fn drop(&mut self) {
            self.0.shutdown();
        }
    }

    fn millis_until(until: Instant) -> u32 {
        let left = until.saturating_duration_since(Instant::now()).as_millis();
        u32::try_from(left).unwrap_or(u32::MAX).max(1)
    }

    impl wire::Net for Foreign {
        type Socket = Opened;

        async fn bind(&self, _ipv6: bool) -> io::Result<Opened> {
            self.0.open().map(Opened).map_err(io::Error::other)
        }

        async fn sleep(&self, duration: Duration) {
            vtop_client::sync::sleep(duration).await;
        }

        async fn resolve(&self, host: &str, _port: u16, until: Instant) -> Vec<IpAddr> {
            let found = self.0.resolve(host.into(), millis_until(until)).await;
            let found = found.unwrap_or_default();
            found.iter().filter_map(|ip| ip.parse().ok()).collect()
        }
    }

    impl wire::Socket for Opened {
        async fn send_to(&self, packet: &[u8], to: SocketAddr) -> io::Result<()> {
            let sent = self.0.send(to.ip().to_string(), to.port(), packet.to_vec());
            sent.await.map_err(io::Error::other)
        }

        async fn recv_from(&self, buf: &mut [u8], until: Instant) -> Option<(usize, SocketAddr)> {
            let datagram = self.0.receive(millis_until(until)).await.ok()??;
            let n = datagram.data.len().min(buf.len());
            if let (Some(to), Some(from)) = (buf.get_mut(..n), datagram.data.get(..n)) {
                to.copy_from_slice(from);
            }
            Some((n, SocketAddr::new(datagram.ip.parse().ok()?, datagram.port)))
        }
    }

    impl UdpRoute for Vm1UdpRoute {
        fn check_available(&self) -> Result<(), UdpFetchError> {
            Ok(())
        }

        fn exchange<'a>(
            &'a self,
            network: Arc<dyn UdpNetwork>,
            request: UdpRequest,
        ) -> BoxFuture<'a, Result<UdpResponse, UdpRouteError>> {
            Box::pin(async move {
                let net = Foreign(network);
                let store = DirStore(request.state_dir);
                let config = ClientConfig {
                    host: request.host,
                    ports: request.ports,
                    server_key: request.server_key,
                    request_in_handshake: request.request_in_handshake,
                };
                match wire::fetch_over(&net, &store, &config, &request.body, request.timeout).await
                {
                    Ok(fetched) => Ok(UdpResponse {
                        body: fetched.body,
                        handshake: fetched.handshake,
                        elapsed: fetched.elapsed,
                        bytes_up: fetched.bytes_up,
                        bytes_down: fetched.bytes_down,
                        retries: fetched.retries,
                    }),
                    Err(WireError::WrongKey) => Err(UdpRouteError::WrongKey),
                    Err(error) => Err(UdpRouteError::Transport(error.to_string())),
                }
            })
        }
    }
}

#[cfg(any(test, not(feature = "udp")))]
pub(crate) struct DisabledUdpRoute;

#[cfg(any(test, not(feature = "udp")))]
impl UdpRoute for DisabledUdpRoute {
    fn check_available(&self) -> Result<(), UdpFetchError> {
        Err(UdpFetchError::Transport(
            "UDP route is unavailable in this build".into(),
        ))
    }

    fn exchange<'a>(
        &'a self,
        _network: Arc<dyn UdpNetwork>,
        _request: UdpRequest,
    ) -> BoxFuture<'a, Result<UdpResponse, UdpRouteError>> {
        Box::pin(async {
            Err(UdpRouteError::Transport(
                "UDP route is unavailable in this build".into(),
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::udp::UdpSocket;
    use crate::transport::TransportError;

    struct NoopUdpNetwork;

    #[async_trait::async_trait]
    impl UdpNetwork for NoopUdpNetwork {
        fn open(&self) -> Result<Arc<dyn UdpSocket>, TransportError> {
            Err(TransportError::Other {
                reason: "unused".into(),
            })
        }

        async fn resolve(
            &self,
            _host: String,
            _timeout_ms: u32,
        ) -> Result<Vec<String>, TransportError> {
            Ok(Vec::new())
        }
    }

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

    #[cfg(feature = "udp")]
    #[test]
    fn dir_store_saves_atomically_and_locks_session_slots() {
        use vm1::client::{SessionSlot, StateStore};

        let dir = std::env::temp_dir().join(format!(
            "vmate-dir-store-{}-{}",
            std::process::id(),
            crate::obs::mint_flow_id("dir_store")
        ));
        let store = vm1_udp::DirStore(dir.clone());
        assert_eq!(store.load("device.key").unwrap(), None);
        store.save("device.key", b"abcd").unwrap();
        assert_eq!(
            store.load("device.key").unwrap().as_deref(),
            Some(&b"abcd"[..])
        );

        let mut first = store.claim_slot(2).expect("first slot");
        assert_eq!(first.read().unwrap(), None);
        first.write(b"session-a").unwrap();
        assert_eq!(first.read().unwrap().as_deref(), Some(&b"session-a"[..]));

        let mut second = store.claim_slot(2).expect("second slot");
        assert_eq!(second.read().unwrap(), None);
        assert!(store.claim_slot(2).is_none(), "all slots busy");

        drop(first);
        let mut reused = store.claim_slot(2).expect("reused first slot");
        assert_eq!(reused.read().unwrap().as_deref(), Some(&b"session-a"[..]));

        drop(second);
        drop(reused);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn disabled_udp_route_returns_unavailable_error() {
        let route = DisabledUdpRoute;
        let err = route.check_available().unwrap_err();
        assert!(err.to_string().contains("unavailable"), "{err}");
        let request = UdpRequest {
            host: "127.0.0.1".into(),
            ports: vec![3478],
            server_key: [0; 32],
            state_dir: PathBuf::new(),
            request_in_handshake: true,
            body: Vec::new(),
            timeout: Duration::from_secs(1),
        };
        let err = route
            .exchange(Arc::new(NoopUdpNetwork), request)
            .await
            .err()
            .unwrap();
        assert_eq!(
            err,
            UdpRouteError::Transport("UDP route is unavailable in this build".into())
        );
    }
}
