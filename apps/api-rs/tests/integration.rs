//! End-to-end tests: boot the real server on an ephemeral port and drive it
//! over TCP with a tiny hand-written HTTP client.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::thread;
use std::time::Duration;

use plane_api_rs::http::server::Server;
use plane_api_rs::store::{SEED_API_TOKEN, SEED_WORKSPACE_SLUG};
use plane_api_rs::{build_router, AppState};

const API_KEY: &str = SEED_API_TOKEN;

struct Resp {
    status: u16,
    body: String,
}

fn boot() -> SocketAddr {
    let state = AppState::seeded();
    let router = build_router();
    let server = Server::bind("127.0.0.1:0", router, state)
        .expect("bind")
        .workers(2);
    let addr = server.local_addr().expect("addr");
    thread::spawn(move || {
        let _ = server.run();
    });
    // Give the accept loop a moment to start.
    thread::sleep(Duration::from_millis(50));
    addr
}

fn request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    key: Option<&str>,
    body: Option<&str>,
) -> Resp {
    let mut stream = TcpStream::connect(addr).expect("connect");
    let body = body.unwrap_or("");
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: localhost\r\n");
    if let Some(k) = key {
        req.push_str(&format!("X-Api-Key: {k}\r\n"));
    }
    if method == "POST" || method == "PATCH" {
        req.push_str("Content-Type: application/json\r\n");
    }
    req.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ));
    req.push_str(body);
    stream.write_all(req.as_bytes()).expect("write");
    stream.flush().ok();

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read");
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Resp {
        status,
        body: body.to_string(),
    }
}

fn json(resp: &Resp) -> serde_json::Value {
    serde_json::from_str(&resp.body).unwrap_or(serde_json::Value::Null)
}

/// Discover the seeded project's id via the projects list endpoint.
fn seed_project_id(addr: SocketAddr) -> String {
    let path = format!("/api/v1/workspaces/{SEED_WORKSPACE_SLUG}/projects/");
    let resp = request(addr, "GET", &path, Some(API_KEY), None);
    assert_eq!(resp.status, 200, "projects list: {}", resp.body);
    let v = json(&resp);
    v["results"][0]["id"].as_str().unwrap().to_string()
}

#[test]
fn meta_endpoint_is_public() {
    let addr = boot();
    let resp = request(addr, "GET", "/", None, None);
    assert_eq!(resp.status, 200);
    assert_eq!(json(&resp)["service"], "plane-api-rs");
}

#[test]
fn auth_is_enforced() {
    let addr = boot();
    let path = format!("/api/v1/workspaces/{SEED_WORKSPACE_SLUG}/projects/");
    // Missing key.
    assert_eq!(request(addr, "GET", &path, None, None).status, 401);
    // Bad key.
    assert_eq!(request(addr, "GET", &path, Some("bogus"), None).status, 401);
    // Good key.
    assert_eq!(request(addr, "GET", &path, Some(API_KEY), None).status, 200);
}

