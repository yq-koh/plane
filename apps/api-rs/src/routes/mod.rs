//! Route registration and shared request helpers.

pub mod meta;
pub mod projects;
pub mod states;

use std::sync::Arc;

use crate::auth::authenticate;
use crate::http::router::Router;
use crate::http::{Request, Response};
use crate::models::{Project, User};
use crate::AppState;

/// Build the full router for the `/api/v1` surface plus a root meta endpoint.
pub fn build_router() -> Router {
    let mut router = Router::new();

    // Service metadata (no auth).
    router.route("GET", "/", meta::index);

    // Projects (read).
    router.route("GET", "/api/v1/workspaces/:slug/projects/", projects::list);
    router.route(
        "GET",
        "/api/v1/workspaces/:slug/projects/:project_id/",
        projects::detail,
    );

    // States (full CRUD), nested under a project.
    router.route(
        "GET",
        "/api/v1/workspaces/:slug/projects/:project_id/states/",
        states::list,
    );
    router.route(
        "POST",
        "/api/v1/workspaces/:slug/projects/:project_id/states/",
        states::create,
    );
    router.route(
        "GET",
        "/api/v1/workspaces/:slug/projects/:project_id/states/:state_id/",
        states::detail,
    );
    router.route(
        "PATCH",
        "/api/v1/workspaces/:slug/projects/:project_id/states/:state_id/",
        states::update,
    );
    router.route(
        "DELETE",
        "/api/v1/workspaces/:slug/projects/:project_id/states/:state_id/",
        states::delete,
    );

    router
}

/// Authenticate the request and resolve the project named in the path,
/// enforcing active membership. On failure, returns the response to send.
pub(crate) fn resolve_project(
    req: &Request,
    state: &Arc<AppState>,
) -> Result<(User, Project), Response> {
    let user = authenticate(req, state)?;
    let slug = req.param("slug").unwrap_or_default();
    let project_id = req.param("project_id").unwrap_or_default();
    match state.store.project_for_member(slug, project_id, &user.id) {
        Some(project) => Ok((user, project)),
        None => Err(Response::error(
            404,
            "The requested resource does not exist.",
        )),
    }
}

/// Parse the `fields` query parameter into a list of field names.
pub(crate) fn fields_param(req: &Request) -> Option<Vec<String>> {
    let raw = req.query("fields")?;
    let list: Vec<String> = raw
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();
    if list.is_empty() {
        None
    } else {
        Some(list)
    }
}

/// Parse the `expand` query parameter into a list of relation names.
pub(crate) fn expand_param(req: &Request) -> Vec<String> {
    req.query("expand")
        .map(|raw| {
            raw.split(',')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default()
}
