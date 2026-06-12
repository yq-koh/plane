//! Domain models mirroring the field shapes emitted by Plane's serializers.

use serde::{Deserialize, Serialize};

/// Audit fields shared by every Plane model (`BaseModel` + audit mixins).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Audit {
    pub id: String,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
    pub updated_by: Option<String>,
    pub deleted_at: Option<String>,
}

/// Workflow state groups (`plane.db.models.state.StateGroup`).
pub const STATE_GROUPS: [&str; 6] = [
    "backlog",
    "unstarted",
    "started",
    "completed",
    "cancelled",
    "triage",
];

pub fn is_valid_state_group(group: &str) -> bool {
    STATE_GROUPS.contains(&group)
}

/// A workflow state. Field order and naming follow `StateSerializer`
/// (`fields = "__all__"`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State {
    pub id: String,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
    pub updated_by: Option<String>,
    pub deleted_at: Option<String>,
    pub name: String,
    pub description: String,
    pub color: String,
    pub slug: String,
    pub sequence: f64,
    pub group: String,
    pub is_triage: bool,
    pub default: bool,
    pub external_source: Option<String>,
    pub external_id: Option<String>,
    pub workspace: String,
    pub project: String,
}

/// A project. A pragmatic subset of `Project`'s fields, covering everything the
/// read endpoints expose.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub created_at: String,
    pub updated_at: String,
    pub created_by: Option<String>,
    pub updated_by: Option<String>,
    pub deleted_at: Option<String>,
    pub name: String,
    pub description: String,
    pub identifier: String,
    pub network: u8,
    pub emoji: Option<String>,
    pub archived_at: Option<String>,
    pub workspace: String,
}

/// A workspace (slug is the externally referenced key).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub slug: String,
}

/// A user account.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct User {
    pub id: String,
    pub email: String,
    pub display_name: String,
    pub is_active: bool,
}

/// An API token used for `X-Api-Key` authentication (`plane.db.models.APIToken`).
#[derive(Debug, Clone)]
pub struct ApiToken {
    pub token: String,
    pub user_id: String,
    pub is_active: bool,
}

/// Project membership, gating access to a project's resources.
#[derive(Debug, Clone)]
pub struct ProjectMember {
    pub project_id: String,
    pub user_id: String,
    pub is_active: bool,
}
