pub mod analyzer;
pub mod auth;
pub mod extract;
pub mod security;
pub mod store;

use analyzer::SemanticEngine;
use auditsense_shared::{
    apply_analysis_results, calculate_policy_coverage_score, calculate_verified_compliance_score,
    AnalysisMatch, AnalyzeTextRequest, AnalyzeWorkspaceResponse, ApiStatusResponse,
    AuditHistoryItem, AuthResponse, AuthUserProfile, EvidenceAttachment, EvidenceReviewStatus,
    LoginRequest, RegisterRequest, ReviewEvidenceRequest, UpdateControlRequest, UserRole,
    WorkspaceSessionRequest,
};
use auth::{issue_token, jwt_set_cookie_header, verify_password, AuthUser};
use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use extract::{
    extract_evidence_content, validate_and_extract_document, EvidenceContent, ExtractError,
};
use security::{rate_limit_middleware, RateLimiter};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use store::{epoch_millis, format_utc_date, format_utc_timestamp, SqliteStore};
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone)]
pub struct AppState {
    pub engine: Option<Arc<Mutex<SemanticEngine>>>,
    pub store: Arc<Mutex<SqliteStore>>,
    pub jwt_secret: String,
}

#[derive(Serialize)]
struct ErrorBody {
    detail: String,
}

fn api_error(status: StatusCode, detail: impl Into<String>) -> Response {
    (
        status,
        Json(ErrorBody {
            detail: detail.into(),
        }),
    )
        .into_response()
}

fn auth_json_with_cookie(status: StatusCode, token: String, user: AuthUserProfile) -> Response {
    let cookie = jwt_set_cookie_header(&token);
    let mut resp = (status, Json(AuthResponse { token, user })).into_response();
    if let Some(val) = cookie {
        resp.headers_mut().insert(header::SET_COOKIE, val);
    }
    resp
}

fn extract_error_response(err: ExtractError) -> Response {
    match err {
        ExtractError::FileTooLarge(msg) => api_error(StatusCode::PAYLOAD_TOO_LARGE, msg),
        ExtractError::UnsupportedFormat(msg) | ExtractError::InvalidContent(msg) => {
            api_error(StatusCode::BAD_REQUEST, msg)
        }
        ExtractError::ExtractionFailed(msg) => {
            tracing::error!("Extraction Error: {msg}");
            api_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Failed to extract readable text from the uploaded document.",
            )
        }
    }
}

fn require_auditor(auth: &AuthUser) -> Result<(), Response> {
    if auth.0.role != UserRole::Auditor {
        return Err(api_error(
            StatusCode::FORBIDDEN,
            "Auditor role required for this action.",
        ));
    }
    Ok(())
}

async fn health_handler() -> Json<ApiStatusResponse> {
    Json(ApiStatusResponse {
        status: "success".to_string(),
        message: "The AuditSense Local Analysis Engine is running!".to_string(),
    })
}

async fn login_handler(State(state): State<AppState>, Json(req): Json<LoginRequest>) -> Response {
    let username = req.username.trim().to_string();
    if username.is_empty() || req.password.is_empty() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Username and password are required.",
        );
    }

    let user_opt = {
        let store = match state.store.lock() {
            Ok(s) => s,
            Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
        };
        match store.find_user_by_username(&username) {
            Ok(u) => u,
            Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
        }
    };

    let Some(stored) = user_opt else {
        return api_error(StatusCode::UNAUTHORIZED, "Invalid username or password.");
    };

    if !verify_password(&req.password, &stored.password_hash) {
        return api_error(StatusCode::UNAUTHORIZED, "Invalid username or password.");
    }

    let token = match issue_token(&stored.profile, &state.jwt_secret) {
        Ok(t) => t,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    if let Ok(store) = state.store.lock() {
        let _ = store.append_audit_log(
            "AUTH_LOGIN",
            None,
            &stored.profile.name,
            stored.profile.role.as_str(),
            "User Signed In",
            format!(
                "Authenticated user '{}' ({}) signed into local workspace.",
                stored.profile.username, stored.profile.department
            ),
            None,
            None,
        );
    }

    auth_json_with_cookie(StatusCode::OK, token, stored.profile)
}

