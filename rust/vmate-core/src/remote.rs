//! What reaches our servers: the server's URL and its one Convex client, the session cookies
//! sent to it, the routes to VTOP (Direct, Proxy), cookie consent, the account proof, Connected
//! apps and their session requests, mail forwarding, feedback and the Server page. Also VITian-AP,
//! the college app's server, as a backup for VTOP ([`vitian`]).

pub(crate) mod access;
pub(crate) mod account_proof;
pub(crate) mod backend;
pub(crate) mod config;
pub(crate) mod consent;
pub(crate) mod edge;
pub(crate) mod feedback;
pub(crate) mod forwarding;
pub(crate) mod handover;
pub(crate) mod keys;
pub(crate) mod plugins;
pub(crate) mod regno;
pub(crate) mod route;
pub(crate) mod server;
pub(crate) mod vitian;
