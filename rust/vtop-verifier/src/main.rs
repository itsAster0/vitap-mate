#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]
#![expect(
    clippy::print_stderr,
    reason = "a start-up failure's last line, on stderr before the exit code"
)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use vtop_verifier::config::Config;
use vtop_verifier::convex::HttpConvex;
use vtop_verifier::{AppState, router};

#[tokio::main]
async fn main() {
    let telemetry = vmate_server::init_tracing("vtop-verifier");

    let config = match Config::from_env() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("vtop-verifier: {error}");
            std::process::exit(2);
        }
    };
    let http = match vtop_client::client::https_client(&[])
        .connect_timeout(Duration::from_secs(10))
        .build()
    {
        Ok(http) => http,
        Err(error) => {
            eprintln!("vtop-verifier: no HTTP client: {error}");
            std::process::exit(1);
        }
    };
    let convex = Arc::new(HttpConvex {
        http,
        base_url: config.convex_url.clone(),
        token: config.token.clone(),
    });
    let state = Arc::new(AppState::new(&config, convex));
    let listen = config.listen;
    tracing::info!(
        max_proofs = config.max_proofs,
        max_queue = config.max_queue,
        queue_wait_secs = config.queue_wait.as_secs(),
        "starting vtop-verifier on {listen}"
    );

    let listener = match vmate_server::bind_dual_stack(listen).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("vtop-verifier: cannot bind {listen}: {error}");
            std::process::exit(1);
        }
    };
    let serve_result = axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(vmate_server::shutdown_signal())
    .await;
    telemetry.shutdown_async().await;
    if let Err(error) = serve_result {
        eprintln!("vtop-verifier: {error}");
        std::process::exit(1);
    }
}
