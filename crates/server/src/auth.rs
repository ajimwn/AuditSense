use crate::AppState;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use auditsense_shared::{AuthUserProfile, UserRole};
use axum::extract::FromRequestParts;
use axum::http::header::{AUTHORIZATION, COOKIE};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const TOKEN_TTL_SECS: usize = 60 * 60 * 24;
pub const JWT_COOKIE_NAME: &str = "auditsense_jwt";

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub username: String,
    pub name: String,
    pub role: String,
    pub department: String,
    pub iat: usize,
    pub exp: usize,
}

#[derive(Debug, Clone)]
pub struct AuthUser(pub AuthUserProfile);

pub fn hash_password(password: &str) -> Result<String, String> {
    if password.len() < 8 {
        return Err("Password must be at least 8 characters long.".to_string());
    }
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| format!("Failed to hash password: {e}"))
}

pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(stored_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn load_or_create_jwt_secret(base_dir: &Path) -> Result<String, String> {
    if let Ok(secret) = std::env::var("AUDITSENSE_JWT_SECRET") {
        let trimmed = secret.trim();
        if trimmed.len() >= 16 {
            return Ok(trimmed.to_string());
        }
    }

    let secret_path = base_dir.join(".jwt_secret");
    if let Ok(existing) = fs::read_to_string(&secret_path) {
        let trimmed = existing.trim();
        if trimmed.len() >= 32 {
            return Ok(trimmed.to_string());
        }
    }

    let mut random_bytes = [0u8; 32];
    OsRng.fill_bytes(&mut random_bytes);
    let hex_secret: String = random_bytes.iter().map(|b| format!("{b:02x}")).collect();
    fs::create_dir_all(base_dir)
        .map_err(|e| format!("Failed to create data dir for JWT secret: {e}"))?;
    fs::write(&secret_path, &hex_secret)
        .map_err(|e| format!("Failed to persist local JWT secret: {e}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&secret_path, fs::Permissions::from_mode(0o600));
    }

    Ok(hex_secret)
}

pub fn issue_token(user: &AuthUserProfile, secret: &str) -> Result<String, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as usize)
        .unwrap_or(0);
    let claims = Claims {
        sub: user.id.clone(),
        username: user.username.clone(),
        name: user.name.clone(),
        role: user.role.as_str().to_string(),
        department: user.department.clone(),
        iat: now,
        exp: now.saturating_add(TOKEN_TTL_SECS),
    };

    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .map_err(|e| format!("Failed to issue JWT token: {e}"))
}

pub fn verify_token(token: &str, secret: &str) -> Result<AuthUserProfile, String> {
    let validation = Validation::default();
    let decoded = decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &validation,
    )
    .map_err(|e| format!("Invalid or expired authentication token: {e}"))?;

    let c = decoded.claims;
    Ok(AuthUserProfile {
        id: c.sub,
        username: c.username,
        name: c.name,
        role: UserRole::from_str_lossy(&c.role),
        department: c.department,
    })
}

pub fn jwt_set_cookie_header(token: &str) -> Option<HeaderValue> {
    let cookie = format!("{JWT_COOKIE_NAME}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={TOKEN_TTL_SECS}");
    HeaderValue::from_str(&cookie).ok()
}

fn extract_cookie_token(parts: &Parts) -> Option<&str> {
    let raw = parts.headers.get(COOKIE)?.to_str().ok()?;
    for pair in raw.split(';') {
        let mut split = pair.trim().splitn(2, '=');
        let k = split.next()?.trim();
        let v = split.next()?.trim();
        if k == JWT_COOKIE_NAME && !v.is_empty() {
            return Some(v);
        }
    }
    None
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = if let Some(auth_val) = parts.headers.get(AUTHORIZATION) {
            let auth_str = auth_val.to_str().unwrap_or("");
            let Some(bearer) = auth_str.strip_prefix("Bearer ").map(str::trim) else {
                return Err((
                    StatusCode::UNAUTHORIZED,
                    Json(serde_json::json!({
                        "detail": "Authentication required. Invalid Authorization scheme."
                    })),
                )
                    .into_response());
            };
            if bearer.is_empty() {
                return Err((
                    StatusCode::UNAUTHORIZED,
                    Json(serde_json::json!({
                        "detail": "Authentication required. Empty Bearer JWT token."
                    })),
                )
                    .into_response());
            }
            bearer
        } else if let Some(cookie_tok) = extract_cookie_token(parts) {
            cookie_tok
        } else {
            return Err((
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({
                    "detail": "Authentication required. Missing Bearer JWT token."
                })),
            )
                .into_response());
        };

        match verify_token(token, &state.jwt_secret) {
            Ok(user) => Ok(AuthUser(user)),
            Err(reason) => Err((
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({ "detail": reason })),
            )
                .into_response()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argon2id_hashes_and_verifies_passwords() {
        let hash = hash_password("StrongLocalPass!23").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password("StrongLocalPass!23", &hash));
        assert!(!verify_password("WrongPassword", &hash));
    }

    #[test]
    fn jwt_roundtrip_and_wrong_secret_rejection() {
        let user = AuthUserProfile {
            id: "USR-1".to_string(),
            username: "auditor".to_string(),
            name: "John Auditor".to_string(),
            role: UserRole::Auditor,
            department: "Internal Audit".to_string(),
        };
        let token = issue_token(&user, "local-test-secret-0123456789abcdef").unwrap();
        let verified = verify_token(&token, "local-test-secret-0123456789abcdef").unwrap();
        assert_eq!(verified, user);
        assert!(verify_token(&token, "wrong-secret-0123456789abcdef").is_err());
    }
}
