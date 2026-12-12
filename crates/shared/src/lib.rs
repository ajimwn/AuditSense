use serde::{Deserialize, Serialize};

pub const RULES_JSON_EMBEDDED: &str = include_str!("../data/iso27001_rules.json");

#[derive(Debug, Clone, Deserialize)]
pub struct IsoKnowledgeBase {
    pub themes: Vec<IsoTheme>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IsoTheme {
    pub name: String,
    pub controls: Vec<IsoControl>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IsoControl {
    pub id: String,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub suggested_evidence: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UserRole {
    Auditor,
    Stakeholder,
}

impl UserRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auditor => "Auditor",
            Self::Stakeholder => "Stakeholder",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        if s.eq_ignore_ascii_case("Auditor") {
            Self::Auditor
        } else {
            Self::Stakeholder
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuthUserProfile {
    pub id: String,
    pub username: String,
    pub name: String,
    pub role: UserRole,
    pub department: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegisterRequest {
    pub username: String,
    pub display_name: String,
    pub password: String,
    pub role: UserRole,
    pub department: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSessionRequest {
    pub name: String,
    pub role: UserRole,
    pub department: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuthResponse {
    pub token: String,
    pub user: AuthUserProfile,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditLogEntry {
    pub id: i64,
    pub event_id: String,
    pub event_type: String,
    pub iso_clause: Option<String>,
    pub actor: String,
    pub actor_role: String,
    pub title: String,
    pub detail: String,
    pub previous_value: Option<String>,
    pub new_value: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EvidenceReviewStatus {
    PendingReview,
    Approved,
    Rejected,
}

impl EvidenceReviewStatus {
    pub fn label(&self) -> &'static str {
        match self {
            Self::PendingReview => "Pending Review",
            Self::Approved => "Approved",
            Self::Rejected => "Rejected",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidenceAttachment {
    pub id: String,
    pub filename: String,
    pub download_url: String,
    pub size_bytes: u64,
    pub submitted_by: String,
    pub submitted_department: String,
    pub uploaded_at: String,
    pub extracted_summary: String,
    pub alignment_confidence: Option<i32>,
    pub alignment_feedback: String,
    pub review_status: EvidenceReviewStatus,
    #[serde(default)]
    pub reviewer_comment: String,
    #[serde(default)]
    pub reviewed_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidenceVerifyResponse {
    pub filename: String,
    pub size_bytes: u64,
    pub extracted_summary: String,
    pub alignment_confidence: Option<i32>,
    pub alignment_feedback: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditItem {
    pub id: String,
    pub iso_clause: String,
    pub iso_title: String,
    pub theme: String,
    pub full_description: String,
    pub suggested_evidence: String,
    #[serde(default)]
    pub policy_covered: bool,
    pub policy_text: String,
    pub reasoning: String,
    pub confidence: i32,
    pub status: Option<String>,
    pub applicability: String,
    #[serde(default)]
    pub owner_department: String,
    #[serde(default)]
    pub assigned_owner: String,
    #[serde(default)]
    pub due_date: String,
    pub justification: String,
    #[serde(default)]
    pub auditor_notes: String,
    pub is_automated_match: bool,
    #[serde(default)]
    pub evidence_files: Vec<EvidenceAttachment>,
}

impl AuditItem {
    pub fn has_approved_evidence(&self) -> bool {
        self.evidence_files
            .iter()
            .any(|e| e.review_status == EvidenceReviewStatus::Approved)
    }

    pub fn has_pending_evidence(&self) -> bool {
        self.evidence_files
            .iter()
            .any(|e| e.review_status == EvidenceReviewStatus::PendingReview)
    }

    pub fn has_rejected_evidence(&self) -> bool {
        self.evidence_files
            .iter()
            .any(|e| e.review_status == EvidenceReviewStatus::Rejected)
    }

    pub fn is_verified_implemented(&self) -> bool {
        self.applicability == "Applicable"
            && self.status.as_deref() == Some("Implemented")
            && self.has_approved_evidence()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditHistoryItem {
    pub id: String,
    pub date_display: String,
    pub control_count: usize,
    pub policy_coverage_score: i32,
    pub verified_compliance_score: i32,
    pub matched_controls: usize,
    pub results: Vec<AuditItem>,
    pub original_text: String,
    #[serde(default)]
    pub uploaded_documents: Vec<String>,
    #[serde(default)]
    pub audited_by: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityEvent {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub actor: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceState {
    pub items: Vec<AuditItem>,
    pub history: Vec<AuditHistoryItem>,
    pub activity: Vec<ActivityEvent>,
}

impl Default for WorkspaceState {
    fn default() -> Self {
        Self {
            items: get_annex_a_2022(),
            history: Vec::new(),
            activity: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateControlRequest {
    pub status: Option<Option<String>>,
    pub applicability: Option<String>,
    pub owner_department: Option<String>,
    pub assigned_owner: Option<String>,
    pub due_date: Option<String>,
    pub justification: Option<String>,
    pub auditor_notes: Option<String>,
    pub actor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewEvidenceRequest {
    pub review_status: EvidenceReviewStatus,
    pub reviewer_comment: String,
    pub reviewer_name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnalysisMatch {
    #[serde(rename = "match")]
    pub matched_clause: String,
    pub theme: String,
    pub confidence: i32,
    pub description: String,
    pub reasoning: String,
    pub evidence: String,
    pub justification: String,
    #[serde(default)]
    pub suggested_evidence: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnalyzeTextRequest {
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiStatusResponse {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnalyzeWorkspaceResponse {
    pub matched_count: usize,
    pub workspace: WorkspaceState,
}

pub fn default_department_for_theme(theme: &str) -> &'static str {
    match theme {
        "Organizational" => "Governance & Compliance",
        "People" => "HR & People Ops",
        "Physical" => "Facilities & Physical Security",
        "Technological" => "IT & Engineering",
        _ => "Information Security",
    }
}

/// Verified Compliance %: ONLY counts Applicable controls that are marked Implemented
/// AND backed by at least one Auditor-Approved evidence artifact.
pub fn calculate_verified_compliance_score(items: &[AuditItem]) -> i32 {
    let applicable: Vec<&AuditItem> = items
        .iter()
        .filter(|i| i.applicability == "Applicable")
        .collect();
    if applicable.is_empty() {
        return 0;
    }
    let verified = applicable
        .iter()
        .filter(|i| i.is_verified_implemented())
        .count();
    ((verified as f64 / applicable.len() as f64) * 100.0).round() as i32
}

/// Policy Coverage %: counts Applicable controls covered by policy documentation.
pub fn calculate_policy_coverage_score(items: &[AuditItem]) -> i32 {
    let applicable: Vec<&AuditItem> = items
        .iter()
        .filter(|i| i.applicability == "Applicable")
        .collect();
    if applicable.is_empty() {
        return 0;
    }
    let covered = applicable
        .iter()
        .filter(|i| i.policy_covered || i.is_verified_implemented())
        .count();
    ((covered as f64 / applicable.len() as f64) * 100.0).round() as i32
}

/// Applies AI policy mapping results WITHOUT falsely marking controls as Implemented.
/// Preserves existing uploaded evidence, owner assignments, and auditor sign-offs.
pub fn apply_analysis_results(
    mut full_list: Vec<AuditItem>,
    results: Vec<AnalysisMatch>,
) -> Vec<AuditItem> {
    for raw_item in results {
        if let Some(item) = full_list
            .iter_mut()
            .find(|item| item.iso_clause == raw_item.matched_clause)
        {
            item.policy_text = raw_item.evidence;
            item.reasoning = raw_item.reasoning;
            item.confidence = raw_item.confidence;
            item.is_automated_match = true;
            item.policy_covered = raw_item.confidence >= 55;
            if !raw_item.suggested_evidence.trim().is_empty() {
                item.suggested_evidence = raw_item.suggested_evidence;
            }
            if item.justification.trim().is_empty() {
                item.justification = raw_item.justification;
            }

            // Evidence-gated status: never auto-promote to Implemented without approved evidence.
            if !item.is_verified_implemented() && !item.has_pending_evidence() {
                item.status = Some(if raw_item.confidence >= 55 {
                    "Policy Covered".to_string()
                } else {
                    "Not Implemented".to_string()
                });
            }
        }
    }
    full_list
}

pub fn get_annex_a_2022() -> Vec<AuditItem> {
    let kb: IsoKnowledgeBase = serde_json::from_str(RULES_JSON_EMBEDDED)
        .expect("Embedded ISO 27001 rules JSON must be valid");
    let mut items = Vec::with_capacity(93);
    for theme in kb.themes {
        let default_dept = default_department_for_theme(&theme.name).to_string();
        for control in theme.controls {
            items.push(AuditItem {
                id: format!("ISO2022-{}", control.id),
                iso_clause: control.id,
                iso_title: control.title,
                theme: theme.name.clone(),
                full_description: control.description,
                suggested_evidence: control.suggested_evidence,
                policy_covered: false,
                policy_text: String::new(),
                reasoning: String::new(),
                confidence: 0,
                status: None,
                applicability: "Applicable".to_string(),
                owner_department: default_dept.clone(),
                assigned_owner: String::new(),
                due_date: String::new(),
                justification: String::new(),
                auditor_notes: String::new(),
                is_automated_match: false,
                evidence_files: Vec::new(),
            });
        }
    }
    items
}

pub fn export_audit_csv(items: &[AuditItem]) -> String {
    let mut out = String::from(
        "Clause,Control Title,Domain,Department,Assigned Owner,Due Date,Applicability,Policy Covered,AI Confidence (%),Audit Status,Approved Evidence Count,Evidence Files,Auditor Notes,Justification\n",
    );
    for item in items {
        let status = item.status.as_deref().unwrap_or("Unassessed");
        let pol = if item.policy_covered { "Yes" } else { "No" };
        let approved_cnt = item
            .evidence_files
            .iter()
            .filter(|e| e.review_status == EvidenceReviewStatus::Approved)
            .count();
        let files_str = item
            .evidence_files
            .iter()
            .map(|f| format!("{} [{}]", f.filename, f.review_status.label()))
            .collect::<Vec<_>>()
            .join("; ");
        let row = [
            csv_escape(&item.iso_clause),
            csv_escape(&item.iso_title),
            csv_escape(&item.theme),
            csv_escape(&item.owner_department),
            csv_escape(&item.assigned_owner),
            csv_escape(&item.due_date),
            csv_escape(&item.applicability),
            csv_escape(pol),
            item.confidence.to_string(),
            csv_escape(status),
            approved_cnt.to_string(),
            csv_escape(&files_str),
            csv_escape(&item.auditor_notes),
            csv_escape(&item.justification),
        ]
        .join(",");
        out.push_str(&row);
        out.push('\n');
    }
    out
}

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        let escaped = field.replace('"', "\"\"");
        format!("\"{escaped}\"")
    } else {
        field.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annex_a_2022_contains_93_controls_with_default_departments() {
        let items = get_annex_a_2022();
        assert_eq!(items.len(), 93);
        assert_eq!(items[0].owner_department, "Governance & Compliance");
        let people = items.iter().find(|i| i.iso_clause == "6.1").unwrap();
        assert_eq!(people.owner_department, "HR & People Ops");
        let phys = items.iter().find(|i| i.iso_clause == "7.1").unwrap();
        assert_eq!(phys.owner_department, "Facilities & Physical Security");
        let tech = items.iter().find(|i| i.iso_clause == "8.24").unwrap();
        assert_eq!(tech.owner_department, "IT & Engineering");
    }

    #[test]
    fn ai_analysis_never_marks_implemented_without_approved_evidence() {
        let full = get_annex_a_2022();
        let matches = vec![AnalysisMatch {
            matched_clause: "8.24".to_string(),
            theme: "Technological".to_string(),
            confidence: 95,
            description: "Use of cryptography".to_string(),
            reasoning: "high".to_string(),
            evidence: "AES-256 encryption policy".to_string(),
            justification: "auto".to_string(),
            suggested_evidence: String::new(),
        }];
        let updated = apply_analysis_results(full, matches);
        let c824 = updated.iter().find(|i| i.iso_clause == "8.24").unwrap();
        assert!(c824.policy_covered);
        assert_eq!(c824.status.as_deref(), Some("Policy Covered"));
        assert!(!c824.is_verified_implemented());
        assert_eq!(calculate_verified_compliance_score(&updated), 0);
        assert!(calculate_policy_coverage_score(&updated) > 0);
    }

    #[test]
    fn verified_compliance_requires_approved_evidence() {
        let mut items = vec![get_annex_a_2022().into_iter().next().unwrap()];
        items[0].status = Some("Implemented".to_string());
        assert_eq!(calculate_verified_compliance_score(&items), 0);

        items[0].evidence_files.push(EvidenceAttachment {
            id: "EV-1".to_string(),
            filename: "isp_signed.pdf".to_string(),
            download_url: "/api/evidence/download/EV-1".to_string(),
            size_bytes: 1024,
            submitted_by: "Sarah Chen".to_string(),
            submitted_department: "Governance & Compliance".to_string(),
            uploaded_at: "01/12/2026 18:00".to_string(),
            extracted_summary: "Signed ISP".to_string(),
            alignment_confidence: Some(90),
            alignment_feedback: "Strong".to_string(),
            review_status: EvidenceReviewStatus::Approved,
            reviewer_comment: "Verified".to_string(),
            reviewed_by: Some("John Auditor".to_string()),
        });
        assert_eq!(calculate_verified_compliance_score(&items), 100);
    }

    #[test]
    fn csv_export_escapes_commas_and_quotes() {
        let mut items = vec![get_annex_a_2022().into_iter().next().unwrap()];
        items[0].justification = "Policy \"ISP\", reviewed annually".to_string();
        let csv = export_audit_csv(&items);
        assert!(csv.contains("\"Policy \"\"ISP\"\", reviewed annually\""));
    }
}
