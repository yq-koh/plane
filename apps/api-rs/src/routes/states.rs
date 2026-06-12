//! State endpoints, porting `plane.api.views.state`.

use std::sync::Arc;

use serde_json::Value;

use crate::http::{Request, Response};
use crate::models::{is_valid_state_group, State};
use crate::pagination::{paginate, per_page_from, Cursor};
use crate::routes::{expand_param, fields_param, resolve_project};
use crate::store::{DeleteOutcome, MemoryStore, StateError, StatePatch};
use crate::AppState;

/// `GET .../states/` — paginated list of a project's states.
pub fn list(req: &Request, state: &Arc<AppState>) -> Response {
    let (_user, project) = match resolve_project(req, state) {
        Ok(v) => v,
        Err(res) => return res,
    };
    let slug = req.param("slug").unwrap_or_default();

    let per_page = match per_page_from(req.query("per_page")) {
        Ok(n) => n,
        Err(msg) => return detail_error(400, msg),
    };
    let default_cursor = format!("{}:0:0", per_page);
    let cursor = match Cursor::from_string(req.query("cursor").unwrap_or(&default_cursor)) {
        Ok(c) => c,
        Err(_) => return detail_error(400, "Invalid cursor parameter."),
    };

    let fields = fields_param(req);
    let expand = expand_param(req);

    let states = state.store.list_states(slug, &project.id);
    let serialized: Vec<Value> = states
        .iter()
        .map(|s| serialize_state(s, &fields, &expand, &state.store))
        .collect();

    let page = paginate(&serialized, per_page, cursor);
    Response::json(200, &page)
}

/// `POST .../states/` — create a state.
pub fn create(req: &Request, state: &Arc<AppState>) -> Response {
    let (user, project) = match resolve_project(req, state) {
        Ok(v) => v,
        Err(res) => return res,
    };

    let body = match req.json() {
        Some(v) => v,
        None => return detail_error(400, "Malformed request body."),
    };

    // Required fields.
    let name = match non_empty_str(&body, "name") {
        Some(s) => s,
        None => return field_error("name", "This field is required."),
    };
    let color = match non_empty_str(&body, "color") {
        Some(s) => s,
        None => return field_error("color", "This field is required."),
    };

    let group = body
        .get("group")
        .and_then(Value::as_str)
        .unwrap_or("backlog")
        .to_string();
    if group == "triage" {
        return non_field_error("Cannot create triage state");
    }
    if !is_valid_state_group(&group) {
        return field_error("group", &format!("\"{}\" is not a valid choice.", group));
    }

    let description = body
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let default = body
        .get("default")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let external_source = opt_str(&body, "external_source").flatten();
    let external_id = opt_str(&body, "external_id").flatten();

    match state.store.create_state(
        &project.workspace,
        &project.id,
        &user.id,
        &name,
        &color,
        &description,
        &group,
        default,
        external_source,
        external_id,
    ) {
        Ok(created) => Response::json(200, &created),
        Err(StateError::Conflict(message, id)) => {
            Response::json(409, &serde_json::json!({ "error": message, "id": id }))
        }
    }
}

/// `GET .../states/:state_id/` — retrieve a single state.
pub fn detail(req: &Request, state: &Arc<AppState>) -> Response {
    let (_user, project) = match resolve_project(req, state) {
        Ok(v) => v,
        Err(res) => return res,
    };
    let slug = req.param("slug").unwrap_or_default();
    let state_id = req.param("state_id").unwrap_or_default();

    match state.store.get_state(slug, &project.id, state_id) {
        Some(s) => {
            let fields = fields_param(req);
            let expand = expand_param(req);
            Response::json(200, &serialize_state(&s, &fields, &expand, &state.store))
        }
        None => Response::error(404, "The requested resource does not exist."),
    }
}

