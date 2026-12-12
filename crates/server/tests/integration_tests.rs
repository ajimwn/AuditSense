use auditsense_server::analyzer::SemanticEngine;
use auditsense_server::auth::{issue_token, load_or_create_jwt_secret};
use auditsense_server::security::{allowed_origins_from_env, RateLimiter};
use auditsense_server::store::{epoch_millis, SqliteStore};
use auditsense_server::{build_router, AppState};
use auditsense_shared::{
    AuditLogEntry, AuthResponse, AuthUserProfile, EvidenceReviewStatus, LoginRequest,
    ReviewEvidenceRequest, UpdateControlRequest, UserRole, WorkspaceSessionRequest,
    WorkspaceState,
};
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use http_body_util::BodyExt;
use std::fs;
use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tower::ServiceExt;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

fn temp_test_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("auditsense_{prefix}_{}", epoch_millis()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn setup_test_app(
    prefix: &str,
    engine: Option<Arc<Mutex<SemanticEngine>>>,
    rate_limit_max: usize,
) -> (PathBuf, String, axum::Router) {
    let dir = temp_test_dir(prefix);
    let jwt_secret = load_or_create_jwt_secret(&dir).unwrap();
    let store = SqliteStore::load_or_init_at(&dir).unwrap();
    let state = AppState {
        engine,
        store: Arc::new(Mutex::new(store)),
        jwt_secret: jwt_secret.clone(),
    };
    let router = build_router(
        state,
        allowed_origins_from_env(),
        RateLimiter::new(rate_limit_max, Duration::from_secs(60)),
        None,
    );
    (dir, jwt_secret, router)
}

async fn login_user(app: &axum::Router, username: &str, password: &str) -> AuthResponse {
    let body = serde_json::to_vec(&LoginRequest {
        username: username.to_string(),
        password: password.to_string(),
    })
    .unwrap();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.headers().contains_key(header::SET_COOKIE));
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

fn build_multipart_body(
    boundary: &str,
    field_name: &str,
    filename: &str,
    content_type: &str,
    file_bytes: &[u8],
) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"{field_name}\"; filename=\"{filename}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

fn build_minimal_docx(paragraph: &str) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buf);
        zip.start_file("word/document.xml", SimpleFileOptions::default())
            .unwrap();
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>{paragraph}</w:t></w:r></w:p></w:body></w:document>"#
        );
        zip.write_all(xml.as_bytes()).unwrap();
        zip.finish().unwrap();
    }
    buf.into_inner()
}

fn build_minimal_pdf(text: &str) -> Vec<u8> {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)");
    let stream_content = format!("BT /F1 12 Tf 72 720 Td ({escaped}) Tj ET");

    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");

    let obj1_off = pdf.len();
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    let obj2_off = pdf.len();
    pdf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");

    let obj3_off = pdf.len();
    pdf.extend_from_slice(
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>\nendobj\n",
    );

    let obj4_off = pdf.len();
    pdf.extend_from_slice(
        format!(
            "4 0 obj\n<< /Length {} >>\nstream\n{}\nendstream\nendobj\n",
            stream_content.len(),
            stream_content
        )
        .as_bytes(),
    );

    let obj5_off = pdf.len();
    pdf.extend_from_slice(
        b"5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
    );

    let xref_off = pdf.len();
    pdf.extend_from_slice(b"xref\n0 6\n");
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for off in [obj1_off, obj2_off, obj3_off, obj4_off, obj5_off] {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref_off}\n%%EOF\n").as_bytes(),
    );
    pdf
}

