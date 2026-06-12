//! In-memory data store behind a single lock.
//!
//! The handlers depend only on the methods exposed here, so a database-backed
//! implementation can be substituted without changing route code.

use std::sync::Mutex;

use crate::models::{ApiToken, Project, ProjectMember, State, User, Workspace};
use crate::util::{now_iso8601, slugify, uuid_v4};

#[derive(Default)]
struct Data {
    users: Vec<User>,
    tokens: Vec<ApiToken>,
    workspaces: Vec<Workspace>,
    projects: Vec<Project>,
    members: Vec<ProjectMember>,
    states: Vec<State>,
}

pub struct MemoryStore {
    data: Mutex<Data>,
}

/// Reasons a state cannot be created/updated, surfaced to handlers so they can
/// emit Plane's exact error bodies and status codes.
pub enum StateError {
    /// `(message, existing_id)` — a 409 conflict (duplicate external id or name).
    Conflict(String, String),
}

impl MemoryStore {
    /// A store seeded to resemble a freshly bootstrapped Plane instance.
    pub fn seeded() -> MemoryStore {
        let store = MemoryStore {
            data: Mutex::new(Data::default()),
        };
        store.seed();
        store
    }

    fn seed(&self) {
        let mut data = self.data.lock().unwrap();
        let now = now_iso8601();

        let user = User {
            id: uuid_v4(),
            email: "owner@example.com".into(),
            display_name: "owner".into(),
            is_active: true,
        };
        data.tokens.push(ApiToken {
            token: SEED_API_TOKEN.into(),
            user_id: user.id.clone(),
            is_active: true,
        });

        let workspace = Workspace {
            id: uuid_v4(),
            name: "My Workspace".into(),
            slug: SEED_WORKSPACE_SLUG.into(),
        };

        let project = Project {
            id: uuid_v4(),
            created_at: now.clone(),
            updated_at: now.clone(),
            created_by: Some(user.id.clone()),
            updated_by: None,
            deleted_at: None,
            name: "Demo Project".into(),
            description: String::new(),
            identifier: "DEMO".into(),
            network: 2,
            emoji: None,
            archived_at: None,
            workspace: workspace.id.clone(),
        };

        data.members.push(ProjectMember {
            project_id: project.id.clone(),
            user_id: user.id.clone(),
            is_active: true,
        });

        // Default states, mirroring DEFAULT_STATES in the Django models.
        let defaults = [
            ("Backlog", "#60646C", 15000.0, "backlog", true, false),
            ("Todo", "#60646C", 25000.0, "unstarted", false, false),
            ("In Progress", "#F59E0B", 35000.0, "started", false, false),
            ("Done", "#46A758", 45000.0, "completed", false, false),
            ("Cancelled", "#9AA4BC", 55000.0, "cancelled", false, false),
            ("Triage", "#4E5355", 65000.0, "triage", false, true),
        ];
        for (name, color, seq, group, default, is_triage) in defaults {
            data.states.push(State {
                id: uuid_v4(),
                created_at: now.clone(),
                updated_at: now.clone(),
                created_by: Some(user.id.clone()),
                updated_by: None,
                deleted_at: None,
                name: name.into(),
                description: String::new(),
                color: color.into(),
                slug: slugify(name),
                sequence: seq,
                group: group.into(),
                is_triage,
                default,
                external_source: None,
                external_id: None,
                workspace: workspace.id.clone(),
                project: project.id.clone(),
            });
        }

        data.workspaces.push(workspace);
        data.projects.push(project);
        data.users.push(user);
    }

    // --- Authentication ---------------------------------------------------

    /// Resolve an active API token to its (active) user.
    pub fn user_for_token(&self, token: &str) -> Option<User> {
        let data = self.data.lock().unwrap();
        let api = data
            .tokens
            .iter()
            .find(|t| t.token == token && t.is_active)?;
        data.users
            .iter()
            .find(|u| u.id == api.user_id && u.is_active)
            .cloned()
    }

    // --- Lookups ----------------------------------------------------------

    fn workspace_id_for_slug(data: &Data, slug: &str) -> Option<String> {
        data.workspaces
            .iter()
            .find(|w| w.slug == slug)
            .map(|w| w.id.clone())
    }

    /// Look up a project by workspace slug and id, ensuring the requesting user
    /// is an active member and the project is not archived.
    pub fn project_for_member(
        &self,
        slug: &str,
        project_id: &str,
        user_id: &str,
    ) -> Option<Project> {
        let data = self.data.lock().unwrap();
        let ws_id = Self::workspace_id_for_slug(&data, slug)?;
        let project = data
            .projects
            .iter()
            .find(|p| p.id == project_id && p.workspace == ws_id && p.archived_at.is_none())?;
        let is_member = data
            .members
            .iter()
            .any(|m| m.project_id == project_id && m.user_id == user_id && m.is_active);
        if is_member {
            Some(project.clone())
        } else {
            None
        }
    }

