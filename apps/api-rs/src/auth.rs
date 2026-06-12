//! `X-Api-Key` authentication, mirroring `APIKeyAuthentication`.

use std::sync::Arc;

use crate::http::{Request, Response};
use crate::models::User;
use crate::AppState;

/// Authenticate a request via the `X-Api-Key` header.
///
/// Returns the resolved user, or a ready-to-send `401` response when the header
/// is missing or the token is invalid — matching DRF's `AuthenticationFailed`.
pub fn authenticate(req: &Request, state: &Arc<AppState>) -> Result<User, Response> {
    let token = match req.header("x-api-key") {
        Some(t) if !t.is_empty() => t,
        _ => {
            return Err(Response::error(
                401,
                "Authentication credentials were not provided.",
            ));
        }
    };

    state
        .store
        .user_for_token(token)
        .ok_or_else(|| Response::error(401, "Given API token is not valid"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::SEED_API_TOKEN;
    use std::collections::HashMap;

    fn req_with_key(key: Option<&str>) -> Request {
        let mut headers = HashMap::new();
        if let Some(k) = key {
            headers.insert("x-api-key".to_string(), k.to_string());
        }
        Request {
            method: "GET".into(),
            path: "/".into(),
            query: HashMap::new(),
            headers,
            body: Vec::new(),
            params: HashMap::new(),
        }
    }

    #[test]
    fn missing_key_is_unauthorized() {
        let state = AppState::seeded();
        let err = authenticate(&req_with_key(None), &state).unwrap_err();
        assert_eq!(err.status, 401);
    }

    #[test]
    fn invalid_key_is_unauthorized() {
        let state = AppState::seeded();
        let err = authenticate(&req_with_key(Some("nope")), &state).unwrap_err();
        assert_eq!(err.status, 401);
    }

    #[test]
    fn valid_key_resolves_user() {
        let state = AppState::seeded();
        let user = authenticate(&req_with_key(Some(SEED_API_TOKEN)), &state).unwrap();
        assert!(user.is_active);
    }
}
