//! A minimal path-parameter router.
//!
//! Routes are registered as a method plus a pattern such as
//! `"/api/v1/workspaces/:slug/projects/:project_id/states/"`. Segments
//! beginning with `:` capture a path parameter. Trailing slashes are ignored
//! during matching so both `/states` and `/states/` resolve identically.

use std::sync::Arc;

use crate::http::{Request, Response};
use crate::AppState;

/// A boxed request handler.
pub type Handler = Box<dyn Fn(&Request, &Arc<AppState>) -> Response + Send + Sync>;

enum Segment {
    Literal(String),
    Param(String),
}

struct Route {
    method: String,
    segments: Vec<Segment>,
    handler: Handler,
}

/// The route table.
pub struct Router {
    routes: Vec<Route>,
}

impl Default for Router {
    fn default() -> Self {
        Self::new()
    }
}

impl Router {
    pub fn new() -> Router {
        Router { routes: Vec::new() }
    }

    /// Register a handler for a method and path pattern.
    pub fn route<F>(&mut self, method: &str, pattern: &str, handler: F)
    where
        F: Fn(&Request, &Arc<AppState>) -> Response + Send + Sync + 'static,
    {
        let segments = split_segments(pattern)
            .into_iter()
            .map(|seg| {
                if let Some(name) = seg.strip_prefix(':') {
                    Segment::Param(name.to_string())
                } else {
                    Segment::Literal(seg.to_string())
                }
            })
            .collect();
        self.routes.push(Route {
            method: method.to_ascii_uppercase(),
            segments,
            handler: Box::new(handler),
        });
    }

    /// Match a request against the route table and invoke the handler.
    ///
    /// Returns a `404` when no path matches and a `405` when a path matches but
    /// the method does not — mirroring Plane's per-path allowed-method lists.
    pub fn dispatch(&self, mut req: Request, state: &Arc<AppState>) -> Response {
        let path_segments = split_segments(&req.path);
        let mut path_matched = false;

        for route in &self.routes {
            if let Some(params) = match_segments(&route.segments, &path_segments) {
                path_matched = true;
                if route.method == req.method.to_ascii_uppercase() {
                    req.params = params;
                    return (route.handler)(&req, state);
                }
            }
        }

        if path_matched {
            Response::error(405, "Method not allowed")
        } else {
            Response::error(404, "The requested resource does not exist.")
        }
    }
}

fn split_segments(path: &str) -> Vec<&str> {
    path.split('/').filter(|s| !s.is_empty()).collect()
}

fn match_segments(
    pattern: &[Segment],
    path: &[&str],
) -> Option<std::collections::HashMap<String, String>> {
    if pattern.len() != path.len() {
        return None;
    }
    let mut params = std::collections::HashMap::new();
    for (seg, value) in pattern.iter().zip(path.iter()) {
        match seg {
            Segment::Literal(lit) => {
                if lit != value {
                    return None;
                }
            }
            Segment::Param(name) => {
                params.insert(name.clone(), (*value).to_string());
            }
        }
    }
    Some(params)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn req(method: &str, path: &str) -> Request {
        Request {
            method: method.into(),
            path: path.into(),
            query: HashMap::new(),
            headers: HashMap::new(),
            body: Vec::new(),
            params: HashMap::new(),
        }
    }

    #[test]
    fn matches_path_params_and_ignores_trailing_slash() {
        let mut router = Router::new();
        router.route("GET", "/workspaces/:slug/projects/:id/", |r, _| {
            Response::json(
                200,
                &serde_json::json!({
                    "slug": r.param("slug").unwrap(),
                    "id": r.param("id").unwrap(),
                }),
            )
        });
        let state = AppState::seeded();
        let res = router.dispatch(req("GET", "/workspaces/acme/projects/42"), &state);
        assert_eq!(res.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&res.body).unwrap();
        assert_eq!(body["slug"], "acme");
        assert_eq!(body["id"], "42");
    }

    #[test]
    fn unknown_path_is_404_wrong_method_is_405() {
        let mut router = Router::new();
        router.route("GET", "/x/", |_, _| Response::new(200));
        let state = AppState::seeded();
        assert_eq!(router.dispatch(req("GET", "/nope"), &state).status, 404);
        assert_eq!(router.dispatch(req("POST", "/x"), &state).status, 405);
    }
}
