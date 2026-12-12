use crate::auth::hash_password;
use auditsense_shared::{
    get_annex_a_2022, ActivityEvent, AuditHistoryItem, AuditItem, AuditLogEntry, AuthUserProfile,
    EvidenceAttachment, EvidenceReviewStatus, UserRole, WorkspaceState,
};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn base_data_dir() -> PathBuf {
    match std::env::var("AUDITSENSE_DATA_DIR") {
        Ok(dir) if !dir.trim().is_empty() => PathBuf::from(dir),
        _ => PathBuf::from("data"),
    }
}

pub struct StoredUser {
    pub profile: AuthUserProfile,
    pub password_hash: String,
}

pub struct SqliteStore {
    conn: Connection,
    uploads_dir: PathBuf,
}

impl SqliteStore {
    pub fn load_or_init() -> Result<Self, String> {
        Self::load_or_init_at(&base_data_dir())
    }

    pub fn load_or_init_at(base_dir: &Path) -> Result<Self, String> {
        let uploads_dir = base_dir.join("uploads");
        fs::create_dir_all(&uploads_dir)
            .map_err(|e| format!("Failed creating uploads directory: {e}"))?;

        let db_path = base_dir.join("auditsense.db");
        let conn = Connection::open(&db_path)
            .map_err(|e| format!("Failed opening SQLite database ({}): {e}", db_path.display()))?;

        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )
        .map_err(|e| format!("Failed setting SQLite pragmas: {e}"))?;