/// `PATCH .../states/:state_id/` — partial update.
pub fn update(req: &Request, state: &Arc<AppState>) -> Response {
    let (user, project) = match resolve_project(req, state) {
        Ok(v) => v,
        Err(res) => return res,
    };
    let slug = req.param("slug").unwrap_or_default();
    let state_id = req.param("state_id").unwrap_or_default();

    // Django fetches the target first; a miss is a 404.
    if state.store.get_state(slug, &project.id, state_id).is_none() {
        return Response::error(404, "The requested resource does not exist.");
    }

    let body = match req.json() {
        Some(v) => v,
        None => return detail_error(400, "Malformed request body."),
    };

    if let Some(group) = body.get("group").and_then(Value::as_str) {
        if group == "triage" {
            return non_field_error("Cannot create triage state");
        }
        if !is_valid_state_group(group) {
            return field_error("group", &format!("\"{}\" is not a valid choice.", group));
        }
    }

    let patch = StatePatch {
        name: present_non_empty(&body, "name"),
        description: body
            .get("description")
            .and_then(Value::as_str)
            .map(|s| s.to_string()),
        color: present_non_empty(&body, "color"),
        group: body
            .get("group")
            .and_then(Value::as_str)
            .map(|s| s.to_string()),
        default: body.get("default").and_then(Value::as_bool),
        external_source: opt_str(&body, "external_source"),
        external_id: opt_str(&body, "external_id"),
    };

    match state
        .store
        .update_state(slug, &project.id, state_id, &user.id, patch)
    {
        Ok(Some(updated)) => Response::json(200, &updated),
        Ok(None) => Response::error(404, "The requested resource does not exist."),
        Err(StateError::Conflict(message, id)) => {
            Response::json(409, &serde_json::json!({ "error": message, "id": id }))
        }
    }
}

/// `DELETE .../states/:state_id/` — remove a state.
pub fn delete(req: &Request, state: &Arc<AppState>) -> Response {
    let (_user, project) = match resolve_project(req, state) {
        Ok(v) => v,
        Err(res) => return res,
    };
    let slug = req.param("slug").unwrap_or_default();
    let state_id = req.param("state_id").unwrap_or_default();

    match state.store.delete_state(slug, &project.id, state_id) {
        DeleteOutcome::Deleted => Response::no_content(),
        DeleteOutcome::DefaultState => Response::error(400, "Default state cannot be deleted"),
        DeleteOutcome::NotFound => Response::error(404, "The requested resource does not exist."),
    }
}

// --- serialization helpers ------------------------------------------------

/// Serialize a state to JSON, applying `expand` (relation inlining) and then
/// `fields` (field selection), matching `BaseSerializer`.
fn serialize_state(
    s: &State,
    fields: &Option<Vec<String>>,
    expand: &[String],
    store: &MemoryStore,
) -> Value {
    let mut value = serde_json::to_value(s).unwrap_or(Value::Null);

    for relation in expand {
        match relation.as_str() {
            "workspace" => {
                if let Some(ws) = store.workspace_by_id(&s.workspace) {
                    value["workspace"] = serde_json::json!({
                        "id": ws.id, "name": ws.name, "slug": ws.slug,
                    });
                }
            }
            "project" => {
                if let Some(p) = store.project_by_id(&s.project) {
                    value["project"] = serde_json::json!({
                        "id": p.id, "name": p.name, "identifier": p.identifier,
                    });
                }
            }
            _ => {}
        }
    }

    if let Some(fields) = fields {
        if let Value::Object(map) = &value {
            let mut filtered = serde_json::Map::new();
            for f in fields {
                if let Some(v) = map.get(f) {
                    filtered.insert(f.clone(), v.clone());
                }
            }
            return Value::Object(filtered);
        }
    }
    value
}

// --- request/field helpers ------------------------------------------------

fn non_empty_str(body: &Value, key: &str) -> Option<String> {
    body.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

/// Present-and-non-empty string for a partial update; absent or empty -> `None`.
fn present_non_empty(body: &Value, key: &str) -> Option<String> {
    body.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

/// Tri-state read of a nullable string field:
/// absent -> `None`, `null` -> `Some(None)`, string -> `Some(Some(s))`.
fn opt_str(body: &Value, key: &str) -> Option<Option<String>> {
    match body.get(key) {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(s)) => Some(Some(s.clone())),
        Some(_) => None,
    }
}

fn detail_error(status: u16, message: &str) -> Response {
    Response::json(status, &serde_json::json!({ "detail": message }))
}

fn field_error(field: &str, message: &str) -> Response {
    Response::json(400, &serde_json::json!({ field: [message] }))
}

fn non_field_error(message: &str) -> Response {
    Response::json(400, &serde_json::json!({ "non_field_errors": [message] }))
}
