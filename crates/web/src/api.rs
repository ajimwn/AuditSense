use auditsense_shared::{
    AnalyzeWorkspaceResponse, AuthResponse, ReviewEvidenceRequest, UpdateControlRequest, UserRole,
    WorkspaceSessionRequest, WorkspaceState,
};
use gloo_net::http::Request;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use wasm_bindgen::JsCast;
use web_sys::{Blob, BlobPropertyBag, File, FormData, HtmlAnchorElement, Url};

const STORAGE_USER_KEY: &str = "auditsense_user";
const STORAGE_TOKEN_KEY: &str = "auditsense_token";
const STORAGE_TOKEN_ACTOR_KEY: &str = "auditsense_token_actor";

#[derive(Deserialize)]
struct ApiErr {
    detail: Option<String>,
}

#[derive(Deserialize)]
struct LocalUserSnapshot {
    name: String,
    role: UserRole,
    department: String,
}

impl Default for LocalUserSnapshot {
    fn default() -> Self {
        Self {
            name: "John Auditor".to_string(),
            role: UserRole::Auditor,
            department: "Internal Audit".to_string(),
        }
    }
}

async fn parse_error(response: gloo_net::http::Response) -> String {
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if let Ok(parsed) = serde_json::from_str::<ApiErr>(&text) {
        if let Some(detail) = parsed.detail {
            return detail;
        }
    }
    if text.trim().is_empty() {
        format!("Server returned HTTP {status}")
    } else {
        format!("HTTP {status}: {text}")
    }
}

fn current_local_user() -> LocalUserSnapshot {
    load_from_storage::<LocalUserSnapshot>(STORAGE_USER_KEY)
        .filter(|u| !u.name.trim().is_empty())
        .unwrap_or_default()
}

fn actor_fingerprint(u: &LocalUserSnapshot) -> String {
    format!("{}|{}|{}", u.name.trim(), u.role.as_str(), u.department.trim())
}

async fn request_fresh_session_token(u: &LocalUserSnapshot) -> Result<String, String> {
    let req = WorkspaceSessionRequest {
        name: u.name.clone(),
        role: u.role,
        department: u.department.clone(),
    };
    let response = Request::post("/api/auth/session")
        .json(&req)
        .map_err(|e| format!("Session serialization error: {e}"))?
        .send()
        .await
        .map_err(|e| format!("Network error acquiring session: {e}"))?;

    if !response.ok() {
        return Err(parse_error(response).await);
    }

    let auth = response
        .json::<AuthResponse>()
        .await
        .map_err(|e| format!("Invalid session JSON: {e}"))?;
    save_to_storage(STORAGE_TOKEN_KEY, &auth.token);
    save_to_storage(STORAGE_TOKEN_ACTOR_KEY, &actor_fingerprint(u));
    Ok(format!("Bearer {}", auth.token))
}

async fn ensure_auth_bearer(force_refresh: bool) -> Result<String, String> {
    let u = current_local_user();
    let fp = actor_fingerprint(&u);
    if !force_refresh {
        if let (Some(tok), Some(saved_fp)) = (
            load_from_storage::<String>(STORAGE_TOKEN_KEY),
            load_from_storage::<String>(STORAGE_TOKEN_ACTOR_KEY),
        ) {
            if !tok.trim().is_empty() && saved_fp == fp {
                return Ok(format!("Bearer {tok}"));
            }
        }
    }
    request_fresh_session_token(&u).await
}

pub async fn fetch_workspace() -> Result<WorkspaceState, String> {
    let mut auth = ensure_auth_bearer(false).await?;
    let mut response = Request::get("/api/workspace")
        .header("Authorization", &auth)
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;
    if response.status() == 401 {
        auth = ensure_auth_bearer(true).await?;
        response = Request::get("/api/workspace")
            .header("Authorization", &auth)
            .send()
            .await
            .map_err(|e| format!("Network error: {e}"))?;
    }
    if !response.ok() {
        return Err(parse_error(response).await);
    }
    response
        .json::<WorkspaceState>()
        .await
        .map_err(|e| format!("Invalid workspace JSON: {e}"))
}

pub async fn reset_workspace() -> Result<WorkspaceState, String> {
    let mut auth = ensure_auth_bearer(false).await?;
    let mut response = Request::post("/api/workspace/reset")
        .header("Authorization", &auth)
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;
    if response.status() == 401 {
        auth = ensure_auth_bearer(true).await?;
        response = Request::post("/api/workspace/reset")
            .header("Authorization", &auth)
            .send()
            .await
            .map_err(|e| format!("Network error: {e}"))?;
    }
    if !response.ok() {
        return Err(parse_error(response).await);
    }
    response
        .json::<WorkspaceState>()
        .await
        .map_err(|e| format!("Invalid workspace JSON: {e}"))
}

