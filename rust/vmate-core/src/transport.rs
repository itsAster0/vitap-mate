//! VTOP traffic through the app's HTTP stack (OkHttp): Kotlin implements
//! [`crate::host::NetPort`] for one hop; vtop-client follows redirects, decides retries and reads and
//! writes the cookies (in the app's `CookieManager`, see [`crate::store::cookies`]). Mail forwarding
//! sends its edge calls through it too. Without one set (host tests), vtop-client's default transport.

use std::cell::RefCell;
use std::sync::Arc;

use vtop_client::client::{Hop, HopFuture, HopResponse, Transport};

use crate::Shared;
use crate::host::NetPort;
pub use vmate_domain::host::{Header, HttpRequest, HttpResponse, TransportError};

thread_local! {
    /// The flow of the [`crate::traced`] call being polled on this thread, sent as
    /// `x-request-id`.
    static FLOW: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The flow of the call being polled on this thread (empty outside one).
pub(crate) fn flow() -> String {
    FLOW.with_borrow(Clone::clone).unwrap_or_default()
}

/// Runs `work` with `flow` set in [`FLOW`] around each poll, whichever thread polls it.
pub(crate) async fn with_flow<F: Future>(flow: String, work: F) -> F::Output {
    crate::runtime::scoped(&FLOW, flow, work).await
}

/// Direct [`vtop_client::client::Transport`] over [`NetPort::http_send`].
pub(crate) struct NetTransport(pub(crate) Arc<dyn NetPort>);

impl std::fmt::Debug for NetTransport {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("NetTransport")
    }
}

impl Transport for NetTransport {
    fn send(&self, hop: Hop) -> HopFuture<'_> {
        Box::pin(async move {
            use vtop_client::client::TransportError as Core;
            let header = |(name, value)| Header { name, value };
            let mut headers: Vec<Header> = hop.headers.into_iter().map(header).collect();
            let has_id = headers
                .iter()
                .any(|h| h.name.eq_ignore_ascii_case("x-request-id"));
            if let (false, Some(flow)) = (has_id, FLOW.with_borrow(Clone::clone)) {
                headers.push(header(("x-request-id".to_string(), flow)));
            }
            let millis = |duration: std::time::Duration| {
                u32::try_from(duration.as_millis()).unwrap_or(u32::MAX)
            };
            let request = HttpRequest {
                method: hop.method,
                url: hop.url,
                headers,
                body: hop.body,
                timeout_ms: millis(hop.timeout),
                connect_timeout_ms: millis(hop.connect_timeout),
                download_to: hop
                    .download_to
                    .map(|path| path.to_string_lossy().into_owned()),
            };
            let response = self
                .0
                .http_send(request)
                .await
                .map_err(|error| match error {
                    TransportError::Timeout { reason } => Core::Timeout(reason),
                    TransportError::Connect { reason } => Core::Connect(reason),
                    TransportError::Other { reason } => Core::Other(reason),
                })?;
            let headers = response.headers.into_iter();
            let headers = headers.map(|h| (h.name, h.value)).collect();
            Ok(match response.saved_size {
                Some(size) => HopResponse::saved(response.status, headers, response.url, size),
                None => HopResponse::whole(response.status, headers, response.url, response.body),
            })
        })
    }
}

/// The app's transport ([`NetTransport`] over [`NetPort`]), else vtop-client's default (none in
/// the app build: vtop-client comes without reqwest), behind the route switch
/// ([`crate::remote::route::Routed`]).
pub(crate) fn current(shared: &Arc<Shared>) -> vtop_client::VtopResult<Arc<dyn Transport>> {
    let inner = match &shared.http {
        Some(transport) => transport.clone(),
        None => vtop_client::client::default_transport(&crate::dev::vtop_config(shared))?,
    };
    Ok(Arc::new(crate::remote::route::Routed(
        inner,
        shared.clone(),
    )))
}

/// The intermediate CA VTOP leaves out of its chain (PEM), for the app's TLS to trust too.
pub fn vtop_intermediate_ca() -> String {
    vtop_client::client::VITAP_INTERMEDIATE_CA_PEM.to_string()
}

#[cfg(test)]
mod tests;
