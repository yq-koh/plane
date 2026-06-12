//! Binary entry point: bind the server and serve forever.

use std::env;

use plane_api_rs::http::server::Server;
use plane_api_rs::store::{SEED_API_TOKEN, SEED_WORKSPACE_SLUG};
use plane_api_rs::{build_router, AppState};

fn main() -> std::io::Result<()> {
    let host = env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port = env::var("PORT").unwrap_or_else(|_| "8080".to_string());
    let addr = format!("{host}:{port}");

    let workers = env::var("WORKERS")
        .ok()
        .and_then(|w| w.parse::<usize>().ok())
        .unwrap_or(8);

    let state = AppState::seeded();
    let router = build_router();
    let server = Server::bind(&addr, router, state)?.workers(workers);
    let bound = server.local_addr()?;

    println!("plane-api-rs listening on http://{bound}");
    println!("  auth header : X-Api-Key: {SEED_API_TOKEN}");
    println!("  try         : curl -s http://{bound}/ | (json)");
    println!(
        "  states      : curl -s -H 'X-Api-Key: {SEED_API_TOKEN}' \\\n                http://{bound}/api/v1/workspaces/{SEED_WORKSPACE_SLUG}/projects/<project_id>/states/"
    );

    server.run()
}