fn build_analyze_form_data(
    policy_text: &str,
    files: &[File],
    actor: &str,
) -> Result<FormData, String> {
    let form_data = FormData::new().map_err(|_| "Failed to construct FormData".to_string())?;
    form_data
        .append_with_str("actor", actor)
        .map_err(|_| "Failed to append actor".to_string())?;

    if !files.is_empty() {
        for file in files {
            form_data
                .append_with_blob_and_filename("file", file, &file.name())
                .map_err(|_| "Failed to append file".to_string())?;
        }
    } else {
        form_data
            .append_with_str("text", policy_text)
            .map_err(|_| "Failed to append text".to_string())?;
    }
    Ok(form_data)
}

pub async fn analyze_workspace(
    policy_text: &str,
    files: &[File],
    actor: &str,
) -> Result<AnalyzeWorkspaceResponse, String> {
    let mut auth = ensure_auth_bearer(false).await?;
    let mut response = Request::post("/api/workspace/analyze")
        .header("Authorization", &auth)
        .body(build_analyze_form_data(policy_text, files, actor)?)
        .map_err(|e| format!("Request error: {e}"))?
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;

    if response.status() == 401 {
        auth = ensure_auth_bearer(true).await?;
        response = Request::post("/api/workspace/analyze")
            .header("Authorization", &auth)
            .body(build_analyze_form_data(policy_text, files, actor)?)
            .map_err(|e| format!("Request error: {e}"))?
            .send()
            .await
            .map_err(|e| format!("Network error: {e}"))?;
    }

    if !response.ok() {
        return Err(parse_error(response).await);
    }

    response
        .json::<AnalyzeWorkspaceResponse>()
        .await
        .map_err(|e| format!("Invalid response JSON: {e}"))
}

pub async fn update_control(
    clause: &str,
    req: &UpdateControlRequest,
) -> Result<WorkspaceState, String> {
    let mut auth = ensure_auth_bearer(false).await?;
    let mut response = Request::put(&format!("/api/controls/{clause}"))
        .header("Authorization", &auth)
        .json(req)
        .map_err(|e| format!("Request serialization error: {e}"))?
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;

    if response.status() == 401 {
        auth = ensure_auth_bearer(true).await?;
        response = Request::put(&format!("/api/controls/{clause}"))
            .header("Authorization", &auth)
            .json(req)
            .map_err(|e| format!("Request serialization error: {e}"))?
            .send()
            .await
            .map_err(|e| format!("Network error: {e}"))?;
    }

    if !response.ok() {
        return Err(parse_error(response).await);
    }

    response
        .json::<WorkspaceState>()
        .await
        .map_err(|e| format!("Invalid workspace JSON: {e}"))
}

fn build_evidence_form_data(
    files: &[File],
    submitted_by: &str,
    submitted_department: &str,
) -> Result<FormData, String> {
    let form_data = FormData::new().map_err(|_| "Failed to construct FormData".to_string())?;
    form_data
        .append_with_str("submitted_by", submitted_by)
        .map_err(|_| "Failed to append submitted_by".to_string())?;
    form_data
        .append_with_str("submitted_department", submitted_department)
        .map_err(|_| "Failed to append submitted_department".to_string())?;

    for file in files {
        form_data
            .append_with_blob_and_filename("file", file, &file.name())
            .map_err(|_| "Failed to append evidence file".to_string())?;
    }
    Ok(form_data)
}

pub async fn upload_control_evidence(
    clause: &str,
    files: &[File],
    submitted_by: &str,
    submitted_department: &str,
) -> Result<WorkspaceState, String> {
    let mut auth = ensure_auth_bearer(false).await?;
    let mut response = Request::post(&format!("/api/controls/{clause}/evidence"))
        .header("Authorization", &auth)
        .body(build_evidence_form_data(files, submitted_by, submitted_department)?)
        .map_err(|e| format!("Evidence upload request failed: {e}"))?
        .send()
        .await
        .map_err(|e| format!("Network error uploading evidence: {e}"))?;

    if response.status() == 401 {
        auth = ensure_auth_bearer(true).await?;
        response = Request::post(&format!("/api/controls/{clause}/evidence"))
            .header("Authorization", &auth)
            .body(build_evidence_form_data(files, submitted_by, submitted_department)?)
            .map_err(|e| format!("Evidence upload request failed: {e}"))?
            .send()
            .await
            .map_err(|e| format!("Network error uploading evidence: {e}"))?;
    }

    if !response.ok() {
        return Err(parse_error(response).await);
    }

    response
        .json::<WorkspaceState>()
        .await
        .map_err(|e| format!("Invalid workspace JSON: {e}"))
}

