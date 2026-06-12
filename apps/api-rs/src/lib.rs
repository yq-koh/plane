//! A minimal-dependency Rust implementation of a slice of Plane's public REST
//! API (the `/api/v1` surface served by `apps/api/plane/api`).
//!
//! Design goals:
//! - Mirror the externally observable behaviour of the Django endpoints:
//!   `X-Api-Key` authentication, the cursor pagination envelope, error bodies,
//!   and resource field shapes.
//! - Keep external dependencies to a minimum. The HTTP/1.1 server, router,
//!   authentication, and pagination are built on `std` only; the sole external
//!   crates are `serde`/`serde_json` for JSON.
//!
//! The data layer is an in-memory store behind a `Store` abstraction so a real
//! database backend can be substituted later without touching the handlers.

pub mod auth;
pub mod http;
pub mod models;
pub mod pagination;
pub mod routes;
pub mod store;
pub mod util;

use std::sync::Arc;

use http::router::Router;
use store::MemoryStore;

/// Shared application state handed to every request handler.
pub struct AppState {
    pub store: MemoryStore,
}

impl AppState {
    /// Build application state pre-seeded with a workspace, project, member,
    /// default states, and an API token, mirroring a freshly bootstrapped
    /// Plane instance closely enough to exercise every endpoint.
    pub fn seeded() -> Arc<AppState> {
        Arc::new(AppState {
            store: MemoryStore::seeded(),
        })
    }
}

/// Construct the application router with every registered route.
pub fn build_router() -> Router {
    routes::build_router()
}
