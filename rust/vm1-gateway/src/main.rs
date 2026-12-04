//! `vm1-gateway`: UDP mode's gateway, next to the engine on hawk.
//!
//! Environment, every one required (the deploy's compose sets them all):
//! `ENGINE_URL` (the engine's base URL), `CONVEX_URL` (Convex's HTTP actions),
//! `GATEWAY_TOKEN` (its own bearer token, which the engine takes for fetches
//! and sign-ins and Convex for `/internal/udp-keys`), `UDP_HOST` (the public
//! address the app sends UDP to), `UDP_PORTS` (comma-separated), `BIND` (the
//! address to listen on) and `GATEWAY_DATA_DIR` (where its keys are kept).

use vm1_gateway::{Config, bind, run};
use vmate_server::EnvConfig;

#[tokio::main]
async fn main() {
    vmate_server::init_tracing();
    let env = EnvConfig::from_env();
    let bound = async {
        let ports: Vec<u16> = env
            .required("UDP_PORTS")
            .map_err(|e| e.0)?
            .split(',')
            .map(|s| {
                s.trim()
                    .parse()
                    .map_err(|_| "UDP_PORTS has an invalid port".to_string())
            })
            .collect::<Result<_, _>>()?;
        let config = Config {
            engine_url: env.http_url("ENGINE_URL").map_err(|e| e.0)?,
            edge_url: env.http_url("CONVEX_URL").map_err(|e| e.0)?,
            login_poll: std::time::Duration::from_secs(2),
            token: env.required("GATEWAY_TOKEN").map_err(|e| e.0)?,
            host: env.required("UDP_HOST").map_err(|e| e.0)?,
            data_dir: env.required("GATEWAY_DATA_DIR").map_err(|e| e.0)?.into(),
            ports,
        };
        let sockets = bind(&env.required("BIND").map_err(|e| e.0)?, &config.ports).await?;
        Ok::<_, String>((config, sockets))
    };
    match bound.await {
        Ok((config, sockets)) => run(config, sockets).await,
        Err(e) => {
            #[expect(
                clippy::print_stderr,
                reason = "the configuration error, before tracing can say it"
            )]
            {
                eprintln!("vm1-gateway: {e}");
            }
            std::process::exit(2);
        }
    }
}
