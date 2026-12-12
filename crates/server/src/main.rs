mod analyzer;
mod extract;
mod store;

use analyzer::SemanticEngine;
use auditsense_shared::{
    apply_analysis_results, calculate_policy_coverage_score, calculate_verified_compliance_score,
    get_annex_a_2022, AnalysisMatch, AnalyzeTextRequest, AnalyzeWorkspaceResponse,
    ApiStatusResponse, AuditHistoryItem, EvidenceAttachment, EvidenceReviewStatus,
    ReviewEvidenceRequest, UpdateControlRequest, WorkspaceState,
};
use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use extract::{extract_evidence_content, extract_text_from_bytes, EvidenceContent, ExtractError};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use store::{epoch_millis, format_utc_date, format_utc_timestamp, WorkspaceStore};
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone)]
struct AppState {
    engine: Arc<Mutex<SemanticEngine>>,
    store: Arc<Mutex<WorkspaceStore>>,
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

async fn health_handler() -> Json<ApiStatusResponse> {
    Json(ApiStatusResponse {
        status: "success".to_string(),
        message: "The AuditSense Analysis Engine is running!".to_string(),
    })
}

async fn get_workspace_handler(State(state): State<AppState>) -> Response {
    match state.store.lock() {
        Ok(store) => Json(store.state.clone()).into_response(),
        Err(_) => api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    }
}

async fn reset_workspace_handler(State(state): State<AppState>) -> Response {
    let mut store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };

    // Clean up existing evidence files on disk
    let ev_ids: Vec<String> = store
        .state
        .items
        .iter()
        .flat_map(|i| i.evidence_files.iter().map(|e| e.id.clone()))
        .collect();
    for ev_id in ev_ids {
        store.delete_upload_file(&ev_id);
    }

    store.state.items = get_annex_a_2022();
    store.push_activity(
        "Workspace Reset",
        "Control checklist reset to clean ISO/IEC 27001:2022 baseline.",
        "Internal Auditor",
    );
    if let Err(e) = store.save() {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    Json(store.state.clone()).into_response()
}

async fn analyze_workspace_handler(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Response {
    let mut extracted_parts: Vec<String> = Vec::new();
    let mut raw_text_parts: Vec<String> = Vec::new();
    let mut file_names: Vec<String> = Vec::new();
    let mut has_files = false;
    let mut actor = "Internal Auditor".to_string();

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "file" {
            has_files = true;
            let filename = field.file_name().unwrap_or("upload.txt").to_string();
            file_names.push(filename.clone());
            let bytes = match field.bytes().await {
                Ok(b) => b,
                Err(e) => {
                    tracing::error!("Failed reading uploaded file bytes: {e}");
                    return api_error(StatusCode::BAD_REQUEST, "Failed to read uploaded file.");
                }
            };
            match extract_text_from_bytes(&filename, &bytes) {
                Ok(text) => {
                    if !text.trim().is_empty() {
                        extracted_parts.push(text);
                    }
                }
                Err(ExtractError::UnsupportedFormat(msg)) => {
                    return api_error(StatusCode::BAD_REQUEST, msg);
                }
                Err(ExtractError::ExtractionFailed(msg)) => {
                    tracing::error!("Extraction Error: {msg}");
                    return api_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "The Analysis Engine failed to extract text from the provided document.",
                    );
                }
            }
        } else if name == "text" {
            if let Ok(text) = field.text().await {
                if !text.trim().is_empty() {
                    raw_text_parts.push(text);
                }
            }
        } else if name == "actor" {
            if let Ok(val) = field.text().await {
                if !val.trim().is_empty() {
                    actor = val.trim().to_string();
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
            "No valid policy content detected. Please provide text or a document file.",
        );
    };

    if clean_payload.trim().len() < 10 {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Insufficient text content detected for analysis.",
        );
    }

    let payload_for_ai = clean_payload.clone();
    let engine_state = state.clone();
    let matches_res: Result<Vec<AnalysisMatch>, String> =
        tokio::task::spawn_blocking(move || {
            let mut engine = engine_state
                .engine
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

    let mut store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };

    let updated_items = apply_analysis_results(store.state.items.clone(), matches);
    let policy_score = calculate_policy_coverage_score(&updated_items);
    let verified_score = calculate_verified_compliance_score(&updated_items);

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
        results: updated_items.clone(),
        original_text,
        audited_by: actor.clone(),
    };

    store.state.items = updated_items;
    store.state.history.insert(0, history_entry);
    store.push_activity(
        "AI Policy Analysis Complete",
        format!(
            "Mapped {matched_count} controls ({policy_score}% policy coverage, {verified_score}% evidence-verified)."
        ),
        actor,
    );

    if let Err(e) = store.save() {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    Json(AnalyzeWorkspaceResponse {
        matched_count,
        workspace: store.state.clone(),
    })
    .into_response()
}

async fn update_control_handler(
    State(state): State<AppState>,
    Path(clause): Path<String>,
    Json(req): Json<UpdateControlRequest>,
) -> Response {
    let mut store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };

    let Some(idx) = store
        .state
        .items
        .iter()
        .position(|i| i.iso_clause == clause)
    else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("ISO 27001 control {clause} not found."),
        );
    };

    if let Some(Some(ref requested_status)) = req.status {
        if requested_status == "Implemented" && !store.state.items[idx].has_approved_evidence() {
            return api_error(
                StatusCode::BAD_REQUEST,
                "Cannot mark control Implemented without at least one Auditor-Approved evidence artifact.",
            );
        }
    }

    let mut changed_summary = Vec::new();
    {
        let item = &mut store.state.items[idx];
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
            item.owner_department = dept;
        }
        if let Some(owner) = req.assigned_owner {
            item.assigned_owner = owner;
        }
        if let Some(due) = req.due_date {
            item.due_date = due;
        }
        if let Some(just) = req.justification {
            item.justification = just;
        }
        if let Some(notes) = req.auditor_notes {
            item.auditor_notes = notes;
        }
    }

    let actor = req.actor.unwrap_or_else(|| "Internal Auditor".to_string());
    if !changed_summary.is_empty() {
        store.push_activity(
            format!("Control {clause} Updated"),
            changed_summary.join(", "),
            actor,
        );
    }

    if let Err(e) = store.save() {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    Json(store.state.clone()).into_response()
}