        let store = Self { conn, uploads_dir };
        store.migrate_schema()?;
        store.seed_controls_if_empty()?;
        store.seed_default_users_if_empty()?;
        Ok(store)
    }

    fn migrate_schema(&self) -> Result<(), String> {
        self.conn
            .execute_batch(
                "
                CREATE TABLE IF NOT EXISTS users (
                    id TEXT PRIMARY KEY,
                    username TEXT UNIQUE NOT NULL,
                    display_name TEXT NOT NULL,
                    password_hash TEXT NOT NULL,
                    role TEXT NOT NULL,
                    department TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS controls (
                    iso_clause TEXT PRIMARY KEY,
                    id TEXT NOT NULL,
                    iso_title TEXT NOT NULL,
                    theme TEXT NOT NULL,
                    full_description TEXT NOT NULL,
                    suggested_evidence TEXT NOT NULL,
                    policy_covered INTEGER NOT NULL,
                    policy_text TEXT NOT NULL,
                    reasoning TEXT NOT NULL,
                    confidence INTEGER NOT NULL,
                    status TEXT,
                    applicability TEXT NOT NULL,
                    owner_department TEXT NOT NULL,
                    assigned_owner TEXT NOT NULL,
                    due_date TEXT NOT NULL,
                    justification TEXT NOT NULL,
                    auditor_notes TEXT NOT NULL,
                    is_automated_match INTEGER NOT NULL,
                    sort_order INTEGER NOT NULL,
                    updated_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS evidence_artifacts (
                    id TEXT PRIMARY KEY,
                    iso_clause TEXT NOT NULL REFERENCES controls(iso_clause) ON DELETE CASCADE,
                    filename TEXT NOT NULL,
                    stored_path TEXT NOT NULL,
                    mime_type TEXT NOT NULL,
                    size_bytes INTEGER NOT NULL,
                    submitted_by TEXT NOT NULL,
                    submitted_department TEXT NOT NULL,
                    uploaded_at TEXT NOT NULL,
                    extracted_summary TEXT NOT NULL,
                    alignment_confidence INTEGER,
                    alignment_feedback TEXT NOT NULL,
                    review_status TEXT NOT NULL,
                    reviewer_comment TEXT NOT NULL,
                    reviewed_by TEXT
                );

                CREATE TABLE IF NOT EXISTS audit_sessions (
                    id TEXT PRIMARY KEY,
                    date_display TEXT NOT NULL,
                    control_count INTEGER NOT NULL,
                    policy_coverage_score INTEGER NOT NULL,
                    verified_compliance_score INTEGER NOT NULL,
                    matched_controls INTEGER NOT NULL,
                    original_text TEXT NOT NULL,
                    document_filenames_json TEXT NOT NULL,
                    results_json TEXT NOT NULL,
                    audited_by TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );

                CREATE TABLE IF NOT EXISTS audit_logs (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    event_id TEXT NOT NULL,
                    event_type TEXT NOT NULL,
                    iso_clause TEXT,
                    actor TEXT NOT NULL,
                    actor_role TEXT NOT NULL,
                    title TEXT NOT NULL,
                    detail TEXT NOT NULL,
                    previous_value TEXT,
                    new_value TEXT,
                    created_at TEXT NOT NULL
                );

                CREATE TRIGGER IF NOT EXISTS prevent_audit_logs_update
                BEFORE UPDATE ON audit_logs
                BEGIN
                    SELECT RAISE(ABORT, 'audit_logs is append-only');
                END;

                CREATE TRIGGER IF NOT EXISTS prevent_audit_logs_delete
                BEFORE DELETE ON audit_logs
                BEGIN
                    SELECT RAISE(ABORT, 'audit_logs is append-only');
                END;
                ",
            )
            .map_err(|e| format!("Failed migrating SQLite schema: {e}"))?;
        Ok(())
    }

    fn seed_controls_if_empty(&self) -> Result<(), String> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM controls", [], |r| r.get(0))
            .map_err(|e| format!("Failed counting controls: {e}"))?;
        if count == 93 {
            return Ok(());
        }

        let items = get_annex_a_2022();
        self.conn
            .execute("DELETE FROM controls", [])
            .map_err(|e| format!("Failed clearing incomplete controls: {e}"))?;
        self.insert_controls_batch(&items)?;
        Ok(())
    }

    fn insert_controls_batch(&self, items: &[AuditItem]) -> Result<(), String> {
        let now = format_utc_timestamp();
        let mut stmt = self
            .conn
            .prepare(
                "INSERT INTO controls (
                    iso_clause, id, iso_title, theme, full_description, suggested_evidence,
                    policy_covered, policy_text, reasoning, confidence, status, applicability,
                    owner_department, assigned_owner, due_date, justification, auditor_notes,
                    is_automated_match, sort_order, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
            )
            .map_err(|e| format!("Failed preparing control insert: {e}"))?;

        for (idx, item) in items.iter().enumerate() {
            stmt.execute(params![
                item.iso_clause,
                item.id,
                item.iso_title,
                item.theme,
                item.full_description,
                item.suggested_evidence,
                item.policy_covered as i32,
                item.policy_text,
                item.reasoning,
                item.confidence,
                item.status,
                item.applicability,
                item.owner_department,
                item.assigned_owner,
                item.due_date,
                item.justification,
                item.auditor_notes,
                item.is_automated_match as i32,
                idx as i64,
                now,
            ])
            .map_err(|e| format!("Failed inserting control {}: {e}", item.iso_clause))?;
        }
        Ok(())
    }

    fn seed_default_users_if_empty(&self) -> Result<(), String> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
            .map_err(|e| format!("Failed counting users: {e}"))?;
        if count > 0 {
            return Ok(());
        }

        let defaults = [
            (
                "USR-AUDITOR-1",
                "auditor",
                "John Auditor",
                UserRole::Auditor,
                "Internal Audit",
                "AuditSense2026!",
            ),
            (
                "USR-STAKEHOLDER-1",
                "stakeholder",
                "Sarah Chen",
                UserRole::Stakeholder,
                "IT & Engineering",
                "AuditSense2026!",
            ),
            (
                "USR-STAKEHOLDER-2",
                "hr_owner",
                "Alex Tan",
                UserRole::Stakeholder,
                "HR & People Ops",
                "AuditSense2026!",
            ),
        ];

        for (id, username, display_name, role, dept, raw_pw) in defaults {
            let pw_hash = hash_password(raw_pw)?;
            self.conn
                .execute(
                    "INSERT INTO users (id, username, display_name, password_hash, role, department, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        id,
                        username,
                        display_name,
                        pw_hash,
                        role.as_str(),
                        dept,
                        format_utc_timestamp()
                    ],
                )
                .map_err(|e| format!("Failed seeding default user {username}: {e}"))?;
        }
        Ok(())
    }

    pub fn find_user_by_username(&self, username: &str) -> Result<Option<StoredUser>, String> {
        let clean = username.trim().to_ascii_lowercase();
        let row = self
            .conn
            .query_row(
                "SELECT id, username, display_name, password_hash, role, department FROM users WHERE LOWER(username) = ?1",
                params![clean],
                |r| {
                    let role_str: String = r.get(4)?;
                    Ok(StoredUser {
                        profile: AuthUserProfile {
                            id: r.get(0)?,
                            username: r.get(1)?,
                            name: r.get(2)?,
                            role: UserRole::from_str_lossy(&role_str),
                            department: r.get(5)?,
                        },
                        password_hash: r.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(|e| format!("SQLite user lookup error: {e}"))?;
        Ok(row)
    }

    pub fn create_user(
        &self,
        username: &str,
        display_name: &str,
        password: &str,
        role: UserRole,
        department: &str,
    ) -> Result<AuthUserProfile, String> {
        let clean_username = username.trim().to_ascii_lowercase();
        if clean_username.len() < 3
            || !clean_username
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
        {
            return Err("Username must be at least 3 characters (letters, numbers, _, ., -)."
                .to_string());
        }
        if display_name.trim().is_empty() {
            return Err("Display name is required.".to_string());
        }
        if self.find_user_by_username(&clean_username)?.is_some() {
            return Err(format!("Username '{clean_username}' already exists."));
        }

        let pw_hash = hash_password(password)?;
        let id = format!("USR-{}", epoch_millis());
        let dept = if department.trim().is_empty() {
            "IT & Engineering"
        } else {
            department.trim()
        };

        self.conn
            .execute(
                "INSERT INTO users (id, username, display_name, password_hash, role, department, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    id,
                    clean_username,
                    display_name.trim(),
                    pw_hash,
                    role.as_str(),
                    dept,
                    format_utc_timestamp()
                ],
            )
            .map_err(|e| format!("Failed creating user in SQLite: {e}"))?;

        Ok(AuthUserProfile {
            id,
            username: clean_username,
            name: display_name.trim().to_string(),
            role,
            department: dept.to_string(),
        })
    }

    pub fn ensure_workspace_user(
        &self,
        name: &str,
        role: UserRole,
        department: &str,
    ) -> Result<AuthUserProfile, String> {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            return Err("Staff name is required.".to_string());
        }
        let dept = if department.trim().is_empty() {
            if role == UserRole::Auditor {
                "Internal Audit"
            } else {
                "IT & Engineering"
            }
        } else {
            department.trim()
        };

        let slug: String = clean_name
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let username = format!(
            "ws_{}_{}",
            slug.trim_matches('_'),
            role.as_str().to_ascii_lowercase()
        );

        if let Some(existing) = self.find_user_by_username(&username)? {
            self.conn
                .execute(
                    "UPDATE users SET display_name = ?2, department = ?3 WHERE id = ?1",
                    params![existing.profile.id, clean_name, dept],
                )
                .map_err(|e| format!("Failed updating workspace user: {e}"))?;
            return Ok(AuthUserProfile {
                id: existing.profile.id,
                username: existing.profile.username,
                name: clean_name.to_string(),
                role,
                department: dept.to_string(),
            });
        }

        let random_secret = format!("LocalWs_{}_{}", epoch_millis(), username);
        let pw_hash = hash_password(&random_secret)?;
        let id = format!("USR-{}", epoch_millis());
        self.conn
            .execute(
                "INSERT INTO users (id, username, display_name, password_hash, role, department, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    id,
                    username,
                    clean_name,
                    pw_hash,
                    role.as_str(),
                    dept,
                    format_utc_timestamp()
                ],
            )
            .map_err(|e| format!("Failed creating workspace user in SQLite: {e}"))?;

        Ok(AuthUserProfile {
            id,
            username,
            name: clean_name.to_string(),
            role,
            department: dept.to_string(),
        })
    }

    pub fn load_workspace_state(&self) -> Result<WorkspaceState, String> {
        let mut evidence_by_clause: HashMap<String, Vec<EvidenceAttachment>> = HashMap::new();
        {
            let mut ev_stmt = self
                .conn
                .prepare(
                    "SELECT id, iso_clause, filename, size_bytes, submitted_by, submitted_department,
                            uploaded_at, extracted_summary, alignment_confidence, alignment_feedback,
                            review_status, reviewer_comment, reviewed_by
                     FROM evidence_artifacts
                     ORDER BY rowid ASC",
                )
                .map_err(|e| format!("Failed querying evidence artifacts: {e}"))?;
            let ev_rows = ev_stmt
                .query_map([], |r| {
                    let ev_id: String = r.get(0)?;
                    let iso_clause: String = r.get(1)?;
                    let status_str: String = r.get(10)?;
                    let review_status = match status_str.as_str() {
                        "Approved" => EvidenceReviewStatus::Approved,
                        "Rejected" => EvidenceReviewStatus::Rejected,
                        _ => EvidenceReviewStatus::PendingReview,
                    };
                    let size_i64: i64 = r.get(3)?;
                    let att = EvidenceAttachment {
                        id: ev_id.clone(),
                        filename: r.get(2)?,
                        download_url: format!("/api/evidence/download/{ev_id}"),
                        size_bytes: size_i64.max(0) as u64,
                        submitted_by: r.get(4)?,
                        submitted_department: r.get(5)?,
                        uploaded_at: r.get(6)?,
                        extracted_summary: r.get(7)?,
                        alignment_confidence: r.get(8)?,
                        alignment_feedback: r.get(9)?,
                        review_status,
                        reviewer_comment: r.get(11)?,
                        reviewed_by: r.get(12)?,
                    };
                    Ok((iso_clause, att))
                })
                .map_err(|e| format!("Failed iterating evidence artifacts: {e}"))?;

            for row in ev_rows {
                let (clause, att) = row.map_err(|e| format!("Evidence row error: {e}"))?;
                evidence_by_clause.entry(clause).or_default().push(att);
            }
        }

        let mut items = Vec::with_capacity(93);
        {
            let mut ctrl_stmt = self
                .conn
                .prepare(
                    "SELECT id, iso_clause, iso_title, theme, full_description, suggested_evidence,
                            policy_covered, policy_text, reasoning, confidence, status, applicability,
                            owner_department, assigned_owner, due_date, justification, auditor_notes,
                            is_automated_match
                     FROM controls
                     ORDER BY sort_order ASC",
                )
                .map_err(|e| format!("Failed querying controls: {e}"))?;

            let ctrl_rows = ctrl_stmt
                .query_map([], |r| {
                    let iso_clause: String = r.get(1)?;
                    let policy_covered_i: i32 = r.get(6)?;
                    let is_auto_i: i32 = r.get(17)?;
                    Ok(AuditItem {
                        id: r.get(0)?,
                        iso_clause: iso_clause.clone(),
                        iso_title: r.get(2)?,
                        theme: r.get(3)?,
                        full_description: r.get(4)?,
                        suggested_evidence: r.get(5)?,
                        policy_covered: policy_covered_i != 0,
                        policy_text: r.get(7)?,
                        reasoning: r.get(8)?,
                        confidence: r.get(9)?,
                        status: r.get(10)?,
                        applicability: r.get(11)?,
                        owner_department: r.get(12)?,
                        assigned_owner: r.get(13)?,
                        due_date: r.get(14)?,
                        justification: r.get(15)?,
                        auditor_notes: r.get(16)?,
                        is_automated_match: is_auto_i != 0,
                        evidence_files: Vec::new(),
                    })
                })
                .map_err(|e| format!("Failed iterating controls: {e}"))?;

            for row in ctrl_rows {
                let mut item = row.map_err(|e| format!("Control row error: {e}"))?;
                if let Some(files) = evidence_by_clause.remove(&item.iso_clause) {
                    item.evidence_files = files;
                }
                items.push(item);
            }
        }

        let mut history = Vec::new();
        {
            let mut hist_stmt = self
                .conn
                .prepare(
                    "SELECT id, date_display, control_count, policy_coverage_score, verified_compliance_score,
                            matched_controls, original_text, document_filenames_json, results_json, audited_by
                     FROM audit_sessions
                     ORDER BY rowid DESC",
                )
                .map_err(|e| format!("Failed querying audit_sessions: {e}"))?;

            let hist_rows = hist_stmt
                .query_map([], |r| {
                    let control_count_i: i64 = r.get(2)?;
                    let matched_i: i64 = r.get(5)?;
                    let docs_json: String = r.get(7)?;
                    let results_json: String = r.get(8)?;
                    let uploaded_documents: Vec<String> =
                        serde_json::from_str(&docs_json).unwrap_or_default();
                    let results: Vec<AuditItem> =
                        serde_json::from_str(&results_json).unwrap_or_default();
                    Ok(AuditHistoryItem {
                        id: r.get(0)?,
                        date_display: r.get(1)?,
                        control_count: control_count_i.max(0) as usize,
                        policy_coverage_score: r.get(3)?,
                        verified_compliance_score: r.get(4)?,
                        matched_controls: matched_i.max(0) as usize,
                        results,
                        original_text: r.get(6)?,
                        uploaded_documents,
                        audited_by: r.get(9)?,
                    })
                })
                .map_err(|e| format!("Failed iterating audit_sessions: {e}"))?;

            for row in hist_rows {
                history.push(row.map_err(|e| format!("Audit session row error: {e}"))?);
            }
        }

        let activity = self
            .list_audit_logs(30)?
            .into_iter()
            .map(|l| ActivityEvent {
                id: l.event_id,
                title: l.title,
                detail: l.detail,
                actor: l.actor,
                timestamp: l.created_at,
            })
            .collect();

        Ok(WorkspaceState {
            items,
            history,
            activity,
        })
    }

    pub fn update_control(&self, item: &AuditItem) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE controls
                 SET policy_covered = ?2,
                     policy_text = ?3,
                     reasoning = ?4,
                     confidence = ?5,
                     status = ?6,
                     applicability = ?7,
                     owner_department = ?8,
                     assigned_owner = ?9,
                     due_date = ?10,
                     justification = ?11,
                     auditor_notes = ?12,
                     is_automated_match = ?13,
                     suggested_evidence = ?14,
                     updated_at = ?15
                 WHERE iso_clause = ?1",
                params![
                    item.iso_clause,
                    item.policy_covered as i32,
                    item.policy_text,
                    item.reasoning,
                    item.confidence,
                    item.status,
                    item.applicability,
                    item.owner_department,
                    item.assigned_owner,
                    item.due_date,
                    item.justification,
                    item.auditor_notes,
                    item.is_automated_match as i32,
                    item.suggested_evidence,
                    format_utc_timestamp(),
                ],
            )
            .map_err(|e| format!("Failed updating control {}: {e}", item.iso_clause))?;
        Ok(())
    }

    pub fn replace_all_controls(&self, items: &[AuditItem]) -> Result<(), String> {
        for item in items {
            self.update_control(item)?;
        }
        Ok(())
    }

    pub fn reset_controls_to_baseline(&self) -> Result<(), String> {
        let paths: Vec<String> = {
            let mut stmt = self
                .conn
                .prepare("SELECT stored_path FROM evidence_artifacts")
                .map_err(|e| format!("Failed listing stored files: {e}"))?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| format!("Failed iterating stored files: {e}"))?;
            rows.filter_map(Result::ok).collect()
        };
        for p in paths {
            let _ = fs::remove_file(p);
        }

        self.conn
            .execute("DELETE FROM evidence_artifacts", [])
            .map_err(|e| format!("Failed clearing evidence artifacts: {e}"))?;
        let baseline = get_annex_a_2022();
        self.replace_all_controls(&baseline)?;
        Ok(())
    }

    pub fn save_upload_bytes(
        &self,
        ev_id: &str,
        filename: &str,
        bytes: &[u8],
    ) -> Result<PathBuf, String> {
        let safe_name = sanitize_filename(filename);
        let dest = self.uploads_dir.join(format!("{ev_id}_{safe_name}"));
        fs::write(&dest, bytes).map_err(|e| format!("Failed saving uploaded evidence file: {e}"))?;
        Ok(dest)
    }

    pub fn insert_evidence(
        &self,
        iso_clause: &str,
        att: &EvidenceAttachment,
        stored_path: &Path,
        mime_type: &str,
    ) -> Result<(), String> {
        let review_str = match att.review_status {
            EvidenceReviewStatus::Approved => "Approved",
            EvidenceReviewStatus::Rejected => "Rejected",
            EvidenceReviewStatus::PendingReview => "PendingReview",
        };
        self.conn
            .execute(
                "INSERT INTO evidence_artifacts (
                    id, iso_clause, filename, stored_path, mime_type, size_bytes,
                    submitted_by, submitted_department, uploaded_at, extracted_summary,
                    alignment_confidence, alignment_feedback, review_status,
                    reviewer_comment, reviewed_by
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                params![
                    att.id,
                    iso_clause,
                    att.filename,
                    stored_path.to_string_lossy().as_ref(),
                    mime_type,
                    att.size_bytes as i64,
                    att.submitted_by,
                    att.submitted_department,
                    att.uploaded_at,
                    att.extracted_summary,
                    att.alignment_confidence,
                    att.alignment_feedback,
                    review_str,
                    att.reviewer_comment,
                    att.reviewed_by,
                ],
            )
            .map_err(|e| format!("Failed inserting evidence {}: {e}", att.id))?;
        Ok(())
    }

    pub fn update_evidence_review(
        &self,
        ev_id: &str,
        status: EvidenceReviewStatus,
        reviewer_comment: &str,
        reviewer_name: &str,
    ) -> Result<(), String> {
        let status_str = match status {
            EvidenceReviewStatus::Approved => "Approved",
            EvidenceReviewStatus::Rejected => "Rejected",
            EvidenceReviewStatus::PendingReview => "PendingReview",
        };
        self.conn
            .execute(
                "UPDATE evidence_artifacts
                 SET review_status = ?2, reviewer_comment = ?3, reviewed_by = ?4
                 WHERE id = ?1",
                params![ev_id, status_str, reviewer_comment, reviewer_name],
            )
            .map_err(|e| format!("Failed updating evidence review {ev_id}: {e}"))?;
        Ok(())
    }

    pub fn delete_evidence(&self, ev_id: &str) -> Result<(), String> {
        if let Some((path, _, _)) = self.find_evidence_file(ev_id) {
            let _ = fs::remove_file(path);
        }
        self.conn
            .execute("DELETE FROM evidence_artifacts WHERE id = ?1", params![ev_id])
            .map_err(|e| format!("Failed deleting evidence {ev_id}: {e}"))?;
        Ok(())
    }

    pub fn find_evidence_file(&self, ev_id: &str) -> Option<(PathBuf, String, String)> {
        self.conn
            .query_row(
                "SELECT stored_path, filename, mime_type FROM evidence_artifacts WHERE id = ?1",
                params![ev_id],
                |r| {
                    let path_str: String = r.get(0)?;
                    let filename: String = r.get(1)?;
                    let mime: String = r.get(2)?;
                    Ok((PathBuf::from(path_str), filename, mime))
                },
            )
            .optional()
            .ok()
            .flatten()
    }

    pub fn insert_audit_session(&self, item: &AuditHistoryItem) -> Result<(), String> {
        let docs_json = serde_json::to_string(&item.uploaded_documents)
            .map_err(|e| format!("Failed serializing document list: {e}"))?;
        let results_json = serde_json::to_string(&item.results)
            .map_err(|e| format!("Failed serializing audit results: {e}"))?;
        self.conn
            .execute(
                "INSERT INTO audit_sessions (
                    id, date_display, control_count, policy_coverage_score,
                    verified_compliance_score, matched_controls, original_text,
                    document_filenames_json, results_json, audited_by, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    item.id,
                    item.date_display,
                    item.control_count as i64,
                    item.policy_coverage_score,
                    item.verified_compliance_score,
                    item.matched_controls as i64,
                    item.original_text,
                    docs_json,
                    results_json,
                    item.audited_by,
                    format_utc_timestamp(),
                ],
            )
            .map_err(|e| format!("Failed inserting audit session {}: {e}", item.id))?;
        Ok(())
    }

    pub fn delete_audit_session(&self, id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM audit_sessions WHERE id = ?1", params![id])
            .map_err(|e| format!("Failed deleting audit session {id}: {e}"))?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn append_audit_log(
        &self,
        event_type: &str,
        iso_clause: Option<&str>,
        actor: &str,
        actor_role: &str,
        title: impl Into<String>,
        detail: impl Into<String>,
        previous_value: Option<&str>,
        new_value: Option<&str>,
    ) -> Result<(), String> {
        let event_id = format!("LOG-{}", epoch_millis());
        let created_at = format_utc_timestamp();
        self.conn
            .execute(
                "INSERT INTO audit_logs (
                    event_id, event_type, iso_clause, actor, actor_role,
                    title, detail, previous_value, new_value, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    event_id,
                    event_type,
                    iso_clause,
                    actor,
                    actor_role,
                    title.into(),
                    detail.into(),
                    previous_value,
                    new_value,
                    created_at,
                ],
            )
            .map_err(|e| format!("Failed appending audit log: {e}"))?;
        Ok(())
    }

    pub fn list_audit_logs(&self, limit: usize) -> Result<Vec<AuditLogEntry>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, event_id, event_type, iso_clause, actor, actor_role,
                        title, detail, previous_value, new_value, created_at
                 FROM audit_logs
                 ORDER BY id DESC
                 LIMIT ?1",
            )
            .map_err(|e| format!("Failed querying audit_logs: {e}"))?;

        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok(AuditLogEntry {
                    id: r.get(0)?,
                    event_id: r.get(1)?,
                    event_type: r.get(2)?,
                    iso_clause: r.get(3)?,
                    actor: r.get(4)?,
                    actor_role: r.get(5)?,
                    title: r.get(6)?,
                    detail: r.get(7)?,
                    previous_value: r.get(8)?,
                    new_value: r.get(9)?,
                    created_at: r.get(10)?,
                })
            })
            .map_err(|e| format!("Failed iterating audit_logs: {e}"))?;

        let mut logs = Vec::new();
        for row in rows {
            logs.push(row.map_err(|e| format!("Audit log row error: {e}"))?);
        }
        Ok(logs)
    }

    #[cfg(test)]
    pub fn raw_connection(&self) -> &Connection {
        &self.conn
    }
}

