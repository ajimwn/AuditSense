use crate::api::trigger_csv_download;
use crate::components::donut_chart::{DonutChart, DonutSegment};
use crate::components::icons::{Icon, IconKind};
use crate::state::AppContext;
use auditsense_shared::{
    calculate_policy_coverage_score, calculate_verified_compliance_score, export_audit_csv,
    EvidenceReviewStatus, UserRole, WorkspaceState,
};
use leptos::prelude::*;

#[component]
pub fn DashboardScreen(
    workspace: RwSignal<WorkspaceState>,
    on_navigate: Callback<(usize, Option<String>)>,
) -> impl IntoView {
    let app_ctx = expect_context::<AppContext>();

    let count_status = move |status: &'static str| -> usize {
        workspace
            .get()
            .items
            .iter()
            .filter(|item| item.status.as_deref() == Some(status))
            .count()
    };

    let verified_count = move || -> usize {
        workspace
            .get()
            .items
            .iter()
            .filter(|i| i.is_verified_implemented())
            .count()
    };

    let pending_reviews_count = move || -> usize {
        workspace
            .get()
            .items
            .iter()
            .filter(|i| i.has_pending_evidence())
            .count()
    };

    let needs_evidence_count = move || -> usize {
        workspace
            .get()
            .items
            .iter()
            .filter(|i| i.status.as_deref() == Some("Policy Covered"))
            .count()
    };

    let verified_score = move || calculate_verified_compliance_score(&workspace.get().items);
    let policy_score = move || calculate_policy_coverage_score(&workspace.get().items);

    let total_approved_files = move || -> usize {
        workspace
            .get()
            .items
            .iter()
            .flat_map(|i| i.evidence_files.iter())
            .filter(|e| e.review_status == EvidenceReviewStatus::Approved)
            .count()
    };

    let domain_stats = move |domain: &'static str| -> (usize, usize, usize, usize) {
        let ws = workspace.get();
        let domain_items: Vec<_> = ws
            .items
            .iter()
            .filter(|i| i.theme == domain && i.applicability == "Applicable")
            .collect();
        let total = domain_items.len();
        let verified = domain_items
            .iter()
            .filter(|i| i.is_verified_implemented())
            .count();
        let covered = domain_items
            .iter()
            .filter(|i| i.policy_covered || i.is_verified_implemented())
            .count();
        let pct = if total == 0 {
            0
        } else {
            ((verified as f64 / total as f64) * 100.0).round() as usize
        };
        (verified, covered, total, pct)
    };

    let on_export_csv = move |_| {
        let csv = export_audit_csv(&workspace.get_untracked().items);
        trigger_csv_download("auditsense_iso27001_audit_report.csv", &csv);
    };

    view! {
        <div class="page-pad">
            <div class="dash-hero-banner">
                <div>
                    <div style="font-size:11px;font-weight:800;letter-spacing:1.5px;opacity:0.82;text-transform:uppercase;">
                        "Company Internal Audit & Stakeholder Evidence Portal"
                    </div>
                    <h1 class="font-manrope" style="margin-top:6px;font-size:24px;font-weight:800;">
                        "ISO/IEC 27001:2022 Evidence-Gated Readiness"
                    </h1>
                    <p style="margin-top:6px;font-size:13.5px;opacity:0.9;max-width:650px;line-height:1.5;">
                        "Policy documents only establish Policy Coverage. A control is marked Implemented only after a stakeholder submits operational evidence and an Internal Auditor approves it."
                    </p>
                </div>
                <div class="dash-hero-actions">
                    {move || if app_ctx.user.get().role == UserRole::Auditor {
                        view! {
                            <button
                                type="button"
                                class="btn-hero-white"
                                on:click=move |_| on_navigate.run((1, None))
                            >
                                <Icon kind=IconKind::AutoAwesome size=16 color="#00338D" />
                                <span>"Analyze Policy"</span>
                            </button>
                        }.into_any()
                    } else {
                        view! {
                            <button
                                type="button"
                                class="btn-hero-white"
                                on:click=move |_| on_navigate.run((2, Some("Policy Covered".to_string())))
                            >
                                <Icon kind=IconKind::UploadFile size=16 color="#00338D" />
                                <span>"Submit Evidence"</span>
                            </button>
                        }.into_any()
                    }}
                    <button
                        type="button"
                        class="btn-hero-glass"
                        on:click=move |_| on_navigate.run((2, None))
                    >
                        <Icon kind=IconKind::FactCheck size=16 color="#ffffff" />
                        <span>"Open Checklist"</span>
                    </button>
                    <button
                        type="button"
                        class="btn-hero-glass"
                        on:click=on_export_csv
                    >
                        <Icon kind=IconKind::Download size=16 color="#ffffff" />
                        <span>"Export CSV"</span>
                    </button>
                </div>
            </div>

            <div class="stat-grid">
                <div
                    class="stat-card clickable"
                    on:click=move |_| on_navigate.run((2, Some("Implemented".to_string())))
                >
                    <div class="stat-card-top">
                        <div class="stat-icon-box" style="background:#ECFDF5;">
                            <Icon kind=IconKind::VerifiedUser size=22 color="#059669" />
                        </div>
                        <Icon kind=IconKind::ArrowForward size=16 color="#94A3B8" />
                    </div>
                    <div>
                        <div class="stat-value" style="color:#059669;">{move || format!("{}%", verified_score())}</div>
                        <div class="stat-title">"Verified Compliance"</div>
                        <div class="stat-subtitle">
                            {move || format!("{} controls · {} approved artifacts", verified_count(), total_approved_files())}
                        </div>
                    </div>
                </div>

                <div
                    class="stat-card clickable"
                    on:click=move |_| on_navigate.run((2, Some("Policy Covered".to_string())))
                >
                    <div class="stat-card-top">
                        <div class="stat-icon-box" style="background:rgba(0,51,141,0.1);">
                            <Icon kind=IconKind::Insights size=22 color="#00338D" />
                        </div>
                        <Icon kind=IconKind::ArrowForward size=16 color="#94A3B8" />
                    </div>
                    <div>
                        <div class="stat-value">{move || format!("{}%", policy_score())}</div>
                        <div class="stat-title">"Policy Coverage"</div>
                        <div class="stat-subtitle">"Documented intent (AI-mapped)"</div>
                    </div>
                </div>

                <div
                    class="stat-card clickable"
                    on:click=move |_| on_navigate.run((2, Some("Pending Review".to_string())))
                >
                    <div class="stat-card-top">
                        <div class="stat-icon-box" style="background:#FFFBEB;">
                            <Icon kind=IconKind::HistoryToggle size=22 color="#D97706" />
                        </div>
                        <Icon kind=IconKind::ArrowForward size=16 color="#94A3B8" />
                    </div>
                    <div>
                        <div class="stat-value" style="color:#D97706;">{move || pending_reviews_count().to_string()}</div>
                        <div class="stat-title">"Pending Evidence Review"</div>
                        <div class="stat-subtitle">"Awaiting auditor sign-off"</div>
                    </div>
                </div>

                <div
                    class="stat-card clickable"
                    on:click=move |_| on_navigate.run((2, Some("Policy Covered".to_string())))
                >
                    <div class="stat-card-top">
                        <div class="stat-icon-box" style="background:#FEF2F2;">
                            <Icon kind=IconKind::UploadFile size=22 color="#DC2626" />
                        </div>
                        <Icon kind=IconKind::ArrowForward size=16 color="#94A3B8" />
                    </div>
                    <div>
                        <div class="stat-value" style="color:#DC2626;">{move || needs_evidence_count().to_string()}</div>
                        <div class="stat-title">"Awaiting Stakeholder Proof"</div>
                        <div class="stat-subtitle">"Policy covered, no evidence yet"</div>
                    </div>
                </div>
            </div>

            <div class="dashboard-split">
                <div style="display:flex;flex-direction:column;gap:24px;">
                    <div class="card">
                        <div class="card-header-row">
                            <div>
                                <h2 class="card-title-lg">"Annex A Domain Readiness"</h2>
                                <p class="card-subtitle-sm">"Evidence-verified controls vs. policy-covered controls per domain"</p>
                            </div>
                        </div>

                        {[
                            ("Clause 5 · Organizational Controls", "Organizational"),
                            ("Clause 6 · People Controls", "People"),
                            ("Clause 7 · Physical Controls", "Physical"),
                            ("Clause 8 · Technological Controls", "Technological"),
                        ]
                        .into_iter()
                        .map(|(label, domain)| {
                            view! {
                                <div class="domain-bar-row">
                                    <div class="domain-bar-header">
                                        <span>{label}</span>
                                        <span style="color:#64748B;font-size:12px;">
                                            {move || {
                                                let (ver, cov, total, pct) = domain_stats(domain);
                                                format!("{ver}/{total} verified ({pct}%) · {cov} policy-covered")
                                            }}
                                        </span>
                                    </div>
                                    <div class="progress-track">
                                        <div
                                            class="progress-fill"
                                            style=move || {
                                                let (_, _, _, pct) = domain_stats(domain);
                                                format!("width:{pct}%;background:linear-gradient(90deg,#059669,#10B981);")
                                            }
                                        ></div>
                                    </div>
                                </div>
                            }
                        })
                        .collect_view()}
                    </div>

                    <div class="card">
                        <div class="card-header-row">
                            <h2 class="card-title-lg">"Recent Company Audit Activity"</h2>
                            {(app_ctx.user.get().role == UserRole::Auditor).then(|| view! {
                                <button
                                    type="button"
                                    class="btn-text"
                                    on:click=move |_| on_navigate.run((3, None))
                                >
                                    "Audit History"
                                </button>
                            })}
                        </div>

                        {move || {
                            let events = workspace.get().activity;
                            if events.is_empty() {
                                view! {
                                    <div class="empty-table-msg">
                                        "No activity yet. Run an AI policy analysis or upload stakeholder evidence to start the audit trail."
                                    </div>
                                }.into_any()
                            } else {
                                let rows: Vec<_> = events.into_iter().take(6).map(|ev| view! {
                                    <tr>
                                        <td style="font-weight:700;color:#0F172A;">{ev.title}</td>
                                        <td style="color:#475569;">{ev.detail}</td>
                                        <td style="font-weight:700;color:#00338D;white-space:nowrap;">{ev.actor}</td>
                                        <td style="color:#64748B;white-space:nowrap;font-size:11.5px;">{ev.timestamp}</td>
                                    </tr>
                                }).collect();

                                view! {
                                    <div class="table-scroll">
                                        <table class="audit-table">
                                            <thead>
                                                <tr>
                                                    <th>"Event"</th>
                                                    <th>"Details"</th>
                                                    <th>"Actor"</th>
                                                    <th>"Timestamp"</th>
                                                </tr>
                                            </thead>
                                            <tbody>{rows}</tbody>
                                        </table>
                                    </div>
                                }.into_any()
                            }
                        }}
                    </div>
                </div>

                <div class="card">
                    <h2 class="card-title-lg">"Control Lifecycle Breakdown"</h2>
                    <p class="card-subtitle-sm">"Evidence-gated status across all 93 Annex A controls"</p>

                    <div class="pie-center-wrap">
                        {move || {
                            let imp = count_status("Implemented");
                            let pend = count_status("Pending Review");
                            let pol = count_status("Policy Covered");
                            let gap = count_status("Not Implemented");
                            let unassessed = workspace
                                .get()
                                .items
                                .iter()
                                .filter(|i| i.status.is_none())
                                .count();
                            let score_lbl = format!("{}%", verified_score());
                            view! {
                                <DonutChart
                                    segments=vec![
                                        DonutSegment { value: imp, color: "#059669" },
                                        DonutSegment { value: pend, color: "#D97706" },
                                        DonutSegment { value: pol, color: "#005F9E" },
                                        DonutSegment { value: gap, color: "#DC2626" },
                                        DonutSegment { value: unassessed, color: "#E2E8F0" },
                                    ]
                                    size=195
                                    stroke_width=24.0
                                    gap_px=3.0
                                    center_label=Some(score_lbl)
                                    center_sublabel=Some("Verified".to_string())
                                />
                            }
                        }}
                    </div>

                    <div class="legend-row">
                        <span class="legend-dot" style="background:#059669;"></span>
                        <span class="legend-label">"Implemented (Evidence Approved)"</span>
                        <span class="legend-val">{move || count_status("Implemented").to_string()}</span>
                    </div>
                    <div class="legend-row">
                        <span class="legend-dot" style="background:#D97706;"></span>
                        <span class="legend-label">"Pending Auditor Review"</span>
                        <span class="legend-val">{move || count_status("Pending Review").to_string()}</span>
                    </div>
                    <div class="legend-row">
                        <span class="legend-dot" style="background:#005F9E;"></span>
                        <span class="legend-label">"Policy Covered (Needs Evidence)"</span>
                        <span class="legend-val">{move || count_status("Policy Covered").to_string()}</span>
                    </div>
                    <div class="legend-row">
                        <span class="legend-dot" style="background:#DC2626;"></span>
                        <span class="legend-label">"Not Implemented / Gap"</span>
                        <span class="legend-val">{move || count_status("Not Implemented").to_string()}</span>
                    </div>
                    <div class="legend-row">
                        <span class="legend-dot" style="background:#CBD5E1;"></span>
                        <span class="legend-label">"Unassessed"</span>
                        <span class="legend-val">
                            {move || workspace.get().items.iter().filter(|i| i.status.is_none()).count().to_string()}
                        </span>
                    </div>
                </div>
            </div>
        </div>
    }
}