async fn upload_control_evidence_handler(
    State(state): State<AppState>,
    Path(clause): Path<String>,
    mut multipart: Multipart,
) -> Response {
    let mut submitted_by = "Stakeholder".to_string();
    let mut submitted_department = "IT & Engineering".to_string();
    let mut uploaded: Vec<(String, Vec<u8>)> = Vec::new();

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "submitted_by" {
            if let Ok(val) = field.text().await {
                if !val.trim().is_empty() {
                    submitted_by = val.trim().to_string();
                }
            }
        } else if name == "submitted_department" {
            if let Ok(val) = field.text().await {
                if !val.trim().is_empty() {
                    submitted_department = val.trim().to_string();
                }
            }
        } else if name == "file" {
            let filename = field.file_name().unwrap_or("evidence.dat").to_string();
            match field.bytes().await {
                Ok(b) => uploaded.push((filename, b.to_vec())),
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

    {
        let store = match state.store.lock() {
            Ok(s) => s,
            Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
        };
        if !store.state.items.iter().any(|i| i.iso_clause == clause) {
            return api_error(
                StatusCode::NOT_FOUND,
                format!("ISO 27001 control {clause} not found."),
            );
        }
    }

    let state_clone = state.clone();
    let clause_clone = clause.clone();
    let sub_by_clone = submitted_by.clone();
    let sub_dept_clone = submitted_department.clone();

    let created_res: Result<Vec<EvidenceAttachment>, String> =
        tokio::task::spawn_blocking(move || {
            let uploaded_at = format_utc_timestamp();
            let base_ms = epoch_millis();
            let mut attachments = Vec::with_capacity(uploaded.len());

            for (idx, (filename, bytes)) in uploaded.into_iter().enumerate() {
                let ev_id = format!("EV-{base_ms}-{idx}");
                {
                    let store = state_clone
                        .store
                        .lock()
                        .map_err(|_| "Store lock poisoned".to_string())?;
                    store.save_upload_bytes(&ev_id, &filename, &bytes)?;
                }

                let size_bytes = bytes.len() as u64;
                let (extracted_summary, alignment_confidence, alignment_feedback) =
                    match extract_evidence_content(&filename, &bytes) {
                        Ok(EvidenceContent::Text(text)) => {
                            let preview: String = text
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" ")
                                .chars()
                                .take(220)
                                .collect();
                            let summary = if preview.is_empty() {
                                "Empty text document.".to_string()
                            } else if text.chars().count() > 220 {
                                format!("{preview}...")
                            } else {
                                preview
                            };

                            let mut engine = state_clone
                                .engine
                                .lock()
                                .map_err(|_| "Analysis engine lock poisoned".to_string())?;
                            let (conf, feedback) =
                                engine.verify_evidence_for_clause(&clause_clone, &text)?;
                            (summary, Some(conf), feedback)
                        }
                        Ok(EvidenceContent::NonTextArtifact(note)) => (
                            note,
                            None,
                            format!(
                                "Artifact attached to Control {clause_clone} for auditor verification."
                            ),
                        ),
                        Err(ExtractError::UnsupportedFormat(msg))
                        | Err(ExtractError::ExtractionFailed(msg)) => (
                            format!("Attached artifact: {msg}"),
                            None,
                            format!(
                                "File attached to Control {clause_clone}; text extraction skipped."
                            ),
                        ),
                    };

                attachments.push(EvidenceAttachment {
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
                });
            }

            Ok(attachments)
        })
        .await
        .map_err(|e| format!("Evidence worker panicked: {e}"))
        .and_then(|r| r);

    let attachments = match created_res {
        Ok(a) => a,
        Err(err) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, err),
    };

    let count = attachments.len();
    let mut store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };

    if let Some(item) = store
        .state
        .items
        .iter_mut()
        .find(|i| i.iso_clause == clause)
    {
        for att in attachments {
            item.evidence_files.push(att);
        }
        if !item.is_verified_implemented() {
            item.status = Some("Pending Review".to_string());
        }
    }

    store.push_activity(
        format!("Evidence Submitted for Control {clause}"),
        format!("{count} file(s) uploaded by {submitted_by} ({submitted_department}) — pending auditor review."),
        submitted_by,
    );

    if let Err(e) = store.save() {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    Json(store.state.clone()).into_response()
}