pub fn sanitize_filename(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("evidence.bin");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "evidence.bin".to_string()
    } else {
        cleaned
    }
}

pub fn epoch_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

pub fn format_utc_date() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{d:02}/{m:02}/{y:04}")
}

pub fn format_utc_timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let (y, m, d) = civil_from_days(days);
    format!("{d:02}/{m:02}/{y:04} {hour:02}:{min:02} UTC")
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::verify_password;

    #[test]
    fn sqlite_store_seeds_controls_users_and_enforces_append_only_logs() {
        let dir = std::env::temp_dir().join(format!("auditsense_sqlite_test_{}", epoch_millis()));
        let store = SqliteStore::load_or_init_at(&dir).unwrap();

        let ws = store.load_workspace_state().unwrap();
        assert_eq!(ws.items.len(), 93);

        let auditor = store.find_user_by_username("auditor").unwrap().unwrap();
        assert_eq!(auditor.profile.role, UserRole::Auditor);
        assert!(verify_password("AuditSense2026!", &auditor.password_hash));

        store
            .append_audit_log(
                "HITL_OVERRIDE",
                Some("5.1"),
                "John Auditor",
                "Auditor",
                "Manual SoA update",
                "Updated justification",
                Some("old"),
                Some("new"),
            )
            .unwrap();

        let logs = store.list_audit_logs(10).unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].iso_clause.as_deref(), Some("5.1"));

        // Verify SQLite triggers block UPDATE and DELETE on append-only audit_logs
        assert!(store
            .raw_connection()
            .execute("UPDATE audit_logs SET detail = 'tampered'", [])
            .is_err());
        assert!(store
            .raw_connection()
            .execute("DELETE FROM audit_logs", [])
            .is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