    /// A workspace by id, for relation expansion.
    pub fn workspace_by_id(&self, id: &str) -> Option<Workspace> {
        let data = self.data.lock().unwrap();
        data.workspaces.iter().find(|w| w.id == id).cloned()
    }

    /// A project by id, for relation expansion.
    pub fn project_by_id(&self, id: &str) -> Option<Project> {
        let data = self.data.lock().unwrap();
        data.projects.iter().find(|p| p.id == id).cloned()
    }

    /// List the workspace's non-archived projects the user actively belongs to,
    /// ordered by creation time.
    pub fn list_projects(&self, slug: &str, user_id: &str) -> Vec<Project> {
        let data = self.data.lock().unwrap();
        let ws_id = match Self::workspace_id_for_slug(&data, slug) {
            Some(id) => id,
            None => return Vec::new(),
        };
        let mut projects: Vec<Project> = data
            .projects
            .iter()
            .filter(|p| {
                p.workspace == ws_id
                    && p.archived_at.is_none()
                    && data
                        .members
                        .iter()
                        .any(|m| m.project_id == p.id && m.user_id == user_id && m.is_active)
            })
            .cloned()
            .collect();
        projects.sort_by(|a, b| a.created_at.cmp(&b.created_at));
        projects
    }

    // --- States -----------------------------------------------------------

