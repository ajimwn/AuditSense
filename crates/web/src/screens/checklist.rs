use crate::api::{
    delete_evidence, format_bytes, review_evidence, trigger_csv_download, update_control,
    upload_control_evidence,
};
use crate::components::donut_chart::{DonutChart, DonutSegment};
use crate::components::icons::{Icon, IconKind};
use crate::state::AppContext;
use auditsense_shared::{
    export_audit_csv, EvidenceAttachment, EvidenceReviewStatus, ReviewEvidenceRequest,
    UpdateControlRequest, UserRole, WorkspaceState,
};
use leptos::ev;
use leptos::html;
use leptos::prelude::*;
use std::collections::HashMap;
use web_sys::File;

#[derive(Clone, Copy, PartialEq, Eq)]
enum MatchFilter {
    All,
    Automated,
    Manual,
}

#[component]
pub fn AuditChecklistScreen(
    workspace: RwSignal<WorkspaceState>,
    pending_filter: RwSignal<Option<String>>,
) -> impl IntoView {
    let app_ctx = expect_context::<AppContext>();

    let search_query = RwSignal::new(String::new());
    let status_filter = RwSignal::new(Option::<String>::None);
    let dept_filter = RwSignal::new(Option::<String>::None);
    let my_dept_only = RwSignal::new(false);
    let applicability_filter = RwSignal::new(Option::<String>::None);
    let match_filter = RwSignal::new(MatchFilter::All);
    let selected_clause = RwSignal::new(Some("5.1".to_string()));

    let is_uploading_evidence = RwSignal::new(false);
    let is_saving_control = RwSignal::new(false);
    let is_evidence_drag = RwSignal::new(false);
    let evidence_input_ref = NodeRef::<html::Input>::new();

    // Draft fields for the currently selected control
    let draft_dept = RwSignal::new(String::new());
    let draft_owner = RwSignal::new(String::new());
    let draft_due = RwSignal::new(String::new());
    let draft_notes = RwSignal::new(String::new());
    let draft_just = RwSignal::new(String::new());
    let review_comments = RwSignal::new(HashMap::<String, String>::new());

    Effect::new(move |_| {
        if let Some(pf) = pending_filter.get() {
            status_filter.set(Some(pf));
        }
    });

    // Reset my_dept_only if user switches to Auditor
    Effect::new(move |_| {
        if app_ctx.user.get().role == UserRole::Auditor {
            my_dept_only.set(false);
        }
    });

    let filtered_items = Memo::new(move |_| {
        let q = search_query.get().to_lowercase();
        let sf = status_filter.get();
        let df = dept_filter.get();
        let mdo = my_dept_only.get();
        let user_dept = app_ctx.user.get().department;
        let af = applicability_filter.get();
        let mf = match_filter.get();

        workspace
            .get()
            .items
            .into_iter()
            .filter(|item| {
                let matches_search = q.is_empty()
                    || item.iso_clause.to_lowercase().contains(&q)
                    || item.iso_title.to_lowercase().contains(&q)
                    || item.full_description.to_lowercase().contains(&q)
                    || item.assigned_owner.to_lowercase().contains(&q);
                let matches_status = match sf.as_deref() {
                    None => true,
                    Some("__UNASSESSED__") => item.status.is_none(),
                    Some(s) => item.status.as_deref() == Some(s),
                };
                let matches_dept = if mdo {
                    item.owner_department == user_dept
                } else {
                    match &df {
                        None => true,
                        Some(d) => &item.owner_department == d,
                    }
                };
                let matches_app = match &af {
                    None => true,
                    Some(a) => &item.applicability == a,
                };
                let matches_source = match mf {
                    MatchFilter::All => true,
                    MatchFilter::Automated => item.is_automated_match,
                    MatchFilter::Manual => !item.is_automated_match,
                };
                matches_search && matches_status && matches_dept && matches_app && matches_source
            })
            .collect::<Vec<_>>()
    });

    // Sync local draft fields when selected control or workspace items change
    Effect::new(move |_| {
        let items = filtered_items.get();
        if items.is_empty() {
            return;
        }
        let active = selected_clause
            .get()
            .and_then(|c| items.iter().find(|i| i.iso_clause == c))
            .unwrap_or(&items[0]);
        draft_dept.set(active.owner_department.clone());
        draft_owner.set(active.assigned_owner.clone());
        draft_due.set(active.due_date.clone());
        draft_notes.set(active.auditor_notes.clone());
        draft_just.set(active.justification.clone());
    });

    let count_status = move |status: &'static str| -> usize {
        workspace
            .get()
            .items
            .iter()
            .filter(|i| i.status.as_deref() == Some(status))
            .count()
    };

    let count_unassessed = move || -> usize {
        workspace
            .get()
            .items
            .iter()
            .filter(|i| i.status.is_none())
            .count()
    };

    let submit_control_update = move |clause: String, req: UpdateControlRequest, ok_msg: Option<&'static str>| {
        is_saving_control.set(true);
        leptos::task::spawn_local(async move {
            let res = update_control(&clause, &req).await;
            is_saving_control.set(false);
            match res {
                Ok(ws) => {
                    workspace.set(ws);
                    if let Some(msg) = ok_msg {
                        app_ctx.show_toast(msg, false);
                    }
                }
                Err(err) => {
                    app_ctx.show_toast(err, true);
                }
            }
        });
    };

    let handle_evidence_files = move |clause: String, file_list: web_sys::FileList| {
        let len = file_list.length();
        let mut files: Vec<File> = Vec::new();
        for i in 0..len {
            if let Some(f) = file_list.get(i) {
                files.push(f);
            }
        }
        if files.is_empty() {
            return;
        }

        let u = app_ctx.user.get_untracked();
        is_uploading_evidence.set(true);
        leptos::task::spawn_local(async move {
            let res = upload_control_evidence(&clause, &files, &u.name, &u.department).await;
            is_uploading_evidence.set(false);
            match res {
                Ok(ws) => {
                    workspace.set(ws);
                    app_ctx.show_toast(
                        format!("Uploaded evidence for Control {clause} (Pending Auditor Review)."),
                        false,
                    );
                }
                Err(err) => {
                    app_ctx.show_toast(err, true);
                }
            }
        });
    };

    let submit_review = move |clause: String, ev_id: String, status: EvidenceReviewStatus| {
        let reviewer_name = app_ctx.user.get_untracked().name;
        let comment = review_comments
            .get_untracked()
            .get(&ev_id)
            .cloned()
            .unwrap_or_default();

        if status == EvidenceReviewStatus::Rejected && comment.trim().is_empty() {
            app_ctx.show_toast("Please enter a short reason before rejecting evidence.", true);
            return;
        }

        is_saving_control.set(true);
        leptos::task::spawn_local(async move {
            let req = ReviewEvidenceRequest {
                review_status: status,
                reviewer_comment: comment,
                reviewer_name,
            };
            let res = review_evidence(&clause, &ev_id, &req).await;
            is_saving_control.set(false);
            match res {
                Ok(ws) => {
                    workspace.set(ws);
                    app_ctx.show_toast(
                        format!("Evidence marked {} for Control {clause}.", status.label()),
                        false,
                    );
                }
                Err(err) => {
                    app_ctx.show_toast(err, true);
                }
            }
        });
    };

    let handle_delete_evidence = move |clause: String, ev_id: String| {
        is_saving_control.set(true);
        leptos::task::spawn_local(async move {
            let res = delete_evidence(&clause, &ev_id).await;
            is_saving_control.set(false);
            match res {
                Ok(ws) => {
                    workspace.set(ws);
                    app_ctx.show_toast("Removed evidence artifact.", false);
                }
                Err(err) => app_ctx.show_toast(err, true),
            }
        });
    };

    let on_export_csv = move |_| {
        let csv = export_audit_csv(&workspace.get_untracked().items);
        trigger_csv_download("auditsense_iso27001_checklist.csv", &csv);
        app_ctx.show_toast("Exported ISO 27001 checklist to CSV.", false);
    };

    view! {
        <div class="checklist-shell">
            <div class="checklist-toolbar">
                <div class="status-chip-bar">
                    <button
                        type="button"
                        class=move || if status_filter.get().is_none() { "status-filter-pill active" } else { "status-filter-pill" }
                        on:click=move |_| {
                            pending_filter.set(None);
                            status_filter.set(None);
                        }
                    >
                        <span>{move || format!("All ({})", workspace.get().items.len())}</span>
                    </button>

                    <button
                        type="button"
                        class=move || if status_filter.get().as_deref() == Some("Implemented") { "status-filter-pill active" } else { "status-filter-pill" }
                        on:click=move |_| {
                            pending_filter.set(None);
                            status_filter.set(Some("Implemented".to_string()));
                        }
                    >
                        <span class="legend-dot" style="background:#059669;margin-right:0;"></span>
                        <span>{move || format!("Verified ({})", count_status("Implemented"))}</span>
                    </button>

                    <button
                        type="button"
                        class=move || if status_filter.get().as_deref() == Some("Pending Review") { "status-filter-pill active" } else { "status-filter-pill" }
                        on:click=move |_| {
                            pending_filter.set(None);
                            status_filter.set(Some("Pending Review".to_string()));
                        }
                    >
                        <span class="legend-dot" style="background:#D97706;margin-right:0;"></span>
                        <span>{move || format!("Pending Review ({})", count_status("Pending Review"))}</span>
                    </button>

                    <button
                        type="button"
                        class=move || if status_filter.get().as_deref() == Some("Policy Covered") { "status-filter-pill active" } else { "status-filter-pill" }
                        on:click=move |_| {
                            pending_filter.set(None);
                            status_filter.set(Some("Policy Covered".to_string()));
                        }
                    >
                        <span class="legend-dot" style="background:#005F9E;margin-right:0;"></span>
                        <span>{move || format!("Needs Evidence ({})", count_status("Policy Covered"))}</span>
                    </button>

                    <button
                        type="button"
                        class=move || if status_filter.get().as_deref() == Some("Not Implemented") { "status-filter-pill active" } else { "status-filter-pill" }
                        on:click=move |_| {
                            pending_filter.set(None);
                            status_filter.set(Some("Not Implemented".to_string()));
                        }
                    >
                        <span class="legend-dot" style="background:#DC2626;margin-right:0;"></span>
                        <span>{move || format!("Gap ({})", count_status("Not Implemented"))}</span>
                    </button>

                    <button
                        type="button"
                        class=move || if status_filter.get().as_deref() == Some("__UNASSESSED__") { "status-filter-pill active" } else { "status-filter-pill" }
                        on:click=move |_| {
                            pending_filter.set(None);
                            status_filter.set(Some("__UNASSESSED__".to_string()));
                        }
                    >
                        <span>{move || format!("Unassessed ({})", count_unassessed())}</span>
                    </button>
                </div>

                <div class="toolbar-vdivider"></div>

                <div class="search-box">
                    <Icon kind=IconKind::Search size=16 color="#64748B" />
                    <input
                        type="text"
                        class="search-input"
                        placeholder="Search clause, title, owner..."
                        prop:value=move || search_query.get()
                        on:input=move |ev| search_query.set(event_target_value(&ev))
                    />
                    {move || (!search_query.get().is_empty()).then(|| view! {
                        <button
                            type="button"
                            class="icon-btn"
                            style="padding:2px;"
                            on:click=move |_| search_query.set(String::new())
                        >
                            <Icon kind=IconKind::Close size=14 color="#64748B" />
                        </button>
                    })}
                </div>

                {move || (app_ctx.user.get().role == UserRole::Stakeholder).then(|| view! {
                    <button
                        type="button"
                        class=move || if my_dept_only.get() { "status-filter-pill active" } else { "status-filter-pill" }
                        on:click=move |_| my_dept_only.update(|v| *v = !*v)
                    >
                        <span>{format!("My Dept ({})", app_ctx.user.get().department)}</span>
                    </button>
                })}

                <select
                    class="filter-select"
                    disabled=move || my_dept_only.get()
                    prop:value=move || dept_filter.get().unwrap_or_default()
                    on:change=move |ev| {
                        let v = event_target_value(&ev);
                        dept_filter.set(if v.is_empty() { None } else { Some(v) });
                    }
                >
                    <option value="">"All Departments"</option>
                    <option value="Governance & Compliance">"Governance & Compliance"</option>
                    <option value="HR & People Ops">"HR & People Ops"</option>
                    <option value="Facilities & Physical Security">"Facilities & Physical Security"</option>
                    <option value="IT & Engineering">"IT & Engineering"</option>
                </select>

                <select
                    class="filter-select"
                    prop:value=move || applicability_filter.get().unwrap_or_default()
                    on:change=move |ev| {
                        let v = event_target_value(&ev);
                        applicability_filter.set(if v.is_empty() { None } else { Some(v) });
                    }
                >
                    <option value="">"All SoA"</option>
                    <option value="Applicable">"Applicable"</option>
                    <option value="Not Applicable">"Excluded"</option>
                </select>

                <select
                    class="filter-select"
                    prop:value=move || match match_filter.get() {
                        MatchFilter::All => "all",
                        MatchFilter::Automated => "automated",
                        MatchFilter::Manual => "manual",
                    }
                    on:change=move |ev| {
                        let v = event_target_value(&ev);
                        match_filter.set(match v.as_str() {
                            "automated" => MatchFilter::Automated,
                            "manual" => MatchFilter::Manual,
                            _ => MatchFilter::All,
                        });
                    }
                >
                    <option value="all">"All Sources"</option>
                    <option value="automated">"AI Mapped"</option>
                    <option value="manual">"Manual Only"</option>
                </select>

                <button
                    type="button"
                    class="btn-secondary"
                    style="height:38px;"
                    on:click=on_export_csv
                >
                    <Icon kind=IconKind::Download size=15 color="#00338D" />
                    <span>"CSV"</span>
                </button>

                <div style="margin-left:2px;">
                    {move || {
                        let imp = count_status("Implemented");
                        let pend = count_status("Pending Review");
                        let pol = count_status("Policy Covered");
                        let gap = count_status("Not Implemented");
                        view! {
                            <DonutChart
                                segments=vec![
                                    DonutSegment { value: imp, color: "#059669" },
                                    DonutSegment { value: pend, color: "#D97706" },
                                    DonutSegment { value: pol, color: "#005F9E" },
                                    DonutSegment { value: gap, color: "#DC2626" },
                                ]
                                size=38
                                stroke_width=8.0
                                gap_px=1.5
                            />
                        }
                    }}
                </div>
            </div>

            <div class="checklist-split">
                <div class="checklist-sidebar">
                    {move || {
                        let items = filtered_items.get();
                        if items.is_empty() {
                            return view! {
                                <div style="padding:48px 20px;text-align:center;color:#64748B;font-size:13px;">
                                    "No controls match your current filters."
                                </div>
                            }.into_any();
                        }

                        let active_clause = selected_clause
                            .get()
                            .filter(|c| items.iter().any(|i| &i.iso_clause == c))
                            .unwrap_or_else(|| items[0].iso_clause.clone());

                        let mut theme_order: Vec<String> = Vec::new();
                        for item in &items {
                            if !theme_order.contains(&item.theme) {
                                theme_order.push(item.theme.clone());
                            }
                        }

                        let groups: Vec<_> = theme_order
                            .into_iter()
                            .map(|theme| {
                                let domain_items: Vec<_> =
                                    items.iter().filter(|i| i.theme == theme).cloned().collect();
                                let domain_total = domain_items.len();
                                let domain_verified = domain_items
                                    .iter()
                                    .filter(|i| i.is_verified_implemented())
                                    .count();

                                let rows: Vec<_> = domain_items
                                    .into_iter()
                                    .map(|item| {
                                        let is_selected = item.iso_clause == active_clause;
                                        let status_color = match item.status.as_deref() {
                                            Some("Implemented") => "#059669",
                                            Some("Pending Review") => "#D97706",
                                            Some("Policy Covered") => "#005F9E",
                                            Some("Not Implemented") => "#DC2626",
                                            _ => "#CBD5E1",
                                        };
                                        let clause_for_click = item.iso_clause.clone();
                                        let conf = item.confidence;
                                        let has_pending = item.has_pending_evidence();
                                        let has_approved = item.has_approved_evidence();
                                        let has_rejected = item.has_rejected_evidence();
                                        let ev_count = item.evidence_files.len();
                                        let item_class = if is_selected {
                                            "nav-control-item selected"
                                        } else {
                                            "nav-control-item"
                                        };

                                        view! {
                                            <button
                                                type="button"
                                                class=item_class
                                                on:click=move |_| selected_clause.set(Some(clause_for_click.clone()))
                                            >
                                                <div class="nav-control-top">
                                                    <span class="nav-control-clause">{item.iso_clause}</span>
                                                    <span style="font-size:10px;font-weight:700;color:#64748B;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">
                                                        {item.owner_department}
                                                    </span>
                                                    <span class="status-dot-sm" style=format!("background:{status_color};")></span>
                                                </div>
                                                <div class="nav-control-title">{item.iso_title}</div>
                                                <div class="nav-badges-row">
                                                    {item.is_automated_match.then(|| view! {
                                                        <span class="auto-match-chip">
                                                            <Icon kind=IconKind::AutoAwesome size=10 color="#005F9E" />
                                                            <span>{format!("AI {conf}%")}</span>
                                                        </span>
                                                    })}
                                                    {has_approved.then(|| view! {
                                                        <span class="evidence-count-chip">
                                                            <Icon kind=IconKind::CheckCircle size=10 color="#059669" />
                                                            <span>{format!("Approved ({ev_count})")}</span>
                                                        </span>
                                                    })}
                                                    {(!has_approved && has_pending).then(|| view! {
                                                        <span class="evidence-count-chip" style="background:#FFFBEB;color:#D97706;">
                                                            <Icon kind=IconKind::HistoryToggle size=10 color="#D97706" />
                                                            <span>{format!("Pending ({ev_count})")}</span>
                                                        </span>
                                                    })}
                                                    {(!has_approved && !has_pending && has_rejected).then(|| view! {
                                                        <span class="evidence-count-chip" style="background:#FEF2F2;color:#DC2626;">
                                                            <span>"Rejected"</span>
                                                        </span>
                                                    })}
                                                </div>
                                            </button>
                                        }
                                    })
                                    .collect();

                                view! {
                                    <div>
                                        <div class="domain-header">
                                            <span>{format!("{} CONTROLS", theme.to_uppercase())}</span>
                                            <span>{format!("{domain_verified}/{domain_total} verified")}</span>
                                        </div>
                                        {rows}
                                    </div>
                                }
                            })
                            .collect();

                        view! { <div>{groups}</div> }.into_any()
                    }}
                </div>

                <div class="checklist-workspace">
                    {move || {
                        let items = filtered_items.get();
                        if items.is_empty() {
                            return view! {
                                <div style="height:100%;display:flex;align-items:center;justify-content:center;color:#64748B;">
                                    "Adjust filters above to select an ISO 27001 control."
                                </div>
                            }.into_any();
                        }

                        let active_pos = selected_clause
                            .get()
                            .and_then(|c| items.iter().position(|i| i.iso_clause == c))
                            .unwrap_or(0);
                        let active = items[active_pos].clone();

                        let current_user = app_ctx.user.get();
                        let is_auditor = current_user.role == UserRole::Auditor;
                        let actor_name = current_user.name.clone();

                        let prev_clause = (active_pos > 0).then(|| items[active_pos - 1].iso_clause.clone());
                        let next_clause = (active_pos + 1 < items.len()).then(|| items[active_pos + 1].iso_clause.clone());

                        let has_approved = active.has_approved_evidence();
                        let is_imp = active.status.as_deref() == Some("Implemented");
                        let is_pend = active.status.as_deref() == Some("Pending Review");
                        let is_pol = active.status.as_deref() == Some("Policy Covered");
                        let is_not = active.status.as_deref() == Some("Not Implemented");
                        let is_app = active.applicability == "Applicable";
                        let is_exc = active.applicability == "Not Applicable";

                        let c_imp = active.iso_clause.clone();
                        let c_pend = active.iso_clause.clone();
                        let c_pol = active.iso_clause.clone();
                        let c_not = active.iso_clause.clone();
                        let c_app = active.iso_clause.clone();
                        let c_exc = active.iso_clause.clone();
                        let c_assign = active.iso_clause.clone();
                        let c_notes = active.iso_clause.clone();
                        let c_just = active.iso_clause.clone();
                        let c_sugg = active.iso_clause.clone();
                        let c_upload_change = active.iso_clause.clone();
                        let c_upload_drop = active.iso_clause.clone();

                        let actor_imp = actor_name.clone();
                        let actor_pend = actor_name.clone();
                        let actor_pol = actor_name.clone();
                        let actor_not = actor_name.clone();
                        let actor_app = actor_name.clone();
                        let actor_exc = actor_name.clone();
                        let actor_assign = actor_name.clone();
                        let actor_notes = actor_name.clone();
                        let actor_just = actor_name.clone();

                        let conf = active.confidence;
                        let is_auto = active.is_automated_match;
                        let suggested_text = active.suggested_evidence.clone();
                        let suggested_for_insert = format!(
                            "Required Evidence Checklist for Control {}:\n- {}",
                            active.iso_clause,
                            suggested_text
                                .split(',')
                                .map(|s| s.trim())
                                .filter(|s| !s.is_empty())
                                .collect::<Vec<_>>()
                                .join("\n- ")
                        );

                        let suggestion_bullets: Vec<String> = suggested_text
                            .split(|c| c == ',' || c == ';')
                            .map(|s| s.trim().trim_start_matches("and ").trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();

                        let evidence_files: Vec<EvidenceAttachment> = active.evidence_files.clone();
                        let active_clause_for_cards = active.iso_clause.clone();

                        let rejected_notices: Vec<EvidenceAttachment> = evidence_files
                            .iter()
                            .filter(|e| e.review_status == EvidenceReviewStatus::Rejected)
                            .cloned()
                            .collect();

                        view! {
                            <div class="ws-container">
                                // 1. Control Header, Ownership & Evidence-Gated Status
                                <div class="ws-card">
                                    <div class="workspace-header">
                                        <div style="flex:1;">
                                            <div class="ws-meta-pills">
                                                <span class="workspace-clause">{format!("ISO {}", active.iso_clause)}</span>
                                                <span class="workspace-domain-pill">{format!("{} Domain", active.theme)}</span>
                                                <span class="workspace-domain-pill" style="background:rgba(0,95,158,0.1);color:#005F9E;">
                                                    {active.owner_department.clone()}
                                                </span>

                                                <div style="margin-left:auto;display:flex;gap:6px;">
                                                    <button
                                                        type="button"
                                                        class="btn-secondary"
                                                        style="padding:5px 10px;font-size:11px;"
                                                        disabled=prev_clause.is_none()
                                                        on:click=move |_| {
                                                            if let Some(ref p) = prev_clause {
                                                                selected_clause.set(Some(p.clone()));
                                                            }
                                                        }
                                                    >
                                                        <Icon kind=IconKind::ChevronLeft size=14 color="currentColor" />
                                                        <span>"Prev"</span>
                                                    </button>
                                                    <button
                                                        type="button"
                                                        class="btn-secondary"
                                                        style="padding:5px 10px;font-size:11px;"
                                                        disabled=next_clause.is_none()
                                                        on:click=move |_| {
                                                            if let Some(ref n) = next_clause {
                                                                selected_clause.set(Some(n.clone()));
                                                            }
                                                        }
                                                    >
                                                        <span>"Next"</span>
                                                        <Icon kind=IconKind::ChevronRight size=14 color="currentColor" />
                                                    </button>
                                                </div>
                                            </div>
                                            <h2 class="workspace-title">{active.iso_title.clone()}</h2>
                                        </div>

                                        {is_auto.then(|| view! {
                                            <div class="system-match-badge" style="background:rgba(0,95,158,0.08);border-color:rgba(0,95,158,0.2);">
                                                <div class="system-match-label" style="color:#005F9E;">"POLICY MATCH"</div>
                                                <div class="system-match-score" style="color:#00338D;">{format!("{conf}%")}</div>
                                            </div>
                                        })}
                                    </div>

                                    <p class="ws-description">{active.full_description}</p>

                                    // Ownership & Schedule Strip
                                    <div class="ownership-strip">
                                        {if is_auditor {
                                            view! {
                                                <div class="ownership-grid">
                                                    <div>
                                                        <label class="field-label">"Owner Department"</label>
                                                        <select
                                                            class="filter-select"
                                                            style="width:100%;"
                                                            prop:value=move || draft_dept.get()
                                                            on:change=move |ev| draft_dept.set(event_target_value(&ev))
                                                        >
                                                            <option value="Governance & Compliance">"Governance & Compliance"</option>
                                                            <option value="HR & People Ops">"HR & People Ops"</option>
                                                            <option value="Facilities & Physical Security">"Facilities & Physical Security"</option>
                                                            <option value="IT & Engineering">"IT & Engineering"</option>
                                                        </select>
                                                    </div>
                                                    <div>
                                                        <label class="field-label">"Assigned Stakeholder"</label>
                                                        <input
                                                            type="text"
                                                            class="text-input"
                                                            style="padding:8px 12px;font-size:13px;"
                                                            placeholder="e.g. Sarah Chen"
                                                            prop:value=move || draft_owner.get()
                                                            on:input=move |ev| draft_owner.set(event_target_value(&ev))
                                                        />
                                                    </div>
                                                    <div>
                                                        <label class="field-label">"Due Date"</label>
                                                        <input
                                                            type="date"
                                                            class="text-input"
                                                            style="padding:8px 12px;font-size:13px;"
                                                            prop:value=move || draft_due.get()
                                                            on:input=move |ev| draft_due.set(event_target_value(&ev))
                                                        />
                                                    </div>
                                                    <div style="display:flex;align-items:flex-end;">
                                                        <button
                                                            type="button"
                                                            class="btn-secondary"
                                                            style="height:38px;width:100%;"
                                                            disabled=move || is_saving_control.get()
                                                            on:click=move |_| {
                                                                submit_control_update(
                                                                    c_assign.clone(),
                                                                    UpdateControlRequest {
                                                                        status: None,
                                                                        applicability: None,
                                                                        owner_department: Some(draft_dept.get_untracked()),
                                                                        assigned_owner: Some(draft_owner.get_untracked()),
                                                                        due_date: Some(draft_due.get_untracked()),
                                                                        justification: None,
                                                                        auditor_notes: None,
                                                                        actor: Some(actor_assign.clone()),
                                                                    },
                                                                    Some("Ownership & due date saved."),
                                                                );
                                                            }
                                                        >
                                                            "Save Assignment"
                                                        </button>
                                                    </div>
                                                </div>
                                            }.into_any()
                                        } else {
                                            let owner_display = if active.assigned_owner.trim().is_empty() {
                                                "Unassigned".to_string()
                                            } else {
                                                active.assigned_owner.clone()
                                            };
                                            let due_display = if active.due_date.trim().is_empty() {
                                                "No deadline set".to_string()
                                            } else {
                                                active.due_date.clone()
                                            };
                                            view! {
                                                <div style="display:flex;gap:24px;flex-wrap:wrap;font-size:13px;">
                                                    <div>
                                                        <span style="color:#64748B;font-weight:700;">"Department: "</span>
                                                        <span style="color:#0F172A;font-weight:800;">{active.owner_department.clone()}</span>
                                                    </div>
                                                    <div>
                                                        <span style="color:#64748B;font-weight:700;">"Assigned Owner: "</span>
                                                        <span style="color:#0F172A;font-weight:800;">{owner_display}</span>
                                                    </div>
                                                    <div>
                                                        <span style="color:#64748B;font-weight:700;">"Target Due Date: "</span>
                                                        <span style="color:#0F172A;font-weight:800;">{due_display}</span>
                                                    </div>
                                                </div>
                                            }.into_any()
                                        }}
                                    </div>

                                    // Compliance Status & SoA (Auditor editable with Evidence Gate; Stakeholder Read-Only)
                                    <div style="margin-top:20px;padding-top:20px;border-top:1px solid #F1F5F9;">
                                        {if is_auditor {
                                            view! {
                                                <div class="ws-toggles-grid">
                                                    <div>
                                                        <div class="ws-section-title">"Audit Status (Evidence-Gated)"</div>
                                                        <div class="toggle-group" style="flex-wrap:wrap;">
                                                            <button
                                                                type="button"
                                                                class=if is_imp { "toggle-btn active" } else { "toggle-btn" }
                                                                style=if is_imp { "background:#059669;border-color:#059669;" } else { "" }
                                                                disabled=!has_approved || is_saving_control.get()
                                                                title=if has_approved { "Verified by approved evidence" } else { "Approve at least 1 evidence artifact below first" }
                                                                on:click=move |_| {
                                                                    submit_control_update(
                                                                        c_imp.clone(),
                                                                        UpdateControlRequest {
                                                                            status: Some(Some("Implemented".to_string())),
                                                                            applicability: None,
                                                                            owner_department: None,
                                                                            assigned_owner: None,
                                                                            due_date: None,
                                                                            justification: None,
                                                                            auditor_notes: None,
                                                                            actor: Some(actor_imp.clone()),
                                                                        },
                                                                        Some("Control marked Implemented (Verified)."),
                                                                    );
                                                                }
                                                            >
                                                                "Implemented"
                                                            </button>
                                                            <button
                                                                type="button"
                                                                class=if is_pend { "toggle-btn active" } else { "toggle-btn" }
                                                                style=if is_pend { "background:#D97706;border-color:#D97706;" } else { "" }
                                                                disabled=move || is_saving_control.get()
                                                                on:click=move |_| {
                                                                    submit_control_update(
                                                                        c_pend.clone(),
                                                                        UpdateControlRequest {
                                                                            status: Some(Some("Pending Review".to_string())),
                                                                            applicability: None,
                                                                            owner_department: None,
                                                                            assigned_owner: None,
                                                                            due_date: None,
                                                                            justification: None,
                                                                            auditor_notes: None,
                                                                            actor: Some(actor_pend.clone()),
                                                                        },
                                                                        None,
                                                                    );
                                                                }
                                                            >
                                                                "Pending Review"
                                                            </button>
                                                            <button
                                                                type="button"
                                                                class=if is_pol { "toggle-btn active" } else { "toggle-btn" }
                                                                style=if is_pol { "background:#005F9E;border-color:#005F9E;" } else { "" }
                                                                disabled=move || is_saving_control.get()
                                                                on:click=move |_| {
                                                                    submit_control_update(
                                                                        c_pol.clone(),
                                                                        UpdateControlRequest {
                                                                            status: Some(Some("Policy Covered".to_string())),
                                                                            applicability: None,
                                                                            owner_department: None,
                                                                            assigned_owner: None,
                                                                            due_date: None,
                                                                            justification: None,
                                                                            auditor_notes: None,
                                                                            actor: Some(actor_pol.clone()),
                                                                        },
                                                                        None,
                                                                    );
                                                                }
                                                            >
                                                                "Policy Covered"
                                                            </button>
                                                            <button
                                                                type="button"
                                                                class=if is_not { "toggle-btn active" } else { "toggle-btn" }
                                                                style=if is_not { "background:#DC2626;border-color:#DC2626;" } else { "" }
                                                                disabled=move || is_saving_control.get()
                                                                on:click=move |_| {
                                                                    submit_control_update(
                                                                        c_not.clone(),
                                                                        UpdateControlRequest {
                                                                            status: Some(Some("Not Implemented".to_string())),
                                                                            applicability: None,
                                                                            owner_department: None,
                                                                            assigned_owner: None,
                                                                            due_date: None,
                                                                            justification: None,
                                                                            auditor_notes: None,
                                                                            actor: Some(actor_not.clone()),
                                                                        },
                                                                        None,
                                                                    );
                                                                }
                                                            >
                                                                "Not Met"
                                                            </button>
                                                        </div>
                                                        {(!has_approved).then(|| view! {
                                                            <div style="margin-top:8px;font-size:11.5px;color:#B45309;font-weight:600;">
                                                                "Evidence Gate: Approve at least 1 evidence artifact below to mark Implemented."
                                                            </div>
                                                        })}
                                                    </div>

                                                    <div>
                                                        <div class="ws-section-title">"Statement of Applicability (SoA)"</div>
                                                        <div class="toggle-group">
                                                            <button
                                                                type="button"
                                                                class=if is_app { "toggle-btn active" } else { "toggle-btn" }
                                                                style=if is_app { "background:#00338D;border-color:#00338D;" } else { "" }
                                                                disabled=move || is_saving_control.get()
                                                                on:click=move |_| {
                                                                    submit_control_update(
                                                                        c_app.clone(),
                                                                        UpdateControlRequest {
                                                                            status: None,
                                                                            applicability: Some("Applicable".to_string()),
                                                                            owner_department: None,
                                                                            assigned_owner: None,
                                                                            due_date: None,
                                                                            justification: None,
                                                                            auditor_notes: None,
                                                                            actor: Some(actor_app.clone()),
                                                                        },
                                                                        None,
                                                                    );
                                                                }
                                                            >
                                                                "Applicable"
                                                            </button>
                                                            <button
                                                                type="button"
                                                                class=if is_exc { "toggle-btn active" } else { "toggle-btn" }
                                                                style=if is_exc { "background:#64748B;border-color:#64748B;" } else { "" }
                                                                disabled=move || is_saving_control.get()
                                                                on:click=move |_| {
                                                                    submit_control_update(
                                                                        c_exc.clone(),
                                                                        UpdateControlRequest {
                                                                            status: None,
                                                                            applicability: Some("Not Applicable".to_string()),
                                                                            owner_department: None,
                                                                            assigned_owner: None,
                                                                            due_date: None,
                                                                            justification: None,
                                                                            auditor_notes: None,
                                                                            actor: Some(actor_exc.clone()),
                                                                        },
                                                                        None,
                                                                    );
                                                                }
                                                            >
                                                                "Exclude (N/A)"
                                                            </button>
                                                        </div>
                                                    </div>
                                                </div>
                                            }.into_any()
                                        } else {
                                            let status_label = active.status.clone().unwrap_or_else(|| "Unassessed".to_string());
                                            view! {
                                                <div style="display:flex;align-items:center;gap:14px;flex-wrap:wrap;">
                                                    <div>
                                                        <span class="ws-section-title" style="display:inline;margin-right:8px;">"Current Audit Status:"</span>
                                                        <span class="badge-pill badge-draft" style="font-size:11.5px;">{status_label}</span>
                                                    </div>
                                                    <div>
                                                        <span class="ws-section-title" style="display:inline;margin-right:8px;">"SoA:"</span>
                                                        <span class="badge-pill badge-draft" style="font-size:11.5px;">{active.applicability.clone()}</span>
                                                    </div>
                                                    <span style="margin-left:auto;font-size:11.5px;color:#64748B;">
                                                        "Segregation of Duties: Only Internal Auditors approve Implemented status."
                                                    </span>
                                                </div>
                                            }.into_any()
                                        }}
                                    </div>
                                </div>

                                // Stakeholder Revision Alert if any evidence was Rejected
                                {(!is_auditor && !rejected_notices.is_empty()).then(|| view! {
                                    <div class="rejection-callout">
                                        <div style="font-size:13px;font-weight:800;color:#B91C1C;">
                                            "Action Required: Auditor Requested Evidence Revision"
                                        </div>
                                        {rejected_notices.into_iter().map(|r| view! {
                                            <div style="margin-top:6px;font-size:12.5px;color:#7F1D1D;">
                                                <strong>{format!("{}: ", r.filename)}</strong>
                                                <span>{if r.reviewer_comment.is_empty() { "Does not sufficiently demonstrate control implementation.".to_string() } else { r.reviewer_comment }}</span>
                                            </div>
                                        }).collect_view()}
                                    </div>
                                })}

                                // 2. AI Policy Coverage Insight
                                {is_auto.then(|| {
                                    let reasoning = active.reasoning.clone();
                                    let excerpt = active.policy_text.clone();
                                    view! {
                                        <div class="ai-insight-box">
                                            <div class="ws-section-title" style="color:#00338D;margin-bottom:6px;">
                                                <Icon kind=IconKind::AutoAwesome size=15 color="#00338D" />
                                                <span>"AI Policy Coverage Analysis (Design Only — Not Operational Proof)"</span>
                                            </div>
                                            {(!reasoning.is_empty()).then(|| view! {
                                                <p style="font-size:13px;font-weight:600;color:#1E293B;line-height:1.5;">
                                                    {reasoning}
                                                </p>
                                            })}
                                            {(!excerpt.is_empty()).then(|| view! {
                                                <div class="policy-quote-block">
                                                    <span style="font-size:10px;font-weight:800;color:#64748B;display:block;margin-bottom:4px;text-transform:uppercase;letter-spacing:0.6px;">
                                                        "Matched Policy Excerpt"
                                                    </span>
                                                    {format!("“{}”", excerpt)}
                                                </div>
                                            })}
                                        </div>
                                    }
                                })}

                                // 3. Recommended Audit Evidence (Evidence Suggestion)
                                <div class="suggestion-card">
                                    <div style="display:flex;justify-content:space-between;align-items:center;gap:12px;flex-wrap:wrap;">
                                        <div class="ws-section-title" style="color:#B45309;margin-bottom:0;">
                                            <Icon kind=IconKind::Lightbulb size=16 color="#D97706" />
                                            <span>"Recommended Audit Evidence (What Auditors Look For)"</span>
                                        </div>
                                        {is_auditor.then(|| view! {
                                            <button
                                                type="button"
                                                class="btn-secondary"
                                                style="padding:6px 12px;font-size:11.5px;"
                                                on:click=move |_| {
                                                    let cur = draft_just.get_untracked();
                                                    let next = if cur.trim().is_empty() {
                                                        suggested_for_insert.clone()
                                                    } else {
                                                        format!("{}\n\n{}", cur.trim(), suggested_for_insert.clone())
                                                    };
                                                    draft_just.set(next.clone());
                                                    submit_control_update(
                                                        c_sugg.clone(),
                                                        UpdateControlRequest {
                                                            status: None,
                                                            applicability: None,
                                                            owner_department: None,
                                                            assigned_owner: None,
                                                            due_date: None,
                                                            justification: Some(next),
                                                            auditor_notes: None,
                                                            actor: Some(actor_name.clone()),
                                                        },
                                                        Some("Inserted suggested evidence checklist into Justification."),
                                                    );
                                                }
                                            >
                                                <Icon kind=IconKind::Plus size=13 color="#00338D" />
                                                <span>"Insert into Justification"</span>
                                            </button>
                                        })}
                                    </div>

                                    <div class="suggestion-pills">
                                        {suggestion_bullets.into_iter().map(|bullet| {
                                            let capitalized = {
                                                let mut chars = bullet.chars();
                                                match chars.next() {
                                                    None => String::new(),
                                                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                                                }
                                            };
                                            view! {
                                                <div class="suggestion-bullet">
                                                    <span style="margin-top:2px;">
                                                        <Icon kind=IconKind::CheckCircle size=15 color="#D97706" />
                                                    </span>
                                                    <span>{capitalized}</span>
                                                </div>
                                            }
                                        }).collect_view()}
                                    </div>
                                </div>

                                // 4. Auditor Guidance / Request to Stakeholder
                                {if is_auditor {
                                    view! {
                                        <div class="ws-card">
                                            <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:10px;">
                                                <div class="ws-section-title" style="margin-bottom:0;">
                                                    "Auditor Instructions / Findings for Stakeholder"
                                                </div>
                                                <button
                                                    type="button"
                                                    class="btn-secondary"
                                                    style="padding:6px 12px;font-size:11.5px;"
                                                    disabled=move || is_saving_control.get()
                                                    on:click=move |_| {
                                                        submit_control_update(
                                                            c_notes.clone(),
                                                            UpdateControlRequest {
                                                                status: None,
                                                                applicability: None,
                                                                owner_department: None,
                                                                assigned_owner: None,
                                                                due_date: None,
                                                                justification: None,
                                                                auditor_notes: Some(draft_notes.get_untracked()),
                                                                actor: Some(actor_notes.clone()),
                                                            },
                                                            Some("Auditor guidance saved for stakeholder."),
                                                        );
                                                    }
                                                >
                                                    "Save Request"
                                                </button>
                                            </div>
                                            <textarea
                                                rows="3"
                                                class="policy-textarea"
                                                placeholder="Specify exact logs, exports, or screenshots needed from the control owner..."
                                                prop:value=move || draft_notes.get()
                                                on:input=move |ev| draft_notes.set(event_target_value(&ev))
                                            ></textarea>
                                        </div>
                                    }.into_any()
                                } else {
                                    (!active.auditor_notes.trim().is_empty()).then(|| view! {
                                        <div class="ws-card" style="border-color:#BFDBFE;background:#EFF6FF;">
                                            <div class="ws-section-title" style="color:#1D4ED8;margin-bottom:6px;">
                                                "Auditor Request / Guidance"
                                            </div>
                                            <p style="font-size:13.5px;color:#1E3A8A;line-height:1.55;">
                                                {active.auditor_notes.clone()}
                                            </p>
                                        </div>
                                    }).into_any()
                                }}

                                // 5. Supporting Evidence Submission & Auditor Verification Card
                                <div class="ws-card">
                                    <div>
                                        <div class="ws-section-title" style="margin-bottom:2px;">
                                            <Icon kind=IconKind::Paperclip size=15 color="#00338D" />
                                            <span>{format!("Operational Evidence Artifacts ({})", evidence_files.len())}</span>
                                        </div>
                                        <p style="font-size:12.5px;color:#64748B;">
                                            "Files are stored on the company server. Uploaded text documents are scored by AI against this control, then reviewed and approved/rejected by an Internal Auditor."
                                        </p>
                                    </div>

                                    <input
                                        node_ref=evidence_input_ref
                                        type="file"
                                        multiple
                                        accept=".pdf,.docx,.txt,.md,.csv,.json,.log,.png,.jpg,.jpeg,.webp,.xlsx,.zip"
                                        style="display:none;"
                                        on:change=move |_| {
                                            if let Some(input) = evidence_input_ref.get() {
                                                if let Some(list) = input.files() {
                                                    handle_evidence_files(c_upload_change.clone(), list);
                                                }
                                                input.set_value("");
                                            }
                                        }
                                    />

                                    <div
                                        class=move || if is_evidence_drag.get() { "evidence-upload-drop drag-over" } else { "evidence-upload-drop" }
                                        on:dragover=move |ev: ev::DragEvent| {
                                            ev.prevent_default();
                                            is_evidence_drag.set(true);
                                        }
                                        on:dragleave=move |_| is_evidence_drag.set(false)
                                        on:drop=move |ev: ev::DragEvent| {
                                            ev.prevent_default();
                                            is_evidence_drag.set(false);
                                            if let Some(dt) = ev.data_transfer() {
                                                if let Some(list) = dt.files() {
                                                    handle_evidence_files(c_upload_drop.clone(), list);
                                                }
                                            }
                                        }
                                    >
                                        <div style="display:flex;align-items:center;gap:12px;">
                                            <div style="width:38px;height:38px;border-radius:9px;background:rgba(0,51,141,0.08);display:flex;align-items:center;justify-content:center;">
                                                <Icon kind=IconKind::UploadFile size=20 color="#00338D" />
                                            </div>
                                            <div>
                                                <div style="font-size:13px;font-weight:700;color:#0F172A;">
                                                    "Drop evidence files here or click Upload Evidence"
                                                </div>
                                                <div style="font-size:11.5px;color:#64748B;">
                                                    "PDF, DOCX, TXT, CSV, JSON, LOG, PNG/JPG Screenshots, XLSX, ZIP"
                                                </div>
                                            </div>
                                        </div>

                                        <button
                                            type="button"
                                            class="btn-primary"
                                            style="padding:10px 18px;font-size:12px;"
                                            disabled=move || is_uploading_evidence.get()
                                            on:click=move |_| {
                                                if let Some(input) = evidence_input_ref.get() {
                                                    input.click();
                                                }
                                            }
                                        >
                                            {move || if is_uploading_evidence.get() {
                                                view! {
                                                    <div class="spinner"></div>
                                                    <span>"Uploading & Verifying..."</span>
                                                }.into_any()
                                            } else {
                                                view! {
                                                    <Icon kind=IconKind::UploadFile size=15 color="#ffffff" />
                                                    <span>"Upload Evidence"</span>
                                                }.into_any()
                                            }}
                                        </button>
                                    </div>

                                    {if evidence_files.is_empty() {
                                        view! { <div></div> }.into_any()
                                    } else {
                                        let cards: Vec<_> = evidence_files.into_iter().map(|att| {
                                            let ev_id = att.id.clone();
                                            let ev_id_approve = att.id.clone();
                                            let ev_id_reject = att.id.clone();
                                            let ev_id_input = att.id.clone();
                                            let ev_id_del = att.id.clone();
                                            let clause_approve = active_clause_for_cards.clone();
                                            let clause_reject = active_clause_for_cards.clone();
                                            let clause_del = active_clause_for_cards.clone();

                                            let can_delete = is_auditor || (att.submitted_by == current_user.name && att.review_status != EvidenceReviewStatus::Approved);

                                            let review_badge = match att.review_status {
                                                EvidenceReviewStatus::Approved => view! {
                                                    <span class="evidence-align-badge" style="background:#ECFDF5;color:#059669;">
                                                        "Approved"
                                                    </span>
                                                }.into_any(),
                                                EvidenceReviewStatus::PendingReview => view! {
                                                    <span class="evidence-align-badge" style="background:#FFFBEB;color:#D97706;">
                                                        "Pending Review"
                                                    </span>
                                                }.into_any(),
                                                EvidenceReviewStatus::Rejected => view! {
                                                    <span class="evidence-align-badge" style="background:#FEF2F2;color:#DC2626;">
                                                        "Rejected"
                                                    </span>
                                                }.into_any(),
                                            };

                                            let align_badge = match att.alignment_confidence {
                                                Some(c) if c >= 75 => view! {
                                                    <span class="evidence-align-badge" style="background:rgba(0,51,141,0.08);color:#00338D;">
                                                        {format!("AI Relevance: {c}%")}
                                                    </span>
                                                }.into_any(),
                                                Some(c) if c >= 55 => view! {
                                                    <span class="evidence-align-badge" style="background:#F1F5F9;color:#334155;">
                                                        {format!("AI Relevance: {c}%")}
                                                    </span>
                                                }.into_any(),
                                                Some(c) => view! {
                                                    <span class="evidence-align-badge" style="background:#FEF2F2;color:#DC2626;">
                                                        {format!("Low AI Relevance: {c}%")}
                                                    </span>
                                                }.into_any(),
                                                None => view! { <span></span> }.into_any(),
                                            };

                                            view! {
                                                <div class="evidence-file-card">
                                                    <div class="evidence-file-header">
                                                        <Icon kind=IconKind::InsertFile size=17 color="#00338D" />
                                                        <span style="font-size:13.5px;font-weight:700;color:#0F172A;">
                                                            {att.filename.clone()}
                                                        </span>
                                                        <span style="font-size:11.5px;color:#64748B;">
                                                            {format!("{} · {} ({}) · {}", format_bytes(att.size_bytes), att.submitted_by, att.submitted_department, att.uploaded_at)}
                                                        </span>
                                                        {review_badge}
                                                        {align_badge}

                                                        <div style="margin-left:auto;display:flex;align-items:center;gap:6px;">
                                                            <a
                                                                href=att.download_url.clone()
                                                                target="_blank"
                                                                class="btn-secondary"
                                                                style="padding:5px 10px;font-size:11px;text-decoration:none;"
                                                            >
                                                                <Icon kind=IconKind::Download size=13 color="#00338D" />
                                                                <span>"Download"</span>
                                                            </a>
                                                            {can_delete.then(|| view! {
                                                                <button
                                                                    type="button"
                                                                    class="icon-btn"
                                                                    title="Delete evidence"
                                                                    on:click=move |_| handle_delete_evidence(clause_del.clone(), ev_id_del.clone())
                                                                >
                                                                    <Icon kind=IconKind::Trash size=15 color="#DC2626" />
                                                                </button>
                                                            })}
                                                        </div>
                                                    </div>

                                                    <div style="margin-top:6px;font-size:12px;font-weight:600;color:#334155;">
                                                        {att.alignment_feedback.clone()}
                                                    </div>

                                                    {(!att.extracted_summary.is_empty()).then(|| view! {
                                                        <div class="evidence-summary-text">
                                                            {att.extracted_summary.clone()}
                                                        </div>
                                                    })}

                                                    {(!att.reviewer_comment.is_empty()).then(|| view! {
                                                        <div style="margin-top:8px;font-size:12px;color:#1E293B;background:#F1F5F9;padding:8px 12px;border-radius:6px;">
                                                            <strong>{format!("Reviewer ({}): ", att.reviewed_by.clone().unwrap_or_else(|| "Auditor".to_string()))}</strong>
                                                            <span>{att.reviewer_comment.clone()}</span>
                                                        </div>
                                                    })}

                                                    {is_auditor.then(|| {
                                                        let initial_comment = att.reviewer_comment.clone();
                                                        view! {
                                                            <div class="evidence-review-bar">
                                                                <input
                                                                    type="text"
                                                                    class="text-input"
                                                                    style="flex:1;padding:7px 11px;font-size:12px;"
                                                                    placeholder="Add auditor review comment (required if rejecting)..."
                                                                    prop:value=move || {
                                                                        review_comments.get().get(&ev_id).cloned().unwrap_or_else(|| initial_comment.clone())
                                                                    }
                                                                    on:input=move |ev| {
                                                                        let val = event_target_value(&ev);
                                                                        review_comments.update(|m| {
                                                                            m.insert(ev_id_input.clone(), val);
                                                                        });
                                                                    }
                                                                />
                                                                <button
                                                                    type="button"
                                                                    class="btn-approve"
                                                                    disabled=move || is_saving_control.get()
                                                                    on:click=move |_| submit_review(clause_approve.clone(), ev_id_approve.clone(), EvidenceReviewStatus::Approved)
                                                                >
                                                                    "Approve"
                                                                </button>
                                                                <button
                                                                    type="button"
                                                                    class="btn-reject"
                                                                    disabled=move || is_saving_control.get()
                                                                    on:click=move |_| submit_review(clause_reject.clone(), ev_id_reject.clone(), EvidenceReviewStatus::Rejected)
                                                                >
                                                                    "Reject"
                                                                </button>
                                                            </div>
                                                        }
                                                    })}
                                                </div>
                                            }
                                        }).collect();

                                        view! { <div>{cards}</div> }.into_any()
                                    }}
                                </div>

                                // 6. Auditor Justification & Notes
                                <div class="ws-card">
                                    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:10px;">
                                        <div class="ws-section-title" style="margin-bottom:0;">
                                            "Control Justification & Audit Conclusion"
                                        </div>
                                        {is_auditor.then(|| view! {
                                            <button
                                                type="button"
                                                class="btn-secondary"
                                                style="padding:6px 12px;font-size:11.5px;"
                                                disabled=move || is_saving_control.get()
                                                on:click=move |_| {
                                                    submit_control_update(
                                                        c_just.clone(),
                                                        UpdateControlRequest {
                                                            status: None,
                                                            applicability: None,
                                                            owner_department: None,
                                                            assigned_owner: None,
                                                            due_date: None,
                                                            justification: Some(draft_just.get_untracked()),
                                                            auditor_notes: None,
                                                            actor: Some(actor_just.clone()),
                                                        },
                                                        Some("Justification saved."),
                                                    );
                                                }
                                            >
                                                "Save Justification"
                                            </button>
                                        })}
                                    </div>
                                    {if is_auditor {
                                        view! {
                                            <textarea
                                                rows="5"
                                                class="policy-textarea"
                                                placeholder="Document control implementation conclusion, SoA exclusion rationale, or audit sampling notes..."
                                                prop:value=move || draft_just.get()
                                                on:input=move |ev| draft_just.set(event_target_value(&ev))
                                            ></textarea>
                                        }.into_any()
                                    } else {
                                        view! {
                                            <div style="font-size:13.5px;color:#334155;line-height:1.6;white-space:pre-wrap;background:#F8FAFC;padding:12px 14px;border-radius:8px;">
                                                {if active.justification.trim().is_empty() {
                                                    "No auditor justification recorded yet.".to_string()
                                                } else {
                                                    active.justification.clone()
                                                }}
                                            </div>
                                        }.into_any()
                                    }}
                                </div>
                            </div>
                        }.into_any()
                    }}
                </div>
            </div>
        </div>
    }
}
