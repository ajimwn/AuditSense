use crate::api::save_to_storage;
use crate::components::icons::{Icon, IconKind};
use crate::state::{AppContext, CurrentUser};
use auditsense_shared::UserRole;
use leptos::ev;
use leptos::prelude::*;
use leptos_router::hooks::use_navigate;

#[component]
pub fn LoginScreen() -> impl IntoView {
    let app_ctx = expect_context::<AppContext>();
    let navigate = use_navigate();
    let initial = app_ctx.user.get_untracked();

    let selected_role = RwSignal::new(initial.role);
    let full_name = RwSignal::new(initial.name);
    let department = RwSignal::new(initial.department);
    let name_error = RwSignal::new(Option::<String>::None);

    let enter_workspace = {
        let nav = navigate.clone();
        move |name: String, role: UserRole, dept: String| {
            let trimmed = name.trim().to_string();
            if trimmed.is_empty() {
                name_error.set(Some("Please enter your name".to_string()));
                return;
            }
            name_error.set(None);
            let current = CurrentUser {
                name: trimmed,
                role,
                department: dept,
            };
            save_to_storage("auditsense_user", &current);
            app_ctx.user.set(current);
            nav("/main", Default::default());
        }
    };

    let on_submit = {
        let enter = enter_workspace.clone();
        move |ev: ev::SubmitEvent| {
            ev.prevent_default();
            enter(
                full_name.get_untracked(),
                selected_role.get_untracked(),
                department.get_untracked(),
            );
        }
    };

    let apply_preset = move |name: &'static str, role: UserRole, dept: &'static str| {
        full_name.set(name.to_string());
        selected_role.set(role);
        department.set(dept.to_string());
        enter_workspace(name.to_string(), role, dept.to_string());
    };

    view! {
        <div class="auth-split">
            <div class="auth-brand-panel auth-brand-login-bg">
                <div class="auth-brand-overlay">
                    <div class="auth-logo-row">
                        <div class="auth-logo-mark">
                            <Icon kind=IconKind::Shield size=24 color="#ffffff" />
                        </div>
                        <div class="auth-logo-lg">"AuditSense"</div>
                    </div>
                    <div class="auth-glass-card">
                        <div class="auth-glass-kicker">"INTERNAL ISO/IEC 27001:2022 AUDIT & EVIDENCE PORTAL"</div>
                        <div class="auth-glass-body">
                            "Built for internal company compliance teams and department stakeholders. Policy documents map coverage, but only Auditor-Approved operational evidence counts toward verified compliance."
                        </div>
                    </div>
                    <div class="auth-badges">
                        <div class="auth-badge-row">
                            <div class="auth-badge-icon">
                                <Icon kind=IconKind::AutoAwesome size=20 color="#ffffff" />
                            </div>
                            <span class="auth-badge-text">"AI maps Policy Coverage (never auto-marks Implemented)"</span>
                        </div>
                        <div class="auth-badge-row">
                            <div class="auth-badge-icon">
                                <Icon kind=IconKind::UploadFile size=20 color="#ffffff" />
                            </div>
                            <span class="auth-badge-text">"Stakeholders upload real operational artifacts per control"</span>
                        </div>
                        <div class="auth-badge-row">
                            <div class="auth-badge-icon">
                                <Icon kind=IconKind::VerifiedUser size=20 color="#ffffff" />
                            </div>
                            <span class="auth-badge-text">"Segregation of Duties: Internal Auditor verifies & signs off"</span>
                        </div>
                    </div>
                </div>
            </div>

            <div class="auth-form-panel">
                <div class="auth-form-box">
                    <div class="auth-mobile-logo">"AuditSense"</div>
                    <h1 class="auth-title">"Company Workspace"</h1>
                    <p class="auth-subtitle">"Select your internal role and department to continue."</p>

                    <form class="auth-fields" on:submit=on_submit novalidate>
                        <div class="field-group">
                            <label class="field-label">"1. Select Your Role"</label>
                            <div class="role-selector-grid">
                                <button
                                    type="button"
                                    class=move || if selected_role.get() == UserRole::Auditor { "role-card active" } else { "role-card" }
                                    on:click=move |_| {
                                        selected_role.set(UserRole::Auditor);
                                        department.set("Internal Audit".to_string());
                                        if full_name.get_untracked().trim().is_empty() || full_name.get_untracked() == "Sarah Chen" || full_name.get_untracked() == "Alex Tan" {
                                            full_name.set("John Auditor".to_string());
                                        }
                                    }
                                >
                                    <Icon kind=IconKind::VerifiedUser size=20 color="#00338D" />
                                    <div class="role-card-title">"Internal Auditor"</div>
                                    <div class="role-card-desc">"Analyze policies, assign owners, approve/reject evidence"</div>
                                </button>

                                <button
                                    type="button"
                                    class=move || if selected_role.get() == UserRole::Stakeholder { "role-card active" } else { "role-card" }
                                    on:click=move |_| {
                                        selected_role.set(UserRole::Stakeholder);
                                        if department.get_untracked() == "Internal Audit" {
                                            department.set("IT & Engineering".to_string());
                                        }
                                        if full_name.get_untracked() == "John Auditor" {
                                            full_name.set("Sarah Chen".to_string());
                                        }
                                    }
                                >
                                    <Icon kind=IconKind::UploadFile size=20 color="#005F9E" />
                                    <div class="role-card-title">"Stakeholder"</div>
                                    <div class="role-card-desc">"Submit control evidence, view gaps & auditor feedback"</div>
                                </button>
                            </div>
                        </div>

                        <div class="field-group">
                            <label class="field-label">"2. Staff Name"</label>
                            <div class="input-wrapper">
                                <span class="input-prefix-icon">
                                    <Icon kind=IconKind::Person size=18 color="#64748B" />
                                </span>
                                <input
                                    type="text"
                                    class="text-input with-prefix"
                                    placeholder="e.g. Sarah Chen"
                                    prop:value=move || full_name.get()
                                    on:input=move |ev| full_name.set(event_target_value(&ev))
                                />
                            </div>
                            {move || name_error.get().map(|err| view! { <div class="field-error">{err}</div> })}
                        </div>

                        <div class="field-group">
                            <label class="field-label">"3. Department"</label>
                            <select
                                class="text-input"
                                prop:value=move || department.get()
                                on:change=move |ev| department.set(event_target_value(&ev))
                            >
                                <option value="Internal Audit">"Internal Audit"</option>
                                <option value="Governance & Compliance">"Governance & Compliance"</option>
                                <option value="IT & Engineering">"IT & Engineering"</option>
                                <option value="HR & People Ops">"HR & People Ops"</option>
                                <option value="Facilities & Physical Security">"Facilities & Physical Security"</option>
                            </select>
                        </div>

                        <div style="margin-top:24px;">
                            <button type="submit" class="btn-primary btn-full">
                                <span>"ENTER COMPANY WORKSPACE"</span>
                            </button>
                        </div>

                        <div style="margin-top:24px;padding-top:20px;border-top:1px solid #E2E8F0;">
                            <div class="field-label" style="margin-bottom:10px;">"Quick Internal Presets"</div>
                            <div style="display:flex;flex-direction:column;gap:8px;">
                                <button
                                    type="button"
                                    class="btn-secondary"
                                    style="justify-content:flex-start;"
                                    on:click={
                                        let ap = apply_preset.clone();
                                        move |_| ap("John Auditor", UserRole::Auditor, "Internal Audit")
                                    }
                                >
                                    <Icon kind=IconKind::VerifiedUser size=15 color="#00338D" />
                                    <span>"John Auditor · Internal Audit (Auditor)"</span>
                                </button>
                                <button
                                    type="button"
                                    class="btn-secondary"
                                    style="justify-content:flex-start;"
                                    on:click={
                                        let ap = apply_preset.clone();
                                        move |_| ap("Sarah Chen", UserRole::Stakeholder, "IT & Engineering")
                                    }
                                >
                                    <Icon kind=IconKind::UploadFile size=15 color="#005F9E" />
                                    <span>"Sarah Chen · IT & Engineering (Stakeholder)"</span>
                                </button>
                                <button
                                    type="button"
                                    class="btn-secondary"
                                    style="justify-content:flex-start;"
                                    on:click={
                                        let ap = apply_preset.clone();
                                        move |_| ap("Alex Tan", UserRole::Stakeholder, "HR & People Ops")
                                    }
                                >
                                    <Icon kind=IconKind::UploadFile size=15 color="#005F9E" />
                                    <span>"Alex Tan · HR & People Ops (Stakeholder)"</span>
                                </button>
                            </div>
                        </div>
                    </form>
                </div>
            </div>
        </div>
    }
}