async fn register_handler(
    State(state): State<AppState>,
    Json(req): Json<RegisterRequest>,
) -> Response {
    let created = {
        let store = match state.store.lock() {
            Ok(s) => s,
            Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
        };
        match store.create_user(
            &req.username,
            &req.display_name,
            &req.password,
            req.role,
            &req.department,
        ) {
            Ok(u) => {
                let _ = store.append_audit_log(
                    "AUTH_REGISTER",
                    None,
                    &u.name,
                    u.role.as_str(),
                    "Local User Registered",
                    format!("Registered user '{}' ({}).", u.username, u.department),
                    None,
                    Some(u.role.as_str()),
                );
                u
            }
            Err(e) => {
                let status = if e.contains("already exists") {
                    StatusCode::CONFLICT
                } else {
                    StatusCode::BAD_REQUEST
                };
                return api_error(status, e);
            }
        }
    };

    let token = match issue_token(&created, &state.jwt_secret) {
        Ok(t) => t,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    auth_json_with_cookie(StatusCode::CREATED, token, created)
}

async fn session_handler(
    State(state): State<AppState>,
    Json(req): Json<WorkspaceSessionRequest>,
) -> Response {
    let profile = {
        let store = match state.store.lock() {
            Ok(s) => s,
            Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
        };
        match store.ensure_workspace_user(&req.name, req.role, &req.department) {
            Ok(u) => {
                let _ = store.append_audit_log(
                    "AUTH_WORKSPACE_SESSION",
                    None,
                    &u.name,
                    u.role.as_str(),
                    "Workspace Session Issued",
                    format!(
                        "Issued signed local JWT session for {} ({} · {}).",
                        u.name,
                        u.role.as_str(),
                        u.department
                    ),
                    None,
                    Some(u.role.as_str()),
                );
                u
            }
            Err(e) => return api_error(StatusCode::BAD_REQUEST, e),
        }
    };

    let token = match issue_token(&profile, &state.jwt_secret) {
        Ok(t) => t,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    auth_json_with_cookie(StatusCode::OK, token, profile)
}

async fn me_handler(AuthUser(user): AuthUser) -> Response {
    Json(user).into_response()
}

async fn get_workspace_handler(AuthUser(_user): AuthUser, State(state): State<AppState>) -> Response {
    let store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };
    match store.load_workspace_state() {
        Ok(ws) => Json(ws).into_response(),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn get_audit_logs_handler(
    AuthUser(_user): AuthUser,
    State(state): State<AppState>,
) -> Response {
    let store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };
    match store.list_audit_logs(100) {
        Ok(logs) => Json(logs).into_response(),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn reset_workspace_handler(auth: AuthUser, State(state): State<AppState>) -> Response {
    if let Err(resp) = require_auditor(&auth) {
        return resp;
    }

    let store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };

    if let Err(e) = store.reset_controls_to_baseline() {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    if let Err(e) = store.append_audit_log(
        "WORKSPACE_RESET",
        None,
        &auth.0.name,
        auth.0.role.as_str(),
        "Workspace Reset",
        "Control checklist reset to clean ISO/IEC 27001:2022 baseline.",
        None,
        Some("Baseline (93 controls)"),
    ) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    match store.load_workspace_state() {
        Ok(ws) => Json(ws).into_response(),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn analyze_workspace_handler(
    auth: AuthUser,
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Response {
    if let Err(resp) = require_auditor(&auth) {
        return resp;
    }

    let mut extracted_parts: Vec<String> = Vec::new();
    let mut raw_text_parts: Vec<String> = Vec::new();
    let mut file_names: Vec<String> = Vec::new();
    let mut has_files = false;

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "file" {
            has_files = true;
            let filename = field.file_name().unwrap_or("upload.txt").to_string();
            let content_type = field.content_type().map(|s| s.to_string());
            let bytes = match field.bytes().await {
                Ok(b) => b,
                Err(e) => {
                    tracing::error!("Failed reading uploaded file bytes: {e}");
                    return api_error(StatusCode::BAD_REQUEST, "Failed to read uploaded file.");
                }
            };
            match validate_and_extract_document(&filename, content_type.as_deref(), &bytes) {
                Ok((text, _mime)) => {
                    file_names.push(filename);
                    if !text.trim().is_empty() {
                        extracted_parts.push(text);
                    }
                }
                Err(err) => return extract_error_response(err),
            }
        } else if name == "text" {
            if let Ok(text) = field.text().await {
                if !text.trim().is_empty() {
                    raw_text_parts.push(text);
                }
            }
        }
    }

    let clean_payload = if has_files {
        extracted_parts.join("\n")
    } else if !raw_text_parts.is_empty() {
        raw_text_parts.join("\n")
    } else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "No valid policy content detected. Please provide text or a PDF/DOCX/TXT document.",
        );
    };

    if clean_payload.trim().len() < 10 {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Insufficient text content detected for analysis.",
        );
    }

    let Some(engine_arc) = state.engine.clone() else {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Semantic embedding engine is not initialized in this mode.",
        );
    };

    let payload_for_ai = clean_payload.clone();
    let matches_res: Result<Vec<AnalysisMatch>, String> =
        tokio::task::spawn_blocking(move || {
            let mut engine = engine_arc
                .lock()
                .map_err(|_| "Analysis engine lock poisoned".to_string())?;
            engine.analyze_policy(&payload_for_ai)
        })
        .await
        .map_err(|e| format!("Analysis worker panicked: {e}"))
        .and_then(|r| r);

    let matches = match matches_res {
        Ok(m) => m,
        Err(err) => {
            tracing::error!("Analysis error: {err}");
            return api_error(StatusCode::INTERNAL_SERVER_ERROR, err);
        }
    };

    let matched_count = matches.len();
    let original_text = if has_files {
        format!("[Uploaded Documents: {}]", file_names.join(", "))
    } else {
        clean_payload
    };

    let store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };

    let current_ws = match store.load_workspace_state() {
        Ok(ws) => ws,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let updated_items = apply_analysis_results(current_ws.items, matches);
    let policy_score = calculate_policy_coverage_score(&updated_items);
    let verified_score = calculate_verified_compliance_score(&updated_items);

    if let Err(e) = store.replace_all_controls(&updated_items) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    let ms_str = epoch_millis().to_string();
    let suffix = if ms_str.len() > 7 {
        &ms_str[ms_str.len() - 7..]
    } else {
        &ms_str
    };
    let history_entry = AuditHistoryItem {
        id: format!("AUD-{suffix}"),
        date_display: format_utc_date(),
        control_count: updated_items.len(),
        policy_coverage_score: policy_score,
        verified_compliance_score: verified_score,
        matched_controls: matched_count,
        results: updated_items,
        original_text,
        uploaded_documents: file_names,
        audited_by: auth.0.name.clone(),
    };

    if let Err(e) = store.insert_audit_session(&history_entry) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    if let Err(e) = store.append_audit_log(
        "AI_POLICY_ANALYSIS",
        None,
        &auth.0.name,
        auth.0.role.as_str(),
        "AI Policy Analysis Complete",
        format!(
            "Mapped {matched_count} controls ({policy_score}% policy coverage, {verified_score}% evidence-verified)."
        ),
        None,
        Some(&format!("session={}", history_entry.id)),
    ) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    match store.load_workspace_state() {
        Ok(ws) => Json(AnalyzeWorkspaceResponse {
            matched_count,
            workspace: ws,
        })
        .into_response(),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn update_control_handler(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(clause): Path<String>,
    Json(req): Json<UpdateControlRequest>,
) -> Response {
    if auth.0.role != UserRole::Auditor
        && (req.status.is_some() || req.applicability.is_some() || req.auditor_notes.is_some())
    {
        return api_error(
            StatusCode::FORBIDDEN,
            "Only an Internal Auditor can override control status, SoA applicability, or auditor guidance.",
        );
    }

    let store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };

    let ws = match store.load_workspace_state() {
        Ok(w) => w,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let Some(mut item) = ws.items.into_iter().find(|i| i.iso_clause == clause) else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("ISO 27001 control {clause} not found."),
        );
    };

    if let Some(Some(ref requested_status)) = req.status {
        if requested_status == "Implemented" && !item.has_approved_evidence() {
            return api_error(
                StatusCode::BAD_REQUEST,
                "Cannot mark control Implemented without at least one Auditor-Approved evidence artifact.",
            );
        }
    }

    let prev_snapshot = format!(
        "status={}, SoA={}, dept={}, owner={}, due={}",
        item.status.as_deref().unwrap_or("Unassessed"),
        item.applicability,
        item.owner_department,
        item.assigned_owner,
        item.due_date
    );

    let mut changed_summary = Vec::new();
    if let Some(new_status) = req.status {
        item.status = new_status.clone();
        changed_summary.push(format!(
            "status={}",
            new_status.as_deref().unwrap_or("Unassessed")
        ));
    }
    if let Some(app) = req.applicability {
        item.applicability = app.clone();
        changed_summary.push(format!("SoA={app}"));
    }
    if let Some(dept) = req.owner_department {
        if item.owner_department != dept {
            changed_summary.push(format!("dept={dept}"));
        }
        item.owner_department = dept;
    }
    if let Some(owner) = req.assigned_owner {
        if item.assigned_owner != owner {
            changed_summary.push(format!("owner={owner}"));
        }
        item.assigned_owner = owner;
    }
    if let Some(due) = req.due_date {
        if item.due_date != due {
            changed_summary.push(format!("due={due}"));
        }
        item.due_date = due;
    }
    if let Some(just) = req.justification {
        if item.justification != just {
            changed_summary.push("justification updated".to_string());
        }
        item.justification = just;
    }
    if let Some(notes) = req.auditor_notes {
        if item.auditor_notes != notes {
            changed_summary.push("auditor_notes updated".to_string());
        }
        item.auditor_notes = notes;
    }

    if let Err(e) = store.update_control(&item) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    let new_snapshot = format!(
        "status={}, SoA={}, dept={}, owner={}, due={}",
        item.status.as_deref().unwrap_or("Unassessed"),
        item.applicability,
        item.owner_department,
        item.assigned_owner,
        item.due_date
    );

    let detail = if changed_summary.is_empty() {
        format!("Manual update saved for Control {clause}")
    } else {
        changed_summary.join(", ")
    };

    if let Err(e) = store.append_audit_log(
        "HITL_CONTROL_OVERRIDE",
        Some(&clause),
        &auth.0.name,
        auth.0.role.as_str(),
        format!("Control {clause} Updated"),
        detail,
        Some(&prev_snapshot),
        Some(&new_snapshot),
    ) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    match store.load_workspace_state() {
        Ok(updated_ws) => Json(updated_ws).into_response(),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn upload_control_evidence_handler(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(clause): Path<String>,
    mut multipart: Multipart,
) -> Response {
    let submitted_by = auth.0.name.clone();
    let submitted_department = auth.0.department.clone();
    let mut uploaded: Vec<(String, Option<String>, Vec<u8>)> = Vec::new();

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "file" {
            let filename = field.file_name().unwrap_or("evidence.txt").to_string();
            let content_type = field.content_type().map(|s| s.to_string());
            match field.bytes().await {
                Ok(b) => uploaded.push((filename, content_type, b.to_vec())),
                Err(e) => {
                    return api_error(
                        StatusCode::BAD_REQUEST,
                        format!("Failed reading uploaded evidence file: {e}"),
                    );
                }
            }
        }
    }

    if uploaded.is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "No evidence file provided.");
    }

    let mut item_opt = {
        let store = match state.store.lock() {
            Ok(s) => s,
            Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
        };
        let ws = match store.load_workspace_state() {
            Ok(w) => w,
            Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
        };
        ws.items.into_iter().find(|i| i.iso_clause == clause)
    };

    let Some(ref mut target_item) = item_opt else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("ISO 27001 control {clause} not found."),
        );
    };

    let mut validated_files: Vec<(String, String, &'static str, Vec<u8>)> = Vec::new();
    for (filename, content_type, bytes) in uploaded {
        match extract_evidence_content(&filename, content_type.as_deref(), &bytes) {
            Ok((EvidenceContent::Text(text), mime)) => {
                validated_files.push((filename, text, mime, bytes));
            }
            Err(err) => return extract_error_response(err),
        }
    }

    let engine_opt = state.engine.clone();
    let store_arc = state.store.clone();
    let clause_clone = clause.clone();
    let sub_by_clone = submitted_by.clone();
    let sub_dept_clone = submitted_department.clone();

    let created_res: Result<Vec<(EvidenceAttachment, PathBuf, &'static str)>, String> =
        tokio::task::spawn_blocking(move || {
            let uploaded_at = format_utc_timestamp();
            let base_ms = epoch_millis();
            let mut out = Vec::with_capacity(validated_files.len());

            for (idx, (filename, text, mime, bytes)) in validated_files.into_iter().enumerate() {
                let ev_id = format!("EV-{base_ms}-{idx}");
                let stored_path = {
                    let store = store_arc
                        .lock()
                        .map_err(|_| "Store lock poisoned".to_string())?;
                    store.save_upload_bytes(&ev_id, &filename, &bytes)?
                };

                let size_bytes = bytes.len() as u64;
                let preview: String = text
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(220)
                    .collect();
                let extracted_summary = if preview.is_empty() {
                    "Empty sanitized text document.".to_string()
                } else if text.chars().count() > 220 {
                    format!("{preview}...")
                } else {
                    preview
                };

                let (alignment_confidence, alignment_feedback) = if let Some(ref eng) = engine_opt {
                    let mut guard = eng
                        .lock()
                        .map_err(|_| "Analysis engine lock poisoned".to_string())?;
                    let (conf, fb) = guard.verify_evidence_for_clause(&clause_clone, &text)?;
                    (Some(conf), fb)
                } else {
                    (
                        None,
                        format!(
                            "Sanitized artifact attached to Control {clause_clone} for auditor verification."
                        ),
                    )
                };

                let att = EvidenceAttachment {
                    id: ev_id.clone(),
                    filename,
                    download_url: format!("/api/evidence/download/{ev_id}"),
                    size_bytes,
                    submitted_by: sub_by_clone.clone(),
                    submitted_department: sub_dept_clone.clone(),
                    uploaded_at: uploaded_at.clone(),
                    extracted_summary,
                    alignment_confidence,
                    alignment_feedback,
                    review_status: EvidenceReviewStatus::PendingReview,
                    reviewer_comment: String::new(),
                    reviewed_by: None,
                };
                out.push((att, stored_path, mime));
            }

            Ok(out)
        })
        .await
        .map_err(|e| format!("Evidence worker panicked: {e}"))
        .and_then(|r| r);

    let created = match created_res {
        Ok(a) => a,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err),
    };

    let count = created.len();
    let store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };

    for (att, stored_path, mime) in &created {
        if let Err(e) = store.insert_evidence(&clause, att, stored_path, mime) {
            return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
        target_item.evidence_files.push(att.clone());
    }

    if !target_item.is_verified_implemented() {
        target_item.status = Some("Pending Review".to_string());
        if let Err(e) = store.update_control(target_item) {
            return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
        }
    }

    if let Err(e) = store.append_audit_log(
        "EVIDENCE_UPLOADED",
        Some(&clause),
        &auth.0.name,
        auth.0.role.as_str(),
        format!("Evidence Submitted for Control {clause}"),
        format!(
            "{count} file(s) uploaded by {submitted_by} ({submitted_department}) — pending auditor review."
        ),
        None,
        Some("PendingReview"),
    ) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    match store.load_workspace_state() {
        Ok(ws) => Json(ws).into_response(),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn review_evidence_handler(
    auth: AuthUser,
    State(state): State<AppState>,
    Path((clause, ev_id)): Path<(String, String)>,
    Json(req): Json<ReviewEvidenceRequest>,
) -> Response {
    if let Err(resp) = require_auditor(&auth) {
        return resp;
    }

    let store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };

    let ws = match store.load_workspace_state() {
        Ok(w) => w,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let Some(mut item) = ws.items.into_iter().find(|i| i.iso_clause == clause) else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("ISO 27001 control {clause} not found."),
        );
    };

    let Some(att) = item.evidence_files.iter_mut().find(|e| e.id == ev_id) else {
        return api_error(StatusCode::NOT_FOUND, "Evidence artifact not found.");
    };

    let prev_review = att.review_status.label().to_string();
    let ev_filename = att.filename.clone();
    att.review_status = req.review_status;
    att.reviewer_comment = req.reviewer_comment.clone();
    att.reviewed_by = Some(auth.0.name.clone());

    match req.review_status {
        EvidenceReviewStatus::Approved => {
            item.status = Some("Implemented".to_string());
        }
        EvidenceReviewStatus::Rejected => {
            if item.has_approved_evidence() {
                item.status = Some("Implemented".to_string());
            } else if item.has_pending_evidence() {
                item.status = Some("Pending Review".to_string());
            } else if item.policy_covered {
                item.status = Some("Policy Covered".to_string());
            } else {
                item.status = Some("Not Implemented".to_string());
            }
        }
        EvidenceReviewStatus::PendingReview => {
            if !item.has_approved_evidence() {
                item.status = Some("Pending Review".to_string());
            }
        }
    }

    if let Err(e) = store.update_evidence_review(
        &ev_id,
        req.review_status,
        &req.reviewer_comment,
        &auth.0.name,
    ) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    if let Err(e) = store.update_control(&item) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    if let Err(e) = store.append_audit_log(
        "HITL_EVIDENCE_REVIEW",
        Some(&clause),
        &auth.0.name,
        auth.0.role.as_str(),
        format!(
            "Evidence {} for Control {}",
            req.review_status.label(),
            clause
        ),
        format!(
            "Artifact '{ev_filename}' reviewed by {}. Comment: {}",
            auth.0.name, req.reviewer_comment
        ),
        Some(&prev_review),
        Some(req.review_status.label()),
    ) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    match store.load_workspace_state() {
        Ok(updated) => Json(updated).into_response(),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_evidence_handler(
    auth: AuthUser,
    State(state): State<AppState>,
    Path((clause, ev_id)): Path<(String, String)>,
) -> Response {
    let store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };

    let ws = match store.load_workspace_state() {
        Ok(w) => w,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };

    let Some(mut item) = ws.items.into_iter().find(|i| i.iso_clause == clause) else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("ISO 27001 control {clause} not found."),
        );
    };

    let Some(removed_att) = item.evidence_files.iter().find(|e| e.id == ev_id).cloned() else {
        return api_error(StatusCode::NOT_FOUND, "Evidence artifact not found.");
    };

    if auth.0.role != UserRole::Auditor && removed_att.submitted_by != auth.0.name {
        return api_error(
            StatusCode::FORBIDDEN,
            "You can only delete evidence artifacts you submitted.",
        );
    }

    item.evidence_files.retain(|e| e.id != ev_id);
    if !item.has_approved_evidence() && item.status.as_deref() == Some("Implemented") {
        item.status = Some(if item.has_pending_evidence() {
            "Pending Review".to_string()
        } else if item.policy_covered {
            "Policy Covered".to_string()
        } else {
            "Not Implemented".to_string()
        });
    }

    if let Err(e) = store.delete_evidence(&ev_id) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    if let Err(e) = store.update_control(&item) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    if let Err(e) = store.append_audit_log(
        "EVIDENCE_DELETED",
        Some(&clause),
        &auth.0.name,
        auth.0.role.as_str(),
        format!("Evidence Removed from Control {clause}"),
        format!("Deleted artifact '{}'.", removed_att.filename),
        Some(&removed_att.filename),
        None,
    ) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    match store.load_workspace_state() {
        Ok(updated) => Json(updated).into_response(),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn delete_history_handler(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    if let Err(resp) = require_auditor(&auth) {
        return resp;
    }

    let store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };
    if let Err(e) = store.delete_audit_session(&id) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    let _ = store.append_audit_log(
        "HISTORY_DELETED",
        None,
        &auth.0.name,
        auth.0.role.as_str(),
        "Audit Snapshot Deleted",
        format!("Deleted audit session snapshot {id}."),
        Some(&id),
        None,
    );
    match store.load_workspace_state() {
        Ok(updated) => Json(updated).into_response(),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn download_evidence_handler(
    _auth: AuthUser,
    State(state): State<AppState>,
    Path(ev_id): Path<String>,
) -> Response {
    let found = {
        let store = match state.store.lock() {
            Ok(s) => s,
            Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
        };
        store.find_evidence_file(&ev_id)
    };

    let Some((path, filename, _mime)) = found else {
        return api_error(StatusCode::NOT_FOUND, "Evidence file not found on server.");
    };

    let bytes = match tokio::fs::read(&path).await {
        Ok(b) => b,
        Err(e) => {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed reading stored evidence file: {e}"),
            );
        }
    };

    let disp = format!("attachment; filename=\"{}\"", filename.replace('"', "_"));
    let mut resp = (StatusCode::OK, bytes).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    resp.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    if let Ok(val) = HeaderValue::from_str(&disp) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, val);
    }
    resp
}

