//! Project read endpoints, porting the read paths of `plane.api.views.project`.

use std::sync::Arc;

use crate::auth::authenticate;
use crate::http::{Request, Response};
use crate::pagination::{paginate, per_page_from, Cursor};
use crate::routes::resolve_project;
use crate::AppState;

/// `GET .../projects/` — paginated list of the workspace's projects the caller
/// is a member of.
pub fn list(req: &Request, state: &Arc<AppState>) -> Response {
    let user = match authenticate(req, state) {
        Ok(u) => u,
        Err(res) => return res,
    };
    let slug = req.param("slug").unwrap_or_default();

    let per_page = match per_page_from(req.query("per_page")) {
        Ok(n) => n,
        Err(msg) => return Response::json(400, &serde_json::json!({ "detail": msg })),
    };
    let default_cursor = format!("{}:0:0", per_page);
    let cursor = match Cursor::from_string(req.query("cursor").unwrap_or(&default_cursor)) {
        Ok(c) => c,
        Err(_) => {
            return Response::json(
                400,
                &serde_json::json!({ "detail": "Invalid cursor parameter." }),
            )
        }
    };

    let projects = state.store.list_projects(slug, &user.id);
    let page = paginate(&projects, per_page, cursor);
    Response::json(200, &page)
}

/// `GET .../projects/:project_id/` — retrieve a single project.
pub fn detail(req: &Request, state: &Arc<AppState>) -> Response {
    match resolve_project(req, state) {
        Ok((_user, project)) => Response::json(200, &project),
        Err(res) => res,
    }
}