#[test]
fn test_extract_pdf_docx_txt_and_sanitization() {
    use auditsense_server::extract::validate_and_extract_document;

    let (txt, mime_txt) = validate_and_extract_document(
        "policy.txt",
        Some("text/plain"),
        b"All staff enable MFA.<script>alert(1)</script>",
    )
    .unwrap();
    assert_eq!(mime_txt, "text/plain");
    assert!(txt.contains("All staff enable MFA."));
    assert!(!txt.contains("<script>"));

    let docx_bytes = build_minimal_docx("AES-256 cryptography standard enforced.");
    let (docx_txt, mime_docx) = validate_and_extract_document(
        "crypto.docx",
        Some("application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
        &docx_bytes,
    )
    .unwrap();
    assert!(mime_docx.contains("wordprocessingml"));
    assert_eq!(docx_txt, "AES-256 cryptography standard enforced.");

    let pdf_bytes = build_minimal_pdf("Annual ISO 27001 security awareness training required.");
    let (pdf_txt, mime_pdf) =
        validate_and_extract_document("policy.pdf", Some("application/pdf"), &pdf_bytes).unwrap();
    assert_eq!(mime_pdf, "application/pdf");
    assert!(pdf_txt.contains("security awareness training"));
}

#[test]
fn test_sbert_all_minilm_cosine_mapping_real_model() {
    std::env::set_var("AUDITSENSE_EMBEDDING_MODEL", "all-minilm-l6-v2");
    let mut engine = SemanticEngine::initialize().expect("Local AllMiniLML6V2 must initialize");
    assert_eq!(engine.model_name(), "all-minilm-l6-v2");

    let policy = "\
        All employees and contractors must complete mandatory annual information security awareness training and phishing simulations.\n\
        Multi-factor authentication (MFA) and strong password complexity are enforced for all remote access and administrative logins.\n\
        Sensitive customer PII is encrypted at rest with AES-256 and in transit using TLS 1.3 with cryptographic key management.";

    let matches = engine.analyze_policy(policy).unwrap();
    assert!(
        !matches.is_empty(),
        "Expected local S-BERT engine to map ISO 27001 controls"
    );
    let clauses: Vec<&str> = matches.iter().map(|m| m.matched_clause.as_str()).collect();
    assert!(
        clauses.iter().any(|c| *c == "6.3" || *c == "8.5" || *c == "8.24"),
        "Expected at least one core control (6.3, 8.5, 8.24) in matches, got {clauses:?}"
    );
    for m in &matches {
        assert!(m.confidence >= 30 && m.confidence <= 98);
        assert!(!m.evidence.trim().is_empty());
    }
}

#[tokio::test]
async fn test_hitl_override_and_append_only_audit_log_persistence() {
    let (dir, _, app) = setup_test_app("hitl_sql", None, 20);
    let auth = login_user(&app, "auditor", "AuditSense2026!").await;
    assert_eq!(auth.user.role, UserRole::Auditor);

    let update_req = UpdateControlRequest {
        status: None,
        applicability: Some("Applicable".to_string()),
        owner_department: Some("Governance & Compliance".to_string()),
        assigned_owner: Some("Jane CISO".to_string()),
        due_date: Some("2026-12-31".to_string()),
        justification: Some("HITL auditor verified policy baseline.".to_string()),
        auditor_notes: Some("Attach signed annual management review minutes.".to_string()),
        actor: None,
    };

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/controls/5.1")
                .header(header::AUTHORIZATION, format!("Bearer {}", auth.token))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&update_req).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let reloaded = SqliteStore::load_or_init_at(&dir).unwrap();
    let ws = reloaded.load_workspace_state().unwrap();
    let c51 = ws.items.iter().find(|i| i.iso_clause == "5.1").unwrap();
    assert_eq!(c51.assigned_owner, "Jane CISO");
    assert_eq!(
        c51.auditor_notes,
        "Attach signed annual management review minutes."
    );

    let logs_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/api/audit-logs")
                .header(header::AUTHORIZATION, format!("Bearer {}", auth.token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(logs_resp.status(), StatusCode::OK);
    let logs_bytes = logs_resp.into_body().collect().await.unwrap().to_bytes();
    let logs: Vec<AuditLogEntry> = serde_json::from_slice(&logs_bytes).unwrap();
    assert!(logs
        .iter()
        .any(|l| l.event_type == "HITL_CONTROL_OVERRIDE" && l.iso_clause.as_deref() == Some("5.1")));

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_compliance_score_calculation_and_cookie_download_end_to_end() {
    let (dir, _, app) = setup_test_app("score_e2e", None, 20);
    let auditor = login_user(&app, "auditor", "AuditSense2026!").await;

    // Also test workspace session endpoint used transparently by api.rs
    let sess_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/session")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&WorkspaceSessionRequest {
                        name: "Sarah Chen".to_string(),
                        role: UserRole::Stakeholder,
                        department: "IT & Engineering".to_string(),
                    })
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sess_resp.status(), StatusCode::OK);
    assert!(sess_resp.headers().contains_key(header::SET_COOKIE));
    let sess_bytes = sess_resp.into_body().collect().await.unwrap().to_bytes();
    let stakeholder: AuthResponse = serde_json::from_slice(&sess_bytes).unwrap();

    // Auditor cannot mark Implemented without approved evidence
    let bad_imp = UpdateControlRequest {
        status: Some(Some("Implemented".to_string())),
        applicability: None,
        owner_department: None,
        assigned_owner: None,
        due_date: None,
        justification: None,
        auditor_notes: None,
        actor: None,
    };
    let bad_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/controls/5.1")
                .header(header::AUTHORIZATION, format!("Bearer {}", auditor.token))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&bad_imp).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);

    // Stakeholder uploads sanitized TXT evidence
    let boundary = "----AuditBoundaryTest123";
    let body = build_multipart_body(
        boundary,
        "file",
        "isp_signed_2026.txt",
        "text/plain",
        b"Signed Information Security Policy approved by Executive Management.",
    );
    let up_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/controls/5.1/evidence")
                .header(
                    header::AUTHORIZATION,
                    format!("Bearer {}", stakeholder.token),
                )
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(up_resp.status(), StatusCode::OK);
    let up_bytes = up_resp.into_body().collect().await.unwrap().to_bytes();
    let ws_pending: WorkspaceState = serde_json::from_slice(&up_bytes).unwrap();
    let ev_id = ws_pending
        .items
        .iter()
        .find(|i| i.iso_clause == "5.1")
        .unwrap()
        .evidence_files[0]
        .id
        .clone();
    assert_eq!(
        auditsense_shared::calculate_verified_compliance_score(&ws_pending.items),
        0
    );

    // Download via HttpOnly JWT cookie (matches browser <a href> download in untouched UI)
    let dl_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri(&format!("/api/evidence/download/{ev_id}"))
                .header(header::COOKIE, format!("auditsense_jwt={}", auditor.token))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dl_resp.status(), StatusCode::OK);

    // Auditor approves uploaded evidence -> score rises > 0%
    let rev_req = ReviewEvidenceRequest {
        review_status: EvidenceReviewStatus::Approved,
        reviewer_comment: "Verified executive signature.".to_string(),
        reviewer_name: "John Auditor".to_string(),
    };
    let rev_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(&format!("/api/controls/5.1/evidence/{ev_id}/review"))
                .header(header::AUTHORIZATION, format!("Bearer {}", auditor.token))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&rev_req).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rev_resp.status(), StatusCode::OK);
    let rev_bytes = rev_resp.into_body().collect().await.unwrap().to_bytes();
    let ws_approved: WorkspaceState = serde_json::from_slice(&rev_bytes).unwrap();
    let c51 = ws_approved.items.iter().find(|i| i.iso_clause == "5.1").unwrap();
    assert_eq!(c51.status.as_deref(), Some("Implemented"));
    assert!(auditsense_shared::calculate_verified_compliance_score(&ws_approved.items) >= 1);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_unauthorized_jwt_rejected() {
    let (dir, _, app) = setup_test_app("unauth_jwt", None, 20);

    let forged_token = issue_token(
        &AuthUserProfile {
            id: "USR-FAKE".to_string(),
            username: "attacker".to_string(),
            name: "Attacker".to_string(),
            role: UserRole::Auditor,
            department: "External".to_string(),
        },
        "completely-wrong-signing-secret-1234567890",
    )
    .unwrap();

    for (method, uri) in [
        (Method::GET, "/api/workspace"),
        (Method::GET, "/api/audit-logs"),
        (Method::POST, "/api/workspace/reset"),
        (Method::POST, "/api/workspace/analyze"),
        (Method::PUT, "/api/controls/5.1"),
        (Method::POST, "/api/controls/5.1/evidence"),
        (Method::GET, "/api/evidence/download/EV-1"),
        (Method::POST, "/analyze-text"),
    ] {
        let no_auth = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method.clone())
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            no_auth.status(),
            StatusCode::UNAUTHORIZED,
            "Expected 401 without JWT for {uri}"
        );

        let bad_auth = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header(header::AUTHORIZATION, format!("Bearer {forged_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            bad_auth.status(),
            StatusCode::UNAUTHORIZED,
            "Expected 401 for forged JWT on {uri}"
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_stakeholder_cannot_approve_evidence_or_reset() {
    let (dir, _, app) = setup_test_app("rbac", None, 20);
    let stakeholder = login_user(&app, "stakeholder", "AuditSense2026!").await;

    let reset_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/workspace/reset")
                .header(
                    header::AUTHORIZATION,
                    format!("Bearer {}", stakeholder.token),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reset_resp.status(), StatusCode::FORBIDDEN);

    let rev_req = ReviewEvidenceRequest {
        review_status: EvidenceReviewStatus::Approved,
        reviewer_comment: "Self approval attempt".to_string(),
        reviewer_name: "Sarah Chen".to_string(),
    };
    let rev_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/controls/5.1/evidence/EV-1/review")
                .header(
                    header::AUTHORIZATION,
                    format!("Bearer {}", stakeholder.token),
                )
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&rev_req).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rev_resp.status(), StatusCode::FORBIDDEN);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_malicious_and_invalid_uploads_rejected() {
    let (dir, _, app) = setup_test_app("upload_sec", None, 50);
    let stakeholder = login_user(&app, "stakeholder", "AuditSense2026!").await;

    let cases: Vec<(&str, &str, Vec<u8>, StatusCode)> = vec![
        (
            "malware.exe",
            "application/x-msdownload",
            b"MZ\x90\x00evil".to_vec(),
            StatusCode::BAD_REQUEST,
        ),
        (
            "xss.html",
            "text/html",
            b"<html><script>alert(1)</script></html>".to_vec(),
            StatusCode::BAD_REQUEST,
        ),
        (
            "spoofed.pdf",
            "application/pdf",
            b"NOT A REAL PDF FILE".to_vec(),
            StatusCode::BAD_REQUEST,
        ),
        (
            "spoofed.docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            b"CORRUPT_NOT_ZIP".to_vec(),
            StatusCode::BAD_REQUEST,
        ),
        (
            "binary_in_txt.txt",
            "text/plain",
            b"\x7fELF\x02\x01\x01\x00".to_vec(),
            StatusCode::BAD_REQUEST,
        ),
        (
            "too_big.txt",
            "text/plain",
            vec![b'A'; 10 * 1024 * 1024 + 512],
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
    ];

    for (idx, (filename, ct, payload, expected)) in cases.into_iter().enumerate() {
        let boundary = format!("----MaliciousBoundary{idx}");
        let body = build_multipart_body(&boundary, "file", filename, ct, &payload);
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/controls/5.1/evidence")
                    .header(
                        header::AUTHORIZATION,
                        format!("Bearer {}", stakeholder.token),
                    )
                    .header(
                        header::CONTENT_TYPE,
                        format!("multipart/form-data; boundary={boundary}"),
                    )
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            expected,
            "Unexpected status for malicious upload {filename}"
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_rate_limiter_triggers_429() {
    let (dir, _, app) = setup_test_app("ratelimit", None, 3);
    let auditor = login_user(&app, "auditor", "AuditSense2026!").await;

    for attempt in 1..=4 {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/analyze-text")
                    .header(header::AUTHORIZATION, format!("Bearer {}", auditor.token))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"text":"MFA is enabled."}"#))
                    .unwrap(),
            )
            .await
            .unwrap();

        if attempt <= 3 {
            assert_ne!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
        } else {
            assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
            assert!(resp.headers().contains_key(header::RETRY_AFTER));
        }
    }

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_strict_cors_headers() {
    let (dir, _, app) = setup_test_app("cors", None, 20);

    let allowed_preflight = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::OPTIONS)
                .uri("/api/health")
                .header(header::ORIGIN, "http://127.0.0.1:8080")
                .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        allowed_preflight
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|v| v.to_str().ok()),
        Some("http://127.0.0.1:8080")
    );

    let blocked_preflight = app
        .oneshot(
            Request::builder()
                .method(Method::OPTIONS)
                .uri("/api/health")
                .header(header::ORIGIN, "https://evil.example")
                .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(
        blocked_preflight
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none(),
        "Untrusted origin must not receive Access-Control-Allow-Origin"
    );

    let _ = fs::remove_dir_all(&dir);
}