#[test]
fn lists_seeded_states_excluding_triage() {
    let addr = boot();
    let project_id = seed_project_id(addr);
    let path = format!("/api/v1/workspaces/{SEED_WORKSPACE_SLUG}/projects/{project_id}/states/");
    let resp = request(addr, "GET", &path, Some(API_KEY), None);
    assert_eq!(resp.status, 200, "{}", resp.body);
    let v = json(&resp);

    // Envelope shape mirrors Plane's paginator.
    assert!(v.get("total_count").is_some());
    assert!(v.get("next_cursor").is_some());
    assert!(v.get("results").is_some());

    // Five non-triage states are seeded; triage is filtered out.
    assert_eq!(v["count"], 5);
    assert_eq!(v["total_count"], 5);
    let names: Vec<&str> = v["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"Backlog"));
    assert!(!names.contains(&"Triage"));
    // Ordered by sequence.
    assert_eq!(names.first(), Some(&"Backlog"));
}

#[test]
fn fields_param_filters_output() {
    let addr = boot();
    let project_id = seed_project_id(addr);
    let path = format!(
        "/api/v1/workspaces/{SEED_WORKSPACE_SLUG}/projects/{project_id}/states/?fields=id,name"
    );
    let resp = request(addr, "GET", &path, Some(API_KEY), None);
    assert_eq!(resp.status, 200);
    let first = &json(&resp)["results"][0];
    assert!(first.get("id").is_some());
    assert!(first.get("name").is_some());
    assert!(first.get("color").is_none());
}

#[test]
fn full_state_crud_lifecycle() {
    let addr = boot();
    let project_id = seed_project_id(addr);
    let base = format!("/api/v1/workspaces/{SEED_WORKSPACE_SLUG}/projects/{project_id}/states/");

    // Create.
    let body = r##"{"name":"Review","color":"#abcabc","group":"started"}"##;
    let created = request(addr, "POST", &base, Some(API_KEY), Some(body));
    assert_eq!(created.status, 200, "{}", created.body);
    let state = json(&created);
    let id = state["id"].as_str().unwrap().to_string();
    assert_eq!(state["name"], "Review");
    assert_eq!(state["slug"], "review");
    assert_eq!(state["is_triage"], false);

    // Duplicate name -> 409.
    let dup = request(addr, "POST", &base, Some(API_KEY), Some(body));
    assert_eq!(dup.status, 409);
    assert!(json(&dup)["error"]
        .as_str()
        .unwrap()
        .contains("already exists"));

    // Triage rejected -> 400.
    let triage = request(
        addr,
        "POST",
        &base,
        Some(API_KEY),
        Some(r##"{"name":"T","color":"#000","group":"triage"}"##),
    );
    assert_eq!(triage.status, 400);

    // Missing required field -> 400.
    let missing = request(
        addr,
        "POST",
        &base,
        Some(API_KEY),
        Some(r##"{"color":"#000"}"##),
    );
    assert_eq!(missing.status, 400);

    let detail_path = format!("{base}{id}/");

    // Retrieve.
    let got = request(addr, "GET", &detail_path, Some(API_KEY), None);
    assert_eq!(got.status, 200);
    assert_eq!(json(&got)["color"], "#abcabc");

    // Update.
    let patched = request(
        addr,
        "PATCH",
        &detail_path,
        Some(API_KEY),
        Some(r##"{"name":"Reviewing","color":"#123123"}"##),
    );
    assert_eq!(patched.status, 200, "{}", patched.body);
    assert_eq!(json(&patched)["name"], "Reviewing");
    assert_eq!(json(&patched)["slug"], "reviewing");

    // Delete.
    let deleted = request(addr, "DELETE", &detail_path, Some(API_KEY), None);
    assert_eq!(deleted.status, 204);

    // Gone.
    let gone = request(addr, "GET", &detail_path, Some(API_KEY), None);
    assert_eq!(gone.status, 404);
}

#[test]
fn default_state_cannot_be_deleted() {
    let addr = boot();
    let project_id = seed_project_id(addr);
    let list_path =
        format!("/api/v1/workspaces/{SEED_WORKSPACE_SLUG}/projects/{project_id}/states/");
    let states = json(&request(addr, "GET", &list_path, Some(API_KEY), None));
    let default_id = states["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["default"] == true)
        .and_then(|s| s["id"].as_str())
        .expect("a default state is seeded")
        .to_string();

    let del_path = format!("{list_path}{default_id}/");
    let resp = request(addr, "DELETE", &del_path, Some(API_KEY), None);
    assert_eq!(resp.status, 400);
    assert_eq!(json(&resp)["error"], "Default state cannot be deleted");
}

#[test]
fn unknown_route_is_404() {
    let addr = boot();
    let resp = request(addr, "GET", "/api/v1/nope/", Some(API_KEY), None);
    assert_eq!(resp.status, 404);
}