pub async fn review_evidence(
    clause: &str,
    ev_id: &str,
    req: &ReviewEvidenceRequest,
) -> Result<WorkspaceState, String> {
    let mut auth = ensure_auth_bearer(false).await?;
    let mut response = Request::post(&format!("/api/controls/{clause}/evidence/{ev_id}/review"))
        .header("Authorization", &auth)
        .json(req)
        .map_err(|e| format!("Review serialization error: {e}"))?
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;

    if response.status() == 401 {
        auth = ensure_auth_bearer(true).await?;
        response = Request::post(&format!("/api/controls/{clause}/evidence/{ev_id}/review"))
            .header("Authorization", &auth)
            .json(req)
            .map_err(|e| format!("Review serialization error: {e}"))?
            .send()
            .await
            .map_err(|e| format!("Network error: {e}"))?;
    }

    if !response.ok() {
        return Err(parse_error(response).await);
    }

    response
        .json::<WorkspaceState>()
        .await
        .map_err(|e| format!("Invalid workspace JSON: {e}"))
}

pub async fn delete_evidence(clause: &str, ev_id: &str) -> Result<WorkspaceState, String> {
    let mut auth = ensure_auth_bearer(false).await?;
    let mut response = Request::delete(&format!("/api/controls/{clause}/evidence/{ev_id}"))
        .header("Authorization", &auth)
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;

    if response.status() == 401 {
        auth = ensure_auth_bearer(true).await?;
        response = Request::delete(&format!("/api/controls/{clause}/evidence/{ev_id}"))
            .header("Authorization", &auth)
            .send()
            .await
            .map_err(|e| format!("Network error: {e}"))?;
    }

    if !response.ok() {
        return Err(parse_error(response).await);
    }

    response
        .json::<WorkspaceState>()
        .await
        .map_err(|e| format!("Invalid workspace JSON: {e}"))
}

pub async fn delete_history_item(id: &str) -> Result<WorkspaceState, String> {
    let mut auth = ensure_auth_bearer(false).await?;
    let mut response = Request::delete(&format!("/api/history/{id}"))
        .header("Authorization", &auth)
        .send()
        .await
        .map_err(|e| format!("Network error: {e}"))?;

    if response.status() == 401 {
        auth = ensure_auth_bearer(true).await?;
        response = Request::delete(&format!("/api/history/{id}"))
            .header("Authorization", &auth)
            .send()
            .await
            .map_err(|e| format!("Network error: {e}"))?;
    }

    if !response.ok() {
        return Err(parse_error(response).await);
    }

    response
        .json::<WorkspaceState>()
        .await
        .map_err(|e| format!("Invalid workspace JSON: {e}"))
}

pub fn trigger_csv_download(filename: &str, csv_content: &str) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };

    let parts = js_sys::Array::new();
    parts.push(&wasm_bindgen::JsValue::from_str(csv_content));
    let bag = BlobPropertyBag::new();
    bag.set_type("text/csv;charset=utf-8");

    let Ok(blob) = Blob::new_with_str_sequence_and_options(&parts, &bag) else {
        return;
    };
    let Ok(url) = Url::create_object_url_with_blob(&blob) else {
        return;
    };

    if let Ok(el) = document.create_element("a") {
        if let Ok(anchor) = el.dyn_into::<HtmlAnchorElement>() {
            anchor.set_href(&url);
            anchor.set_download(filename);
            anchor.click();
        }
    }
    let _ = Url::revoke_object_url(&url);
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn save_to_storage<T: Serialize>(key: &str, value: &T) {
    if let Some(window) = web_sys::window() {
        if let Ok(Some(storage)) = window.local_storage() {
            if let Ok(json) = serde_json::to_string(value) {
                let _ = storage.set_item(key, &json);
            }
        }
    }
}

pub fn load_from_storage<T: DeserializeOwned>(key: &str) -> Option<T> {
    let window = web_sys::window()?;
    let storage = window.local_storage().ok()??;
    let raw = storage.get_item(key).ok()??;
    serde_json::from_str(&raw).ok()
}