async fn review_evidence_handler(
    State(state): State<AppState>,
    Path((clause, ev_id)): Path<(String, String)>,
    Json(req): Json<ReviewEvidenceRequest>,
) -> Response {
    let mut store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };

    let Some(idx) = store
        .state
        .items
        .iter()
        .position(|i| i.iso_clause == clause)
    else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("ISO 27001 control {clause} not found."),
        );
    };

    let ev_filename;
    {
        let item = &mut store.state.items[idx];
        let Some(att) = item.evidence_files.iter_mut().find(|e| e.id == ev_id) else {
            return api_error(StatusCode::NOT_FOUND, "Evidence artifact not found.");
        };

        ev_filename = att.filename.clone();
        att.review_status = req.review_status;
        att.reviewer_comment = req.reviewer_comment.clone();
        att.reviewed_by = Some(req.reviewer_name.clone());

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
    }

    store.push_activity(
        format!(
            "Evidence {} for Control {}",
            req.review_status.label(),
            clause
        ),
        format!("Artifact '{ev_filename}' reviewed by {}.", req.reviewer_name),
        req.reviewer_name,
    );

    if let Err(e) = store.save() {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    Json(store.state.clone()).into_response()
}

async fn delete_evidence_handler(
    State(state): State<AppState>,
    Path((clause, ev_id)): Path<(String, String)>,
) -> Response {
    let mut store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };

    let Some(idx) = store
        .state
        .items
        .iter()
        .position(|i| i.iso_clause == clause)
    else {
        return api_error(
            StatusCode::NOT_FOUND,
            format!("ISO 27001 control {clause} not found."),
        );
    };

    let removed_name: Option<String>;
    {
        let item = &mut store.state.items[idx];
        removed_name = item
            .evidence_files
            .iter()
            .find(|e| e.id == ev_id)
            .map(|e| e.filename.clone());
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
    }

    store.delete_upload_file(&ev_id);
    if let Some(name) = removed_name {
        store.push_activity(
            format!("Evidence Removed from Control {clause}"),
            format!("Deleted artifact '{name}'."),
            "Workspace User",
        );
    }

    if let Err(e) = store.save() {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }

    Json(store.state.clone()).into_response()
}