async fn analyze_handler(
    _auth: AuthUser,
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Response {
    let mut extracted_parts: Vec<String> = Vec::new();
    let mut raw_text_parts: Vec<String> = Vec::new();
    let mut has_files = false;

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "file" {
            has_files = true;
            let filename = field.file_name().unwrap_or("upload.txt").to_string();
            let content_type = field.content_type().map(|s| s.to_string());
            let bytes = match field.bytes().await {
                Ok(b) => b,
                Err(e) => {
                    tracing::error!("Failed reading uploaded file bytes: {e}");
                    return api_error(StatusCode::BAD_REQUEST, "Failed to read uploaded file.");
                }
            };

            match validate_and_extract_document(&filename, content_type.as_deref(), &bytes) {
                Ok((text, _)) => {
                    if !text.trim().is_empty() {
                        extracted_parts.push(text);
                    }
                }
                Err(err) => return extract_error_response(err),
            }
        } else if name == "text" {
            if let Ok(text) = field.text().await {
                if !text.trim().is_empty() {
                    raw_text_parts.push(text);
                }
            }
        }
    }

    let clean_payload = if has_files {
        extracted_parts.join("\n")
    } else if !raw_text_parts.is_empty() {
        raw_text_parts.join("\n")
    } else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "No valid policy content detected. Please provide text or a PDF/DOCX/TXT file.",
        );
    };

    if clean_payload.trim().len() < 10 {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Insufficient text content detected for analysis.",
        );
    }

    run_analysis(state, clean_payload).await
}