    /// List a project's non-triage states ordered by sequence.
    pub fn list_states(&self, slug: &str, project_id: &str) -> Vec<State> {
        let data = self.data.lock().unwrap();
        let ws_id = match Self::workspace_id_for_slug(&data, slug) {
            Some(id) => id,
            None => return Vec::new(),
        };
        let mut states: Vec<State> = data
            .states
            .iter()
            .filter(|s| {
                s.workspace == ws_id
                    && s.project == project_id
                    && !s.is_triage
                    && s.deleted_at.is_none()
            })
            .cloned()
            .collect();
        states.sort_by(|a, b| {
            a.sequence
                .partial_cmp(&b.sequence)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        states
    }

    /// Fetch a single non-triage state by id within a project.
    pub fn get_state(&self, slug: &str, project_id: &str, state_id: &str) -> Option<State> {
        let data = self.data.lock().unwrap();
        let ws_id = Self::workspace_id_for_slug(&data, slug)?;
        data.states
            .iter()
            .find(|s| {
                s.id == state_id
                    && s.workspace == ws_id
                    && s.project == project_id
                    && !s.is_triage
                    && s.deleted_at.is_none()
            })
            .cloned()
    }

    fn find_state_by_external(
        data: &Data,
        project_id: &str,
        source: &str,
        external_id: &str,
    ) -> Option<State> {
        data.states
            .iter()
            .find(|s| {
                s.project == project_id
                    && s.external_source.as_deref() == Some(source)
                    && s.external_id.as_deref() == Some(external_id)
            })
            .cloned()
    }

    fn find_state_by_name(data: &Data, project_id: &str, name: &str) -> Option<State> {
        data.states
            .iter()
            .find(|s| s.project == project_id && s.name == name && s.deleted_at.is_none())
            .cloned()
    }

    /// Create a state, replicating the create-time conflict checks in
    /// `StateListCreateAPIEndpoint.post`.
    #[allow(clippy::too_many_arguments)]
    pub fn create_state(
        &self,
        workspace_id: &str,
        project_id: &str,
        user_id: &str,
        name: &str,
        color: &str,
        description: &str,
        group: &str,
        default: bool,
        external_source: Option<String>,
        external_id: Option<String>,
    ) -> Result<State, StateError> {
        let mut data = self.data.lock().unwrap();

        // External id/source uniqueness within the project (409).
        if let (Some(src), Some(ext)) = (external_source.as_deref(), external_id.as_deref()) {
            if let Some(existing) = Self::find_state_by_external(&data, project_id, src, ext) {
                return Err(StateError::Conflict(
                    "State with the same external id and external source already exists".into(),
                    existing.id,
                ));
            }
        }

        // Name uniqueness within the project (IntegrityError -> 409).
        if let Some(existing) = Self::find_state_by_name(&data, project_id, name) {
            return Err(StateError::Conflict(
                "State with the same name already exists in the project".into(),
                existing.id,
            ));
        }

        // Setting a new default clears the default flag on the project's states.
        if default {
            for s in data.states.iter_mut().filter(|s| s.project == project_id) {
                s.default = false;
            }
        }

        // Sequence = current max for the project + 15000 (see State.save).
        let next_sequence = data
            .states
            .iter()
            .filter(|s| s.project == project_id)
            .map(|s| s.sequence)
            .fold(None, |acc: Option<f64>, v| {
                Some(acc.map_or(v, |m| m.max(v)))
            })
            .map(|max| max + 15000.0)
            .unwrap_or(65535.0);

        let now = now_iso8601();
        let state = State {
            id: uuid_v4(),
            created_at: now.clone(),
            updated_at: now,
            created_by: Some(user_id.to_string()),
            updated_by: None,
            deleted_at: None,
            name: name.to_string(),
            description: description.to_string(),
            color: color.to_string(),
            slug: slugify(name),
            sequence: next_sequence,
            group: group.to_string(),
            is_triage: false,
            default,
            external_source,
            external_id,
            workspace: workspace_id.to_string(),
            project: project_id.to_string(),
        };
        data.states.push(state.clone());
        Ok(state)
    }

    /// Apply a partial update to a state, replicating `patch`'s external-id
    /// conflict check.
    pub fn update_state(
        &self,
        slug: &str,
        project_id: &str,
        state_id: &str,
        user_id: &str,
        patch: StatePatch,
    ) -> Result<Option<State>, StateError> {
        let mut data = self.data.lock().unwrap();
        let ws_id = match Self::workspace_id_for_slug(&data, slug) {
            Some(id) => id,
            None => return Ok(None),
        };

        // External-id uniqueness when the external id changes.
        if let Some(new_ext) = patch.external_id.as_ref().and_then(|o| o.as_ref()) {
            let current = data
                .states
                .iter()
                .find(|s| s.id == state_id && s.project == project_id);
            let changed = current.map(|s| s.external_id.as_deref()) != Some(Some(new_ext.as_str()));
            let source = patch
                .external_source
                .clone()
                .flatten()
                .or_else(|| current.and_then(|s| s.external_source.clone()));
            if changed {
                if let Some(src) = source {
                    if let Some(existing) =
                        Self::find_state_by_external(&data, project_id, &src, new_ext)
                    {
                        if existing.id != state_id {
                            return Err(StateError::Conflict(
                                "State with the same external id and external source already exists"
                                    .into(),
                                existing.id,
                            ));
                        }
                    }
                }
            }
        }

        // Clearing other defaults must happen before we take a mutable borrow
        // of the target, so resolve it up front.
        let make_default = matches!(patch.default, Some(true));
        if make_default {
            for s in data.states.iter_mut().filter(|s| s.project == project_id) {
                s.default = false;
            }
        }

        let state = data.states.iter_mut().find(|s| {
            s.id == state_id && s.workspace == ws_id && s.project == project_id && !s.is_triage
        });
        let state = match state {
            Some(s) => s,
            None => return Ok(None),
        };

        if let Some(v) = patch.name {
            state.slug = slugify(&v);
            state.name = v;
        }
        if let Some(v) = patch.description {
            state.description = v;
        }
        if let Some(v) = patch.color {
            state.color = v;
        }
        if let Some(v) = patch.group {
            state.group = v;
        }
        if let Some(v) = patch.default {
            state.default = v;
        }
        if let Some(v) = patch.external_source {
            state.external_source = v;
        }
        if let Some(v) = patch.external_id {
            state.external_id = v;
        }
        state.updated_by = Some(user_id.to_string());
        state.updated_at = now_iso8601();
        Ok(Some(state.clone()))
    }

    /// Remove a state, returning the deletion outcome.
    pub fn delete_state(&self, slug: &str, project_id: &str, state_id: &str) -> DeleteOutcome {
        let mut data = self.data.lock().unwrap();
        let ws_id = match Self::workspace_id_for_slug(&data, slug) {
            Some(id) => id,
            None => return DeleteOutcome::NotFound,
        };
        let state = data.states.iter().find(|s| {
            s.id == state_id && s.workspace == ws_id && s.project == project_id && !s.is_triage
        });
        let state = match state {
            Some(s) => s.clone(),
            None => return DeleteOutcome::NotFound,
        };
        if state.default {
            return DeleteOutcome::DefaultState;
        }
        // No issues model in this slice, so states are always empty; the hook is
        // preserved for when work items land.
        data.states.retain(|s| s.id != state_id);
        DeleteOutcome::Deleted
    }
}

/// Partial update payload for a state. The outer `Option` distinguishes "field
/// omitted" from "field present"; the inner `Option` carries nullable values.
#[derive(Default)]
pub struct StatePatch {
    pub name: Option<String>,
    pub description: Option<String>,
    pub color: Option<String>,
    pub group: Option<String>,
    pub default: Option<bool>,
    pub external_source: Option<Option<String>>,
    pub external_id: Option<Option<String>>,
}

/// Outcome of a delete attempt, mapping to Plane's status codes.
pub enum DeleteOutcome {
    Deleted,
    DefaultState,
    NotFound,
}

/// The seeded API token, workspace slug, and project identifier are exported so
/// the binary can print them and tests can reference them.
pub const SEED_API_TOKEN: &str = "plane_api_seed_token_0123456789abcdef";
pub const SEED_WORKSPACE_SLUG: &str = "my-workspace";
