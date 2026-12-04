//! Verifier settings, read from the environment.

use std::net::SocketAddr;
use std::time::Duration;

pub use vmate_server::ConfigError;
use vmate_server::EnvConfig;

/// No `Debug`: it holds the token.
#[derive(Clone)]
pub struct Config {
    /// Convex, which holds the tickets and takes the verdicts (`CONVEX_URL`).
    pub convex_url: String,
    /// The bearer token Convex takes on its two proof routes only (`VERIFIER_TOKEN`).
    pub token: String,
    /// Proofs running at once (`MAX_PROOFS`): each holds a TLS relay to VTOP and a few
    /// seconds of ZK work.
    pub max_proofs: usize,
    /// Sockets that may wait for a slot (`MAX_QUEUE`); past it, `503 proof_busy`.
    pub max_queue: usize,
    /// How long a socket waits for a slot (`QUEUE_WAIT_SECS`) before `proof_busy`.
    pub queue_wait: Duration,
    /// Proxies in front that each append the address they saw to `X-Forwarded-For`
    /// (`PROXY_HOPS`): 1 for hawk's Caddy alone. The phone's address is that many entries from
    /// the end; earlier ones it may have made up.
    pub proxy_hops: usize,
    pub listen: SocketAddr,
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_env_config(&EnvConfig::from_env())
    }

    /// Reads settings through `lookup`, so tests need not touch the process environment.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        Self::from_env_config(&EnvConfig::from_lookup(lookup))
    }

    fn from_env_config<F: Fn(&str) -> Option<String>>(
        env: &EnvConfig<F>,
    ) -> Result<Self, ConfigError> {
        Ok(Self {
            convex_url: env.http_url("CONVEX_URL")?,
            token: env.token("VERIFIER_TOKEN")?,
            max_proofs: env.at_least_one("MAX_PROOFS")?,
            max_queue: env.parse("MAX_QUEUE")?,
            queue_wait: Duration::from_secs(env.parse("QUEUE_WAIT_SECS")?),
            proxy_hops: env.at_least_one("PROXY_HOPS")?,
            listen: env.listen_port("PORT")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const TOKEN: &str = "verifier-token-verifier-token-verifier";

    const ALL: [(&str, &str); 7] = [
        ("CONVEX_URL", "https://convex.example/"),
        ("VERIFIER_TOKEN", TOKEN),
        ("MAX_PROOFS", "4"),
        ("MAX_QUEUE", "64"),
        ("QUEUE_WAIT_SECS", "60"),
        ("PROXY_HOPS", "1"),
        ("PORT", "8080"),
    ];

    fn config(extra: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let mut vars = HashMap::from(ALL);
        vars.extend(extra.iter().copied());
        Config::from_lookup(|name| vars.get(name).map(|v| (*v).to_string()))
    }

    #[test]
    fn reads_every_setting() {
        let c = config(&[]).unwrap();
        assert_eq!(c.convex_url, "https://convex.example");
        assert_eq!(c.token, TOKEN);
        assert_eq!((c.max_proofs, c.max_queue, c.proxy_hops), (4, 64, 1));
        assert_eq!(c.queue_wait, Duration::from_secs(60));
        assert_eq!(c.listen.port(), 8080);
        let c = config(&[
            ("MAX_PROOFS", "8"),
            ("MAX_QUEUE", "0"),
            ("QUEUE_WAIT_SECS", "5"),
        ])
        .unwrap();
        assert_eq!((c.max_proofs, c.max_queue), (8, 0));
        assert_eq!(c.queue_wait, Duration::from_secs(5));
    }

    #[test]
    fn refuses_bad_values() {
        for (name, value) in [
            ("CONVEX_URL", "convex.example"),
            ("VERIFIER_TOKEN", "short"),
            ("MAX_PROOFS", "0"),
            ("PROXY_HOPS", "0"),
            ("QUEUE_WAIT_SECS", "soon"),
        ] {
            assert!(config(&[(name, value)]).is_err(), "{name}={value}");
        }
        for (missing, _) in ALL {
            let vars: HashMap<&str, &str> = ALL
                .into_iter()
                .filter(|(name, _)| *name != missing)
                .collect();
            let error = Config::from_lookup(|name| vars.get(name).map(|v| (*v).to_string()))
                .err()
                .unwrap();
            assert_eq!(error.0, format!("{missing} is required"));
        }
    }
}
