#![forbid(unsafe_code)]
#![expect(
    clippy::print_stderr,
    reason = "a start-up failure's last line, on stderr before the exit code"
)]

use std::sync::Arc;
use std::time::Duration;

use vtop_engine::config::Config;
use vtop_engine::gmail::{DEFAULT_TOKEN_URL, GoogleOAuthRefresher};
use vtop_engine::login::CoreLogin;
use vtop_engine::verify::CoreVerifier;
use vtop_engine::{AppState, Parts, router_with_mcp};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[tokio::main]
async fn main() {
    let telemetry = vmate_server::init_tracing("vtop-engine");

    let config = match Config::from_env() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("vtop-engine: {error}");
            std::process::exit(2);
        }
    };
    let http = match build_http_client() {
        Ok(client) => client,
        Err(error) => {
            eprintln!("vtop-engine: cannot build HTTP client: {error}");
            std::process::exit(1);
        }
    };
    let listen = config.listen;
    // The MCP tools run here too, with sessions from the edge under each
    // caller's own key; the edge sends `/mcp` on to this service.
    // Sessions are kept a few minutes, so a run of tool calls asks the edge
    // (and VTOP, to check it) once.
    let sessions = Arc::new(vtop_mcp::bridge::CachedSessions::new(
        Arc::new(
            vtop_mcp::bridge::BridgeClient::new(http.clone(), config.edge_url.clone())
                .with_internal_token(config.internal_token.clone()),
        ),
        Duration::from_secs(300),
    ));
    let (mcp, mcp_evictor) = vtop_mcp::mcp_router_with_evictor(sessions, Duration::from_secs(300));
    let state = Arc::new(
        AppState::new(
            config,
            Parts {
                forwarded_login: Arc::new(CoreLogin {
                    config: vtop_client::VtopConfig::default(),
                }),
                verifier: Arc::new(CoreVerifier {
                    config: vtop_client::VtopConfig::default(),
                }),
                gmail: Arc::new(GoogleOAuthRefresher::new(http, DEFAULT_TOKEN_URL.into())),
            },
        )
        .with_mcp_evictor(mcp_evictor),
    );
    tracing::info!("starting vtop-engine on {listen}");

    let listener = match vmate_server::bind_dual_stack(listen).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("vtop-engine: cannot bind {listen}: {error}");
            std::process::exit(1);
        }
    };
    let app = router_with_mcp(state, mcp);
    let serve_result = axum::serve(listener, app)
        .with_graceful_shutdown(vmate_server::shutdown_signal())
        .await;
    telemetry.shutdown_async().await;
    if let Err(error) = serve_result {
        eprintln!("vtop-engine: {error}");
        std::process::exit(1);
    }
}

fn build_http_client() -> Result<reqwest::Client, reqwest::Error> {
    vtop_client::client::https_client(&[])
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
}
