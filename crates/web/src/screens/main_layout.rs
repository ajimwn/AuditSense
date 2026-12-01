use crate::api::{
    analyze_workspace, fetch_workspace, reset_workspace, save_to_storage,
};
use crate::components::icons::{Icon, IconKind};
use crate::screens::checklist::AuditChecklistScreen;
use crate::screens::dashboard::DashboardScreen;
use crate::screens::history::AuditHistoryScreen;
use crate::screens::home::HomeScreen;
use crate::state::AppContext;
use auditsense_shared::{
    calculate_verified_compliance_score, AuditItem, UserRole, WorkspaceState,
};
use leptos::prelude::*;
use leptos_router::hooks::use_navigate;

#[component]
pub fn MainLayout() -> impl IntoView {
    let app_ctx = expect_context::<AppContext>();
    let navigate = use_navigate();

    let initial_tab = if app_ctx.user.get_untracked().role == UserRole::Stakeholder {
        2usize
    } else {
        0usize
    };

    let selected_index = RwSignal::new(initial_tab);
    let workspace = RwSignal::new(WorkspaceState::default());
    let pending_checklist_filter = RwSignal::new(Option::<String>::None);
    let is_global_loading = RwSignal::new(false);
    let is_syncing = RwSignal::new(false);
    let dropdown_open = RwSignal::new(false);
    let notif_open = RwSignal::new(false);

    let sync_from_server = move |show_toast_on_ok: bool| {
        is_syncing.set(true);
        leptos::task::spawn_local(async move {
            let res = fetch_workspace().await;
            is_syncing.set(false);
            match res {
                Ok(ws) => {
                    workspace.set(ws);
                    if show_toast_on_ok {
                        app_ctx.show_toast("Synced latest company workspace state.", false);
                    }
                }
                Err(err) => {
                    app_ctx.show_toast(format!("Sync failed: {err}"), true);
                }
            }
        });
    };

    // Load shared workspace from server on mount
    Effect::new(move |_| {
        sync_from_server(false);
    });

    let handle_analysis_complete = Callback::new(move |(ws, matched_count): (WorkspaceState, usize)| {
        workspace.set(ws);
        selected_index.set(2);
        pending_checklist_filter.set(None);
        app_ctx.show_toast(
            format!("AI mapped {matched_count} controls as Policy Covered (evidence pending)."),
            false,
        );
    });

    let handle_reanalyze = Callback::new(move |text: String| {
        is_global_loading.set(true);
        let actor = app_ctx.user.get_untracked().name;
        leptos::task::spawn_local(async move {
            let res = analyze_workspace(&text, &[], &actor).await;
            is_global_loading.set(false);
            match res {
                Ok(resp) => {
                    handle_analysis_complete.run((resp.workspace, resp.matched_count));
                }
                Err(e) => {
                    app_ctx.show_toast(format!("Re-analysis failed: {e}"), true);
                }
            }
        });
    });

    let handle_load_audit = Callback::new(move |historical_items: Vec<AuditItem>| {
        workspace.update(|ws| ws.items = historical_items);
        selected_index.set(2);
        app_ctx.show_toast("Loaded archived snapshot into Checklist view.", false);
    });

    let handle_navigation = Callback::new(move |(index, filter): (usize, Option<String>)| {
        selected_index.set(index);
        if index == 2 {
            pending_checklist_filter.set(filter);
        }
    });

    let on_reset_workspace = move |_| {
        dropdown_open.set(false);
        is_global_loading.set(true);
        leptos::task::spawn_local(async move {
            let res = reset_workspace().await;
            is_global_loading.set(false);
            match res {
                Ok(ws) => {
                    workspace.set(ws);
                    pending_checklist_filter.set(None);
                    app_ctx.show_toast(
                        "Workspace reset to clean ISO/IEC 27001:2022 baseline.",
                        false,
                    );
                }
                Err(e) => app_ctx.show_toast(format!("Reset failed: {e}"), true),
            }
        });
    };

    let on_switch_role = move |_| {
        dropdown_open.set(false);
        let next = app_ctx.user.with_untracked(|u| {
            let mut updated = u.clone();
            if updated.role == UserRole::Auditor {
                updated.role = UserRole::Stakeholder;
                if updated.department == "Internal Audit" {
                    updated.department = "IT & Engineering".to_string();
                }
                if updated.name == "John Auditor" {
                    updated.name = "Sarah Chen".to_string();
                }
            } else {
                updated.role = UserRole::Auditor;
                updated.department = "Internal Audit".to_string();
                if updated.name == "Sarah Chen" {
                    updated.name = "John Auditor".to_string();
                }
            }
            updated
        });
        let target_tab = if next.role == UserRole::Stakeholder { 2 } else { 0 };
        let role_label = if next.role == UserRole::Auditor {
            "Internal Auditor"
        } else {
            "Stakeholder"
        };
        save_to_storage("auditsense_user", &next);
        app_ctx.user.set(next);
        selected_index.set(target_tab);
        app_ctx.show_toast(format!("Switched active view to {role_label}."), false);
    };

    let nav_logout = move |_| {
        dropdown_open.set(false);
        navigate("/login", Default::default());
    };

    let verified_score = move || calculate_verified_compliance_score(&workspace.get().items);
    let pending_review_count = move || {
        workspace
            .get()
            .items
            .iter()
            .filter(|i| i.has_pending_evidence())
            .count()
    };

    view! {
        <div class="app-shell">
            <header class="app-bar">
                <div class="app-bar-left">
                    <div
                        class="brand-group"
                        on:click=move |_| selected_index.set(0)
                    >
                        <div class="brand-icon-box">
                            <Icon kind=IconKind::Shield size=19 color="#ffffff" />
                        </div>
                        <span class="brand-wordmark">"AuditSense"</span>
                        <span class="iso-version-pill">"ISO 27001:2022"</span>
                    </div>

                    <nav class="desktop-nav">
                        {move || {
                            let role = app_ctx.user.get().role;
                            if role == UserRole::Auditor {
                                view! {
                                    <>
                                        <button
                                            type="button"
                                            class=move || if selected_index.get() == 0 { "nav-tab-btn active" } else { "nav-tab-btn" }
                                            on:click=move |_| selected_index.set(0)
                                        >
                                            <Icon kind=IconKind::Dashboard size=16 color="currentColor" />
                                            <span>"Dashboard"</span>
                                        </button>
                                        <button
                                            type="button"
                                            class=move || if selected_index.get() == 1 { "nav-tab-btn active" } else { "nav-tab-btn" }
                                            on:click=move |_| selected_index.set(1)
                                        >
                                            <Icon kind=IconKind::AutoAwesome size=16 color="currentColor" />
                                            <span>"AI Policy Analyzer"</span>
                                        </button>
                                        <button
                                            type="button"
                                            class=move || if selected_index.get() == 2 { "nav-tab-btn active" } else { "nav-tab-btn" }
                                            on:click=move |_| selected_index.set(2)
                                        >
                                            <Icon kind=IconKind::FactCheck size=16 color="currentColor" />
                                            <span>"Audit Checklist"</span>
                                            {move || {
                                                let p = pending_review_count();
                                                (p > 0).then(|| view! {
                                                    <span class="nav-count-pill" style="background:#FFFBEB;color:#D97706;">
                                                        {format!("{p} pending")}
                                                    </span>
                                                })
                                            }}
                                        </button>
                                        <button
                                            type="button"
                                            class=move || if selected_index.get() == 3 { "nav-tab-btn active" } else { "nav-tab-btn" }
                                            on:click=move |_| selected_index.set(3)
                                        >
                                            <Icon kind=IconKind::History size=16 color="currentColor" />
                                            <span>"Audit History"</span>
                                            {move || {
                                                let len = workspace.get().history.len();
                                                (len > 0).then(|| view! {
                                                    <span class="nav-count-pill">{len.to_string()}</span>
                                                })
                                            }}
                                        </button>
                                    </>
                                }.into_any()
                            } else {
                                view! {
                                    <>
                                        <button
                                            type="button"
                                            class=move || if selected_index.get() == 2 { "nav-tab-btn active" } else { "nav-tab-btn" }
                                            on:click=move |_| selected_index.set(2)
                                        >
                                            <Icon kind=IconKind::UploadFile size=16 color="currentColor" />
                                            <span>"Evidence Portal"</span>
                                        </button>
                                        <button
                                            type="button"
                                            class=move || if selected_index.get() == 0 { "nav-tab-btn active" } else { "nav-tab-btn" }
                                            on:click=move |_| selected_index.set(0)
                                        >
                                            <Icon kind=IconKind::Dashboard size=16 color="currentColor" />
                                            <span>"Compliance Overview"</span>
                                        </button>
                                    </>
                                }.into_any()
                            }
                        }}
                    </nav>
                </div>

                <div class="app-bar-right">
                    <div class="header-score-pill" title="Only controls with Auditor-Approved evidence count as Verified">
                        <span class="legend-dot" style="background:#059669;margin-right:0;"></span>
                        <span>{move || format!("Verified: {}%", verified_score())}</span>
                    </div>

                    <button
                        type="button"
                        class="btn-secondary"
                        style="padding:6px 10px;font-size:11.5px;"
                        title="Refresh shared company workspace from server"
                        disabled=move || is_syncing.get()
                        on:click=move |_| sync_from_server(true)
                    >
                        <Icon kind=IconKind::Refresh size=14 color="#00338D" />
                        <span>{move || if is_syncing.get() { "Syncing..." } else { "Sync" }}</span>
                    </button>

                    <div class="profile-dropdown-wrap">
                        <button
                            type="button"
                            class="icon-btn"
                            title="Shared Activity Log"
                            on:click=move |_| {
                                dropdown_open.set(false);
                                notif_open.update(|v| *v = !*v);
                            }
                        >
                            <Icon kind=IconKind::Notifications size=20 color="#64748B" />
                            {move || (!workspace.get().activity.is_empty()).then(|| view! {
                                <span class="notif-dot"></span>
                            })}
                        </button>

                        {move || notif_open.get().then(|| {
                            let list = workspace.get().activity;
                            view! {
                                <div class="dropdown-menu notif-popover">
                                    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:8px;padding-bottom:6px;border-bottom:1px solid #F1F5F9;">
                                        <span style="font-size:12px;font-weight:800;color:#0F172A;">"Company Audit Activity"</span>
                                        <span style="font-size:10.5px;color:#64748B;">{format!("{} events", list.len())}</span>
                                    </div>
                                    {if list.is_empty() {
                                        view! {
                                            <div style="padding:16px 8px;text-align:center;font-size:12px;color:#64748B;">
                                                "No activity recorded yet."
                                            </div>
                                        }.into_any()
                                    } else {
                                        let items: Vec<_> = list.into_iter().take(7).map(|n| view! {
                                            <div style="padding:8px 6px;border-bottom:1px solid #F8FAFC;">
                                                <div style="display:flex;justify-content:space-between;font-size:12px;font-weight:700;color:#0F172A;gap:8px;">
                                                    <span>{n.title}</span>
                                                    <span style="font-size:10px;color:#94A3B8;white-space:nowrap;">{n.timestamp}</span>
                                                </div>
                                                <div style="font-size:11.5px;color:#475569;margin-top:2px;">{n.detail}</div>
                                                <div style="font-size:10px;color:#005F9E;font-weight:700;margin-top:2px;">{format!("By {}", n.actor)}</div>
                                            </div>
                                        }).collect();
                                        view! { <div style="max-height:320px;overflow-y:auto;">{items}</div> }.into_any()
                                    }}
                                </div>
                            }
                        })}
                    </div>

                    <div class="profile-dropdown-wrap">
                        <button
                            type="button"
                            class="profile-chip"
                            on:click=move |_| {
                                notif_open.set(false);
                                dropdown_open.update(|v| *v = !*v);
                            }
                        >
                            <div class="profile-avatar-sm">
                                <Icon kind=IconKind::Person size=14 color="#00338D" />
                            </div>
                            <div style="text-align:left;line-height:1.15;">
                                <div class="profile-chip-name">{move || app_ctx.user.get().name}</div>
                                <div style="font-size:10px;font-weight:700;color:#64748B;">
                                    {move || {
                                        let u = app_ctx.user.get();
                                        let r = if u.role == UserRole::Auditor { "Auditor" } else { "Stakeholder" };
                                        format!("{r} · {}", u.department)
                                    }}
                                </div>
                            </div>
                            <Icon kind=IconKind::ChevronDown size=15 color="#64748B" />
                        </button>

                        {move || dropdown_open.get().then(|| {
                            let is_auditor = app_ctx.user.get().role == UserRole::Auditor;
                            view! {
                                <div class="dropdown-menu">
                                    <button
                                        type="button"
                                        class="dropdown-item"
                                        on:click=on_switch_role
                                    >
                                        <Icon kind=IconKind::Refresh size=16 color="#005F9E" />
                                        <span>
                                            {if is_auditor { "Switch to Stakeholder" } else { "Switch to Internal Auditor" }}
                                        </span>
                                    </button>
                                    {is_auditor.then(|| view! {
                                        <button
                                            type="button"
                                            class="dropdown-item"
                                            on:click=on_reset_workspace
                                        >
                                            <Icon kind=IconKind::Trash size=16 color="#D97706" />
                                            <span>"Reset Workspace"</span>
                                        </button>
                                    })}
                                    <button
                                        type="button"
                                        class="dropdown-item danger"
                                        on:click=nav_logout.clone()
                                    >
                                        <Icon kind=IconKind::Logout size=16 color="#DC2626" />
                                        <span>"Change User / Sign Out"</span>
                                    </button>
                                </div>
                            }
                        })}
                    </div>
                </div>
            </header>

            <main class="main-content">
                {move || {
                    let role = app_ctx.user.get().role;
                    let idx = selected_index.get();
                    match (role, idx) {
                        (_, 0) => view! {
                            <DashboardScreen
                                workspace=workspace
                                on_navigate=handle_navigation
                            />
                        }.into_any(),
                        (UserRole::Auditor, 1) => view! {
                            <HomeScreen on_analysis_complete=handle_analysis_complete />
                        }.into_any(),
                        (UserRole::Auditor, 3) => view! {
                            <AuditHistoryScreen
                                workspace=workspace
                                on_load_audit=handle_load_audit
                                on_reanalyze=handle_reanalyze
                            />
                        }.into_any(),
                        _ => view! {
                            <AuditChecklistScreen
                                workspace=workspace
                                pending_filter=pending_checklist_filter
                            />
                        }.into_any(),
                    }
                }}
            </main>

            <nav class="mobile-bottom-nav">
                {move || {
                    let role = app_ctx.user.get().role;
                    if role == UserRole::Auditor {
                        view! {
                            <>
                                <button
                                    type="button"
                                    class=move || if selected_index.get() == 0 { "mobile-nav-btn active" } else { "mobile-nav-btn" }
                                    on:click=move |_| selected_index.set(0)
                                >
                                    <Icon kind=IconKind::Dashboard size=19 color="currentColor" />
                                    <span>"DASHBOARD"</span>
                                </button>
                                <button
                                    type="button"
                                    class=move || if selected_index.get() == 1 { "mobile-nav-btn active" } else { "mobile-nav-btn" }
                                    on:click=move |_| selected_index.set(1)
                                >
                                    <Icon kind=IconKind::AutoAwesome size=19 color="currentColor" />
                                    <span>"ANALYZE"</span>
                                </button>
                                <button
                                    type="button"
                                    class=move || if selected_index.get() == 2 { "mobile-nav-btn active" } else { "mobile-nav-btn" }
                                    on:click=move |_| selected_index.set(2)
                                >
                                    <Icon kind=IconKind::FactCheck size=19 color="currentColor" />
                                    <span>"CHECKLIST"</span>
                                </button>
                                <button
                                    type="button"
                                    class=move || if selected_index.get() == 3 { "mobile-nav-btn active" } else { "mobile-nav-btn" }
                                    on:click=move |_| selected_index.set(3)
                                >
                                    <Icon kind=IconKind::History size=19 color="currentColor" />
                                    <span>"HISTORY"</span>
                                </button>
                            </>
                        }.into_any()
                    } else {
                        view! {
                            <>
                                <button
                                    type="button"
                                    class=move || if selected_index.get() == 2 { "mobile-nav-btn active" } else { "mobile-nav-btn" }
                                    on:click=move |_| selected_index.set(2)
                                >
                                    <Icon kind=IconKind::UploadFile size=19 color="currentColor" />
                                    <span>"EVIDENCE"</span>
                                </button>
                                <button
                                    type="button"
                                    class=move || if selected_index.get() == 0 { "mobile-nav-btn active" } else { "mobile-nav-btn" }
                                    on:click=move |_| selected_index.set(0)
                                >
                                    <Icon kind=IconKind::Dashboard size=19 color="currentColor" />
                                    <span>"OVERVIEW"</span>
                                </button>
                            </>
                        }.into_any()
                    }
                }}
            </nav>

            {move || is_global_loading.get().then(|| view! {
                <div class="global-loading-overlay">
                    <div class="loading-modal-card">
                        <div class="spinner-blue"></div>
                        <span>"Updating shared ISO 27001 workspace..."</span>
                    </div>
                </div>
            })}
        </div>
    }
}
