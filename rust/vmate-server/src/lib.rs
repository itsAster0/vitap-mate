//! Shared boilerplate for server binaries (`vtop-engine`, `vtop-verifier`, `vm1-gateway`,
//! `vtop-mcp`). Never depended on by phone/Android crates.

#![forbid(unsafe_code)]

#[cfg(feature = "http")]
pub mod http;

#[cfg(feature = "http")]
pub use http::{bearer_token, healthz};

use std::io::IsTerminal;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::str::FromStr;

use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

/// Initializes structured tracing from `RUST_LOG` (defaulting to `info`), disabling ANSI escape
/// sequences when stdout is not a terminal (e.g. Docker / Railway log collectors).
pub fn init_tracing() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_ansi(std::io::stdout().is_terminal())
        .init();
}

/// Configuration validation error returned by [`EnvConfig`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(pub String);

impl std::fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

/// Strict environment reader where every requested setting is required and validated.
pub struct EnvConfig<F> {
    lookup: F,
}

impl EnvConfig<fn(&str) -> Option<String>> {
    /// Reads settings from the process environment, treating empty values as absent.
    pub fn from_env() -> Self {
        Self {
            lookup: |name| std::env::var(name).ok().filter(|value| !value.is_empty()),
        }
    }
}

impl<F: Fn(&str) -> Option<String>> EnvConfig<F> {
    /// Reads settings through `lookup`, so tests need not mutate the process environment.
    pub fn from_lookup(lookup: F) -> Self {
        Self { lookup }
    }

    /// Reads a required non-empty setting, trimmed of surrounding whitespace.
    pub fn required(&self, name: &str) -> Result<String, ConfigError> {
        (self.lookup)(name)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| ConfigError(format!("{name} is required")))
    }

    /// Reads and parses a required setting via [`FromStr`].
    pub fn parse<T: FromStr>(&self, name: &str) -> Result<T, ConfigError> {
        self.required(name)?
            .parse()
            .map_err(|_| ConfigError(format!("{name} has an invalid value")))
    }

    /// Reads a required positive `usize` (`>= 1`).
    pub fn at_least_one(&self, name: &str) -> Result<usize, ConfigError> {
        match self.parse::<usize>(name)? {
            0 => Err(ConfigError(format!("{name} must be at least 1"))),
            value => Ok(value),
        }
    }

    /// Reads a required `http://` or `https://` URL, stripping trailing slashes.
    pub fn http_url(&self, name: &str) -> Result<String, ConfigError> {
        let url = self.required(name)?.trim_end_matches('/').to_string();
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return Err(ConfigError(format!("{name} must be an HTTP(S) URL")));
        }
        Ok(url)
    }

    /// Reads a required shared bearer token of at least 32 characters.
    pub fn token(&self, name: &str) -> Result<String, ConfigError> {
        let value = self.required(name)?;
        if value.len() < 32 {
            return Err(ConfigError(format!(
                "{name} must be at least 32 characters"
            )));
        }
        Ok(value)
    }

    /// Reads a required port number as `[::]:<port>` for [`bind_dual_stack`].
    pub fn listen_port(&self, name: &str) -> Result<SocketAddr, ConfigError> {
        let port: u16 = self.parse(name)?;
        Ok(SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)))
    }
}

/// Binds `listen`, falling back to `0.0.0.0:<port>` when an IPv6 bind fails on IPv4-only hosts.
pub async fn bind_dual_stack(listen: SocketAddr) -> std::io::Result<TcpListener> {
    match TcpListener::bind(listen).await {
        Err(error) if listen.is_ipv6() => {
            let ipv4 = SocketAddr::from((Ipv4Addr::UNSPECIFIED, listen.port()));
            tracing::info!("cannot bind {listen} ({error}); using {ipv4}");
            TcpListener::bind(ipv4).await
        }
        bound => bound,
    }
}

/// Completes on SIGINT (Ctrl-C) or SIGTERM (Unix) for graceful server shutdown.
pub async fn shutdown_signal() {
    let ctrl_c = async {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "an error ends the wait, as a ctrl-c would"
        )]
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn env_config_validates_fields() {
        let vars = HashMap::from([
            ("URL", "  https://example.test/// "),
            ("BAD_URL", "example.test"),
            ("TOKEN", "abcdefghijklmnopqrstuvwxyz012345"),
            ("SHORT_TOKEN", "too-short"),
            ("COUNT", "4"),
            ("ZERO", "0"),
            ("PORT", "8080"),
            ("BLANK", "   "),
        ]);
        let env = EnvConfig::from_lookup(|name| vars.get(name).map(|v| (*v).to_string()));

        assert_eq!(env.http_url("URL").unwrap(), "https://example.test");
        assert_eq!(
            env.http_url("BAD_URL").unwrap_err().0,
            "BAD_URL must be an HTTP(S) URL"
        );
        assert_eq!(
            env.token("TOKEN").unwrap(),
            "abcdefghijklmnopqrstuvwxyz012345"
        );
        assert_eq!(
            env.token("SHORT_TOKEN").unwrap_err().0,
            "SHORT_TOKEN must be at least 32 characters"
        );
        assert_eq!(env.at_least_one("COUNT").unwrap(), 4);
        assert_eq!(
            env.at_least_one("ZERO").unwrap_err().0,
            "ZERO must be at least 1"
        );
        assert_eq!(env.listen_port("PORT").unwrap().port(), 8080);
        assert_eq!(env.required("BLANK").unwrap_err().0, "BLANK is required");
        assert_eq!(
            env.required("MISSING").unwrap_err().0,
            "MISSING is required"
        );
    }

    #[tokio::test]
    async fn bind_dual_stack_binds_ephemeral_port() {
        let listener = bind_dual_stack(SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)))
            .await
            .unwrap();
        assert_ne!(listener.local_addr().unwrap().port(), 0);
    }
}
