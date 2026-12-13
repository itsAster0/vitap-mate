//! The verifier: checks a phone's Burn-After-Proving TLS 1.2 proof of its regno
//! (`GET /proof/v2?ticket=`, see `proof`) and reports the verdict to Convex. Stateless: tickets,
//! verdicts and owner hashes are Convex's, and it holds only the proofs in flight and
//! `VERIFIER_TOKEN`, which Convex takes on its two proof routes only.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

pub mod config;
pub mod convex;
pub mod proof;
pub mod queue;

use std::sync::Arc;

use axum::Router;
use axum::middleware;
use axum::routing::get;

use config::Config;
use convex::ConvexLink;
use proof::{ProofGate, ProofTarget, ProofTimeouts};
use queue::Queue;

pub struct AppState {
    pub convex: Arc<dyn ConvexLink>,
    /// The server proofs are held to and dialed.
    pub proof: ProofTarget,
    pub queue: Queue,
    /// Proofs started per client address.
    pub gate: ProofGate,
    pub proxy_hops: usize,
    pub timeouts: ProofTimeouts,
}

impl AppState {
    pub fn new(config: &Config, convex: Arc<dyn ConvexLink>) -> Self {
        Self {
            convex,
            proof: ProofTarget::vtop(),
            queue: Queue::new(config.max_proofs, config.max_queue, config.queue_wait),
            gate: ProofGate::default(),
            proxy_hops: config.proxy_hops,
            timeouts: ProofTimeouts::default(),
        }
    }
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/healthz", vmate_server::healthz("vtop-verifier"))
        .route(proof::PROOF_PUBLIC, get(proof::public))
        .with_state(state)
        .layer(middleware::from_fn(vmate_server::otel_middleware))
}

#[cfg(test)]
mod tests;