async fn delete_history_handler(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Response {
    let mut store = match state.store.lock() {
        Ok(s) => s,
        Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
    };
    store.state.history.retain(|h| h.id != id);
    if let Err(e) = store.save() {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    Json(store.state.clone()).into_response()
}

async fn download_evidence_handler(
    State(state): State<AppState>,
    Path(ev_id): Path<String>,
) -> Response {
    let found = {
        let store = match state.store.lock() {
            Ok(s) => s,
            Err(_) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, "Store lock poisoned"),
        };
        store.find_upload_file(&ev_id)
    };

    let Some((path, filename)) = found else {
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
    if let Ok(val) = HeaderValue::from_str(&disp) {
        resp.headers_mut().insert(header::CONTENT_DISPOSITION, val);
    }
    resp
}

async fn analyze_handler(State(state): State<AppState>, mut multipart: Multipart) -> Response {
    let mut extracted_parts: Vec<String> = Vec::new();
    let mut raw_text_parts: Vec<String> = Vec::new();
    let mut has_files = false;

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "file" {
            has_files = true;
            let filename = field.file_name().unwrap_or("upload.txt").to_string();
            let bytes = match field.bytes().await {
                Ok(b) => b,
                Err(e) => {
                    tracing::error!("Failed reading uploaded file bytes: {e}");
                    return api_error(StatusCode::BAD_REQUEST, "Failed to read uploaded file.");
                }
            };

            match extract_text_from_bytes(&filename, &bytes) {
                Ok(text) => {
                    if !text.trim().is_empty() {
                        extracted_parts.push(text);
                    }
                }
                Err(ExtractError::UnsupportedFormat(msg)) => {
                    return api_error(StatusCode::BAD_REQUEST, msg);
                }
                Err(ExtractError::ExtractionFailed(msg)) => {
                    tracing::error!("Extraction Error: {msg}");
                    return api_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "The Analysis Engine failed to extract text from the provided document.",
                    );
                }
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
            "No valid policy content detected. Please provide text or a document file.",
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
    let result: Result<Vec<AnalysisMatch>, String> = tokio::task::spawn_blocking(move || {
        let mut engine = state
            .engine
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

fn find_dist_dir() -> Option<PathBuf> {
    if let Ok(env_dir) = std::env::var("AUDITSENSE_DIST_DIR") {
        let p = PathBuf::from(env_dir);
        if p.join("index.html").exists() {
            return Some(p);
        }
    }
    for candidate in ["crates/web/dist", "dist", "../web/dist"] {
        let p = PathBuf::from(candidate);
        if p.join("index.html").exists() {
            return Some(p);
        }
    }
    None
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    if std::env::args().any(|a| a == "--warmup") {
        tokio::task::spawn_blocking(SemanticEngine::initialize)
            .await
            .expect("Warmup task panicked")
            .expect("Failed to warm up SemanticEngine");
        tracing::info!("AuditSense SemanticEngine warmup complete.");
        return;
    }

    let store = WorkspaceStore::load_or_init().expect("Failed to initialize WorkspaceStore");
    let engine = tokio::task::spawn_blocking(SemanticEngine::initialize)
        .await
        .expect("Engine initialization task panicked")
        .expect("Failed to initialize SemanticEngine");

    let state = AppState {
        engine: Arc::new(Mutex::new(engine)),
        store: Arc::new(Mutex::new(store)),
    };

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let mut app = Router::new()
        .route("/api/health", get(health_handler))
        .route("/api/workspace", get(get_workspace_handler))
        .route("/api/workspace/analyze", post(analyze_workspace_handler))
        .route("/api/workspace/reset", post(reset_workspace_handler))
        .route("/api/controls/{clause}", put(update_control_handler))
        .route(
            "/api/controls/{clause}/evidence",
            post(upload_control_evidence_handler),
        )
        .route(
            "/api/controls/{clause}/evidence/{ev_id}/review",
            post(review_evidence_handler),
        )
        .route(
            "/api/controls/{clause}/evidence/{ev_id}",
            delete(delete_evidence_handler),
        )
        .route("/api/history/{id}", delete(delete_history_handler))
        .route("/api/evidence/download/{ev_id}", get(download_evidence_handler))
        .route("/analyze", post(analyze_handler))
        .route("/analyze-text", post(analyze_text_handler))
        .layer(DefaultBodyLimit::max(50 * 1024 * 1024))
        .layer(cors)
        .with_state(state);

    if let Some(dist_dir) = find_dist_dir() {
        tracing::info!("Serving Rust WASM frontend from {}", dist_dir.display());
        let index_html = dist_dir.join("index.html");
        let spa_service = ServeDir::new(&dist_dir).not_found_service(ServeFile::new(index_html));
        app = app.fallback_service(spa_service);
    } else {
        tracing::warn!("No built frontend dist/ found; serving API status at /");
        app = app.route("/", get(health_handler));
    }

    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port = std::env::var("PORT").unwrap_or_else(|_| "8000".to_string());
    let addr = format!("{host}:{port}");
    tracing::info!("AuditSense Rust server listening on http://{addr}");

    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("Failed to bind TCP listener");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("Server failed");
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("Shutdown signal received; draining AuditSense server.");
}

#[allow(dead_code)]
fn _ensure_workspace_type_used(_: WorkspaceState) {}
