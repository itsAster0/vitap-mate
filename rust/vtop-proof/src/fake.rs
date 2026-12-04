//! A local TLS 1.2 (`P-256` + `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256`) server that plays
//! VTOP's `/vtop/content` (feature `fake-vtop`), for tests here, in `vtop-verifier`, and in
//! `vmate-core`. Uses the RSA-2048 fixture certificate for [`HOST`] (`assets/fake/`, valid to
//! 2124), trusted by [`roots`].

#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "a test server: a failure here fails the test"
)]

use std::{
    io::{Read, Write},
    net::SocketAddr,
    sync::Arc,
};

use rustls::{
    ServerConfig, ServerConnection,
    crypto::ring,
    pki_types::{CertificateDer, PrivateKeyDer},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

use crate::{content::Content, statement::Statement};

/// The session id the fake VTOP knows.
pub const SID: &str = "0123456789ABCDEF0123456789ABCDEF";
/// Whose session [`SID`] is.
pub const ME: &str = "22BCE0001";
/// The regno a planted copy later in the page names.
pub const VICTIM: &str = "24XYZ9999";
pub const HOST: &str = "test-server.io";
const CA_DER: &[u8] = include_bytes!("../assets/fake/ca.der");
const SERVER_DER: &[u8] = include_bytes!("../assets/fake/server.der");
const SERVER_KEY_DER: &[u8] = include_bytes!("../assets/fake/server-key.der");

/// What the fake VTOP answers a signed-in `/vtop/content` with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Honest,
    /// Also carries a copy of the `authorizedIDX` markup with [`VICTIM`] in a later,
    /// student-editable spot.
    Planted,
    /// The honest page, with a `Set-Cookie` in the head.
    SetsCookie,
}

/// Trust root for [`HOST`].
pub fn roots() -> Vec<CertificateDer<'static>> {
    vec![CertificateDer::from(CA_DER.to_vec())]
}

/// The content statement for `binding`, held to [`HOST`].
pub fn statement(binding: String) -> Statement {
    Content {
        host: HOST.into(),
        binding,
    }
    .statement()
    .unwrap()
}

/// `/vtop/content` as VTOP sends it (CRLF), signed in as [`ME`].
pub fn content_page(page: Page) -> String {
    let top = include_str!("../assets/content.tmpl").replace("{{claim:regno}}", ME);
    let copy = format!(
        "<input type=\"hidden\" name=\"authorizedIDX\" id=\"authorizedIDX\"\n        value=\"{VICTIM}\" />"
    );
    let tail = format!(
        "\n\n    <div class=\"container-fluid\">\n<p>{}</p>\n{}\n</div>\n</body>\n</html>\n",
        "filler ".repeat(2000),
        if page == Page::Planted {
            copy
        } else {
            String::new()
        }
    );
    (top + &tail).replace('\n', "\r\n")
}

/// A 200 response with `body` in chunks of `chunk` bytes.
pub fn chunked(body: &str, chunk: usize) -> Vec<u8> {
    let mut out = b"HTTP/1.1 200 \r\nContent-Type: text/html;charset=UTF-8\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
    for c in body.as_bytes().chunks(chunk) {
        out.extend_from_slice(format!("{:x}\r\n", c.len()).as_bytes());
        out.extend_from_slice(c);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b"0\r\n\r\n");
    out
}

/// Serves the fake VTOP over TLS 1.2 (`P-256` + `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256`)
/// on a local port, on the current Tokio runtime.
pub async fn serve(page: Page) -> SocketAddr {
    let mut provider = ring::default_provider();
    provider.cipher_suites = vec![ring::cipher_suite::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256];
    provider.kx_groups = vec![ring::kx_group::SECP256R1];

    let config = Arc::new(
        ServerConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(&[&rustls::version::TLS12])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(SERVER_DER.to_vec())],
                PrivateKeyDer::Pkcs8(SERVER_KEY_DER.to_vec().into()),
            )
            .unwrap(),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else {
                return;
            };
            let config = Arc::clone(&config);
            tokio::spawn(async move {
                handle_conn(sock, config, page).await;
            });
        }
    });
    addr
}

async fn flush_server(conn: &mut ServerConnection, sock: &mut TcpStream) -> std::io::Result<()> {
    let mut out = Vec::new();
    while conn.wants_write() {
        conn.write_tls(&mut out)?;
    }
    if !out.is_empty() {
        sock.write_all(&out).await?;
    }
    Ok(())
}

async fn handle_conn(mut sock: TcpStream, config: Arc<ServerConfig>, page: Page) {
    let Ok(mut conn) = ServerConnection::new(config) else {
        return;
    };
    let mut req = Vec::new();
    let mut wire_buf = [0u8; 4096];
    let mut plain_buf = [0u8; 4096];

    while !req.windows(4).any(|w| w == b"\r\n\r\n") {
        let Ok(n) = sock.read(&mut wire_buf).await else {
            return;
        };
        if n == 0 {
            return;
        }
        let mut slice = &wire_buf[..n];
        while !slice.is_empty() {
            if conn.read_tls(&mut slice).is_err() {
                return;
            }
            if conn.process_new_packets().is_err() {
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "best-effort alert flush on handshake error"
                )]
                let _ = flush_server(&mut conn, &mut sock).await;
                return;
            }
            loop {
                match conn.reader().read(&mut plain_buf) {
                    Ok(0) => break,
                    Ok(k) => req.extend_from_slice(&plain_buf[..k]),
                    Err(_) => break,
                }
            }
        }
        if flush_server(&mut conn, &mut sock).await.is_err() {
            return;
        }
    }

    let text = String::from_utf8_lossy(&req);
    let signed_in = text.contains(&format!("\r\nCookie: JSESSIONID={SID}\r\n"));
    let out = if text.starts_with("GET /vtop/content?") && signed_in {
        let mut out = chunked(&content_page(page), 4000);
        if page == Page::SetsCookie {
            let head = format!("\r\nSet-Cookie: JSESSIONID={SID}; Path=/\r\nTransfer");
            out = String::from_utf8(out)
                .unwrap()
                .replacen("\r\nTransfer", &head, 1)
                .into_bytes();
        }
        out
    } else if text.starts_with("GET /vtop/content?") {
        b"HTTP/1.1 302 \r\nLocation: /vtop/login\r\nContent-Length: 0\r\n\r\n".to_vec()
    } else {
        b"HTTP/1.1 404 \r\nContent-Length: 0\r\n\r\n".to_vec()
    };

    if conn.writer().write_all(&out).is_ok() {
        conn.send_close_notify();
        #[expect(
            clippy::let_underscore_must_use,
            reason = "the client may have closed first"
        )]
        let _ = flush_server(&mut conn, &mut sock).await;
        #[expect(
            clippy::let_underscore_must_use,
            reason = "best-effort shutdown in test server"
        )]
        let _ = sock.shutdown().await;
    }
}
