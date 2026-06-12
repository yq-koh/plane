# plane-api-rs

A minimal-dependency **Rust** implementation of a slice of Plane's public REST
API (the `/api/v1` surface served by the Django app in
[`apps/api/plane/api`](../api/plane/api)).

This is a focused, faithful port of the externally observable behaviour of the
Python endpoints — `X-Api-Key` authentication, the cursor-pagination envelope,
error bodies, field shapes, and status codes — built almost entirely on the
Rust standard library.

## Why "minimum external dependencies"?

The only external crates are [`serde`](https://crates.io/crates/serde) and
[`serde_json`](https://crates.io/crates/serde_json) for JSON
(de)serialization. Everything else is hand-rolled on `std`:

| Concern            | Implementation                                   |
| ------------------ | ------------------------------------------------ |
| HTTP/1.1 server    | `std::net::TcpListener` + a `std::thread` pool   |
| Request parsing    | `src/http/request.rs`                            |
| Response writing   | `src/http/response.rs`                           |
| Routing + params   | `src/http/router.rs`                             |
| Authentication     | `src/auth.rs` (`X-Api-Key`)                       |
| Cursor pagination  | `src/pagination.rs` (mirrors `OffsetPaginator`)  |
| UUIDv4 / timestamps / slugify / percent-decode | `src/util.rs`        |
| Data layer         | `src/store.rs` (in-memory, behind a `Store` API) |

There is **no** async runtime, web framework, ORM, or database driver. The data
layer is an in-memory store hidden behind a small set of methods, so a
database-backed implementation can be substituted later without touching the
HTTP handlers.

## What's implemented

The `states` resource is ported in full (it was the reference endpoint), plus
read endpoints for `projects`:

```
GET    /                                                        # service metadata (no auth)
GET    /api/v1/workspaces/:slug/projects/                       # list projects
GET    /api/v1/workspaces/:slug/projects/:project_id/           # retrieve project
GET    /api/v1/workspaces/:slug/projects/:project_id/states/    # list states (paginated)
POST   /api/v1/workspaces/:slug/projects/:project_id/states/    # create state
GET    /api/v1/workspaces/:slug/projects/:project_id/states/:state_id/   # retrieve
PATCH  /api/v1/workspaces/:slug/projects/:project_id/states/:state_id/   # update
DELETE /api/v1/workspaces/:slug/projects/:project_id/states/:state_id/   # delete
```

Behaviour mirrored from the Django views:

- **Auth:** every `/api/v1` route requires `X-Api-Key`; missing/invalid → `401`.
- **Pagination:** `per_page` (default/max 1000) and `cursor` (`value:offset:is_prev`),
  with the exact `{ total_count, next_cursor, prev_cursor, next_page_results,
  prev_page_results, count, total_pages, total_results, results, ... }` envelope.
- **`fields` / `expand`** query params (field selection and `workspace` / `project`
  relation inlining).
- **States:** triage states are excluded from list/detail; creating a `triage`
  group is rejected; duplicate name or external id/source returns `409`; the
  default state cannot be deleted; `sequence` advances by `15000`.

## Running

```bash
cd apps/api-rs
cargo run                       # listens on 127.0.0.1:8080 (override with HOST/PORT/WORKERS)
```

On startup it prints the seeded API token and a sample `curl`. The store is
seeded with one workspace (`my-workspace`), one project, a member, the six
default states, and an API token.

```bash
KEY=plane_api_seed_token_0123456789abcdef
BASE=http://127.0.0.1:8080

curl -s $BASE/                                                   # metadata
PID=$(curl -s -H "X-Api-Key: $KEY" \
  $BASE/api/v1/workspaces/my-workspace/projects/ | jq -r .results[0].id)

curl -s -H "X-Api-Key: $KEY" \
  $BASE/api/v1/workspaces/my-workspace/projects/$PID/states/

curl -s -X POST -H "X-Api-Key: $KEY" -H 'Content-Type: application/json' \
  -d '{"name":"QA","color":"#112233","group":"started"}' \
  $BASE/api/v1/workspaces/my-workspace/projects/$PID/states/
```

## Tests

```bash
cargo test     # unit tests across modules + end-to-end TCP integration tests
```

The integration suite (`tests/integration.rs`) boots the real server on an
ephemeral port and drives it over raw TCP, covering auth, pagination, `fields`
selection, the full state CRUD lifecycle, and the default-state delete guard.

## Layout

```
src/
  main.rs            # binary entry point
  lib.rs             # AppState + router assembly
  http/              # request, response, router, server (std only)
  routes/            # meta, projects, states handlers
  auth.rs            # X-Api-Key authentication
  pagination.rs      # cursor + paginated envelope
  models.rs          # State, Project, Workspace, User, ApiToken, ...
  store.rs           # in-memory data store
  util.rs            # uuid / time / slugify / percent-decode
tests/
  integration.rs     # end-to-end HTTP tests
```

## Scope & next steps

This is a vertical slice, not the whole API. Natural follow-ons, each reusing
the same building blocks:

- Port the remaining `/api/v1` resources (cycles, modules, work items, labels,
  members, etc.).
- Swap the in-memory `MemoryStore` for a PostgreSQL-backed store behind the same
  method surface (the only place that would need a new dependency).
- Add the rate-limit headers (`X-RateLimit-*`) emitted by `ApiKeyRateThrottle`.
