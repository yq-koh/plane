//! Service metadata endpoint (unauthenticated).

use std::sync::Arc;

use crate::http::{Request, Response};
use crate::store::{SEED_API_TOKEN, SEED_WORKSPACE_SLUG};
use crate::AppState;

/// `GET /` — a small descriptor of the service and how to call it.
pub fn index(_req: &Request, _state: &Arc<AppState>) -> Response {
    Response::json(
        200,
        &serde_json::json!({
            "service": "plane-api-rs",
            "description": "Minimal-dependency Rust implementation of a slice of Plane's /api/v1 surface",
            "version": env!("CARGO_PKG_VERSION"),
            "auth": { "header": "X-Api-Key", "seed_token": SEED_API_TOKEN },
            "seed": { "workspace_slug": SEED_WORKSPACE_SLUG },
            "endpoints": [
                "GET    /api/v1/workspaces/:slug/projects/",
                "GET    /api/v1/workspaces/:slug/projects/:project_id/",
                "GET    /api/v1/workspaces/:slug/projects/:project_id/states/",
                "POST   /api/v1/workspaces/:slug/projects/:project_id/states/",
                "GET    /api/v1/workspaces/:slug/projects/:project_id/states/:state_id/",
                "PATCH  /api/v1/workspaces/:slug/projects/:project_id/states/:state_id/",
                "DELETE /api/v1/workspaces/:slug/projects/:project_id/states/:state_id/"
            ]
        }),
    )
}
