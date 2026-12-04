#![expect(
    clippy::print_stderr,
    reason = "a start-up failure's last line, on stderr before the exit code"
)]

use std::sync::Arc;

use vtop_verifier::config::Config;
use vtop_verifier::convex::HttpConvex;
use vtop_verifier::{AppState, router};

#[tokio::main]
async fn main() {
    vmate_server::init_tracing();

    let config = match Config::from_env() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("vtop-verifier: {error}");
            std::process::exit(2);
        }
    };
    let http = match vtop_client::client::https_client(&[]).build() {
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
    if let Err(error) = axum::serve(listener, router(state))
        .with_graceful_shutdown(vmate_server::shutdown_signal())
        .await
    {
        eprintln!("vtop-verifier: {error}");
        std::process::exit(1);
    }
}