async fn analyze_text_handler(
    _auth: AuthUser,
    State(state): State<AppState>,
    Json(request): Json<AnalyzeTextRequest>,
) -> Response {
    let text = request.text.unwrap_or_default();
    if text.trim().len() < 5 {
        return api_error(StatusCode::BAD_REQUEST, "No valid text provided.");
    }
    run_analysis(state, text).await
}

async fn run_analysis(state: AppState, payload: String) -> Response {
    let Some(engine_arc) = state.engine else {
        return api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Semantic embedding engine is not initialized in this mode.",
        );
    };

    let result: Result<Vec<AnalysisMatch>, String> = tokio::task::spawn_blocking(move || {
        let mut engine = engine_arc
            .lock()
            .map_err(|_| "Analysis engine lock poisoned".to_string())?;
        engine.analyze_policy(&payload)
    })
    .await
    .map_err(|e| format!("Analysis worker panicked: {e}"))
    .and_then(|res| res);

    match result {
        Ok(matches) => Json(matches).into_response(),
        Err(err) => {
            tracing::error!("Analysis error: {err}");
            api_error(StatusCode::INTERNAL_SERVER_ERROR, err)
        }
    }
}

pub fn build_router(
    state: AppState,
    allowed_origins: Vec<HeaderValue>,
    rate_limiter: RateLimiter,
    dist_dir: Option<PathBuf>,
) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(allowed_origins)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, header::ACCEPT]);

    let rate_limited_routes = Router::new()
        .route("/api/workspace/analyze", post(analyze_workspace_handler))
        .route(
            "/api/controls/{clause}/evidence",
            post(upload_control_evidence_handler),
        )
        .route("/analyze", post(analyze_handler))
        .route("/analyze-text", post(analyze_text_handler))
        .layer(middleware::from_fn_with_state(
            rate_limiter,
            rate_limit_middleware,
        ));

    let mut app = Router::new()
        .route("/api/health", get(health_handler))
        .route("/api/auth/login", post(login_handler))
        .route("/api/auth/register", post(register_handler))
        .route("/api/auth/session", post(session_handler))
        .route("/api/auth/me", get(me_handler))
        .route("/api/workspace", get(get_workspace_handler))
        .route("/api/workspace/reset", post(reset_workspace_handler))
        .route("/api/audit-logs", get(get_audit_logs_handler))
        .route("/api/controls/{clause}", put(update_control_handler))
        .route(
            "/api/controls/{clause}/evidence/{ev_id}/review",
            post(review_evidence_handler),
        )
        .route(
            "/api/controls/{clause}/evidence/{ev_id}",
            delete(delete_evidence_handler),
        )
        .route("/api/history/{id}", delete(delete_history_handler))
        .route(
            "/api/evidence/download/{ev_id}",
            get(download_evidence_handler),
        )
        .merge(rate_limited_routes)
        .layer(DefaultBodyLimit::max(15 * 1024 * 1024))
        .layer(cors)
        .with_state(state);

    if let Some(dir) = dist_dir {
        tracing::info!("Serving Rust WASM frontend from {}", dir.display());
        let index_html = dir.join("index.html");
        let spa_service = ServeDir::new(&dir).not_found_service(ServeFile::new(index_html));
        app = app.fallback_service(spa_service);
    } else {
        app = app.route("/", get(health_handler));
    }

    app
}
