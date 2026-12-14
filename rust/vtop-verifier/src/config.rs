//! Verifier settings, read from the environment.

use std::net::SocketAddr;
use std::time::Duration;

pub use vmate_server::ConfigError;
use vmate_server::EnvConfig;

/// Default concurrent proofs (`MAX_PROOFS` when unset): Burn-After-Proving holds only a small
/// TLS transcript (~264 KiB max) and verifies in <1 ms with no MPC memory bottleneck.
pub const DEFAULT_MAX_CONCURRENT: usize = 64;

/// No `Debug`: it holds the token.
#[derive(Clone)]
pub struct Config {
    /// Convex, which holds the tickets and takes the verdicts (`CONVEX_URL`).
    pub convex_url: String,
    /// The bearer token Convex takes on its two proof routes only (`VERIFIER_TOKEN`).
    pub token: String,
    /// Proofs running at once (`MAX_PROOFS`, defaults to [`DEFAULT_MAX_CONCURRENT`]): each holds
    /// a short-lived TLS 1.2 TCP relay to VTOP and verifies the revealed scalar in <1 ms.
    pub max_proofs: usize,
    /// Sockets that may wait for a slot (`MAX_QUEUE`); past it, `503 proof_busy`.
    pub max_queue: usize,
    /// How long a socket waits for a slot (`QUEUE_WAIT_SECS`) before `proof_busy`.
    pub queue_wait: Duration,
    /// Proxies in front that each append the address they saw to `X-Forwarded-For`
    /// (`PROXY_HOPS`): 3 behind Railway Edge + origin proxy + Caddy (4 with Cloudflare
    /// orange-cloud). The phone's address is that many entries from the end; earlier ones it may
    /// have made up.
    pub proxy_hops: usize,
    pub listen: SocketAddr,
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
    }

    /// Reads settings through `lookup`, so tests need not touch the process environment.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let max_proofs = match lookup("MAX_PROOFS")
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
        {
            Some(raw) => match raw.parse::<usize>() {
                Ok(0) => return Err(ConfigError("MAX_PROOFS must be at least 1".into())),
                Ok(value) => value,
                Err(_) => return Err(ConfigError("MAX_PROOFS has an invalid value".into())),
            },
            None => DEFAULT_MAX_CONCURRENT,
        };
        let env = EnvConfig::from_lookup(lookup);
        Ok(Self {
            convex_url: env.http_url("CONVEX_URL")?,
            token: env.token("VERIFIER_TOKEN")?,
            max_proofs,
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

    const REQUIRED: [(&str, &str); 6] = [
        ("CONVEX_URL", "https://convex.example/"),
        ("VERIFIER_TOKEN", TOKEN),
        ("MAX_QUEUE", "64"),
        ("QUEUE_WAIT_SECS", "60"),
        ("PROXY_HOPS", "1"),
        ("PORT", "8080"),
    ];

    fn config(extra: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let mut vars = HashMap::from(REQUIRED);
        vars.extend(extra.iter().copied());
        Config::from_lookup(|name| vars.get(name).map(|v| (*v).to_string()))
    }

    #[test]
    fn reads_every_setting_and_defaults_max_proofs() {
        let c = config(&[]).unwrap();
        assert_eq!(c.convex_url, "https://convex.example");
        assert_eq!(c.token, TOKEN);
        assert_eq!(
            (c.max_proofs, c.max_queue, c.proxy_hops),
            (DEFAULT_MAX_CONCURRENT, 64, 1)
        );
        assert_eq!(c.queue_wait, Duration::from_secs(60));
        assert_eq!(c.listen.port(), 8080);

        let c = config(&[
            ("MAX_PROOFS", "16"),
            ("MAX_QUEUE", "0"),
            ("QUEUE_WAIT_SECS", "5"),
        ])
        .unwrap();
        assert_eq!((c.max_proofs, c.max_queue), (16, 0));
        assert_eq!(c.queue_wait, Duration::from_secs(5));
    }

    #[test]
    fn refuses_bad_values() {
        for (name, value) in [
            ("CONVEX_URL", "convex.example"),
            ("VERIFIER_TOKEN", "short"),
            ("MAX_PROOFS", "0"),
            ("MAX_PROOFS", "many"),
            ("PROXY_HOPS", "0"),
            ("QUEUE_WAIT_SECS", "soon"),
        ] {
            assert!(config(&[(name, value)]).is_err(), "{name}={value}");
        }
        for (missing, _) in REQUIRED {
            let vars: HashMap<&str, &str> = REQUIRED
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
