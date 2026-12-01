use crate::api::{delete_history_item, trigger_csv_download};
use crate::components::icons::{Icon, IconKind};
use crate::state::AppContext;
use auditsense_shared::{export_audit_csv, AuditItem, WorkspaceState};
use leptos::prelude::*;

#[component]
pub fn AuditHistoryScreen(
    workspace: RwSignal<WorkspaceState>,
    on_load_audit: Callback<Vec<AuditItem>>,
    on_reanalyze: Callback<String>,
) -> impl IntoView {
    let app_ctx = expect_context::<AppContext>();

    let handle_delete = move |id: String| {
        leptos::task::spawn_local(async move {
            match delete_history_item(&id).await {
                Ok(ws) => {
                    workspace.set(ws);
                    app_ctx.show_toast("Removed archived audit snapshot.", false);
                }
                Err(e) => app_ctx.show_toast(e, true),
            }
        });
    };

    view! {
        <div class="page-pad">
            <div style="margin-bottom:24px;">
                <h1 class="font-manrope" style="font-size:22px;font-weight:800;color:#0F172A;">
                    "Company Audit Snapshot History"
                </h1>
                <p class="lead-subtitle" style="margin-top:4px;">
                    "Review archived policy analyses, compare Policy Coverage vs. Evidence-Verified readiness, or export historical CSV reports."
                </p>
            </div>

            <div>
                {move || {
                    let hist = workspace.get().history;
                    if hist.is_empty() {
                        return view! {
                            <div class="empty-repo-card">
                                <Icon kind=IconKind::Assignment size=64 color="#CBD5E1" />
                                <h2 class="font-manrope" style="margin-top:20px;font-size:20px;font-weight:800;color:#0F172A;">
                                    "Audit Repository Empty"
                                </h2>
                                <p style="margin-top:8px;color:#64748B;font-size:14px;max-width:460px;">
                                    "Completed policy analyses are automatically archived here on the company server."
                                </p>
                            </div>
                        }.into_any();
                    }

                    let cards: Vec<_> = hist.into_iter().map(|item| {
                        let verified = item.results.iter().filter(|i| i.is_verified_implemented()).count();
                        let pending = item.results.iter().filter(|i| i.status.as_deref() == Some("Pending Review")).count();
                        let policy_only = item.results.iter().filter(|i| i.status.as_deref() == Some("Policy Covered")).count();

                        let results_for_load = item.results.clone();
                        let results_for_csv = item.results.clone();
                        let id_for_csv = item.id.clone();
                        let id_for_del = item.id.clone();
                        let text_for_reanalyze = item.original_text.clone();
                        let can_reanalyze = !text_for_reanalyze.starts_with("[Uploaded Documents:");
                        let audited_by = if item.audited_by.trim().is_empty() {
                            "INTERNAL AUDITOR".to_string()
                        } else {
                            format!("AUDITED BY {}", item.audited_by.to_uppercase())
                        };

                        view! {
                            <div class="history-card">
                                <div class="history-card-body">
                                    <div class="history-shield-box">
                                        <Icon kind=IconKind::VerifiedUser size=28 color="#00338D" />
                                    </div>

                                    <div class="history-meta">
                                        <div class="history-id-kicker">"AUDIT SNAPSHOT"</div>
                                        <div class="history-id-title">{item.id}</div>
                                        <div class="history-badges-row">
                                            <span class="history-info-badge">
                                                <Icon kind=IconKind::Calendar size=14 color="#64748B" />
                                                <span>{item.date_display}</span>
                                            </span>
                                            <span class="history-info-badge">
                                                <Icon kind=IconKind::AutoAwesome size=14 color="#005F9E" />
                                                <span>{format!("{} AI-Mapped Controls", item.matched_controls)}</span>
                                            </span>
                                            <span class="history-info-badge">
                                                <Icon kind=IconKind::Inventory size=14 color="#64748B" />
                                                <span>{format!("{} Total Controls", item.control_count)}</span>
                                            </span>
                                        </div>
                                    </div>

                                    <div class="history-score-col">
                                        <div class="history-score-val" style="color:#059669;">{format!("{}%", item.verified_compliance_score)}</div>
                                        <div class="history-score-label">"VERIFIED"</div>
                                    </div>

                                    <div class="history-score-col">
                                        <div class="history-score-val">{format!("{}%", item.policy_coverage_score)}</div>
                                        <div class="history-score-label">"POLICY COVERED"</div>
                                    </div>

                                    <div class="history-actions-col">
                                        <button
                                            type="button"
                                            class="btn-primary"
                                            style="padding:10px 16px;font-size:12px;"
                                            on:click=move |_| on_load_audit.run(results_for_load.clone())
                                        >
                                            "Load Snapshot"
                                        </button>
                                        {can_reanalyze.then(|| view! {
                                            <button
                                                type="button"
                                                class="btn-secondary"
                                                style="padding:10px 14px;font-size:12px;"
                                                on:click=move |_| on_reanalyze.run(text_for_reanalyze.clone())
                                            >
                                                <Icon kind=IconKind::Refresh size=14 color="#00338D" />
                                                <span>"Re-Analyze"</span>
                                            </button>
                                        })}
                                        <button
                                            type="button"
                                            class="btn-secondary"
                                            style="padding:10px 14px;font-size:12px;"
                                            on:click=move |_| {
                                                let csv = export_audit_csv(&results_for_csv);
                                                trigger_csv_download(&format!("{id_for_csv}.csv"), &csv);
                                            }
                                        >
                                            <Icon kind=IconKind::Download size=14 color="#00338D" />
                                            <span>"CSV"</span>
                                        </button>
                                        <button
                                            type="button"
                                            class="icon-btn"
                                            title="Delete snapshot"
                                            on:click=move |_| handle_delete(id_for_del.clone())
                                        >
                                            <Icon kind=IconKind::Trash size=16 color="#DC2626" />
                                        </button>
                                    </div>
                                </div>

                                <div class="history-card-footer">
                                    <div class="status-summary-badge">
                                        <span class="legend-dot" style="background:#059669;margin-right:2px;"></span>
                                        <span class="status-summary-count">{verified.to_string()}</span>
                                        <span class="status-summary-label">"VERIFIED IMPLEMENTED"</span>
                                    </div>
                                    <div class="status-summary-badge">
                                        <span class="legend-dot" style="background:#D97706;margin-right:2px;"></span>
                                        <span class="status-summary-count">{pending.to_string()}</span>
                                        <span class="status-summary-label">"PENDING REVIEW"</span>
                                    </div>
                                    <div class="status-summary-badge">
                                        <span class="legend-dot" style="background:#005F9E;margin-right:2px;"></span>
                                        <span class="status-summary-count">{policy_only.to_string()}</span>
                                        <span class="status-summary-label">"POLICY COVERED (NO PROOF)"</span>
                                    </div>
                                    <span style="margin-left:auto;font-size:10px;font-weight:800;color:#94A3B8;letter-spacing:0.5px;">
                                        {audited_by}
                                    </span>
                                </div>
                            </div>
                        }
                    }).collect();

                    view! { <div>{cards}</div> }.into_any()
                }}
            </div>
        </div>
    }
}
