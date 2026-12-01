use crate::api::{analyze_workspace, format_bytes};
use crate::components::icons::{Icon, IconKind};
use crate::state::AppContext;
use auditsense_shared::WorkspaceState;
use leptos::ev;
use leptos::html;
use leptos::prelude::*;
use web_sys::File;

const SAMPLE_POLICY_TEXT: &str = "\
1. Information Security Governance & Policy: Executive management approves and publishes the Information Security Policy annually, and all employees must sign acknowledgement upon onboarding and yearly thereafter.
2. Human Resources Security: Background verification screening is completed for all candidates prior to employment. All employees and contractors complete mandatory security awareness training and quarterly phishing simulations.
3. Access Control & Authentication: Access to corporate systems follows strict role-based access control (RBAC) and least privilege, with quarterly user access reviews. Multi-factor authentication (MFA) is enforced across all SSO, VPN, and cloud accounts. Privileged administrative accounts use just-in-time (JIT) elevation and are logged continuously.
4. Cryptography & Data Protection: All confidential and PII data is encrypted at rest using AES-256 and in transit using TLS 1.3, with automated KMS cryptographic key rotation every 365 days.
5. Operations, Logging & Backup: Immutable daily backups are stored offsite and tested via full restoration drills every quarter to verify RTO and RPO targets. Centralized SIEM audit logging captures authentication, privilege changes, and firewall events with 12-month retention. Automated vulnerability scans run weekly and critical CVEs are patched within 7 days.
6. Physical & Environmental Security: Data centers and server rooms are protected by badge access entry controls, visitor escort logs, 24/7 CCTV monitoring, and UPS/backup power generators.";

#[component]
pub fn HomeScreen(
    on_analysis_complete: Callback<(WorkspaceState, usize)>,
) -> impl IntoView {
    let app_ctx = expect_context::<AppContext>();
    let is_loading = RwSignal::new(false);
    let is_dragging = RwSignal::new(false);
    let selected_files = RwSignal::new(Vec::<File>::new());
    let policy_text = RwSignal::new(String::new());
    let file_input_ref = NodeRef::<html::Input>::new();

    let add_files_from_list = move |file_list: web_sys::FileList| {
        let len = file_list.length();
        let mut added = false;
        selected_files.update(|files| {
            for i in 0..len {
                if let Some(f) = file_list.get(i) {
                    let name = f.name();
                    let lower = name.to_lowercase();
                    let supported = [".pdf", ".docx", ".txt", ".md", ".csv", ".json"]
                        .iter()
                        .any(|ext| lower.ends_with(ext));
                    if !supported {
                        continue;
                    }
                    if !files.iter().any(|existing| existing.name() == name) {
                        files.push(f);
                        added = true;
                    }
                }
            }
        });
        if added {
            policy_text.set(String::new());
        }
    };

    let on_file_change = move |_| {
        if let Some(input) = file_input_ref.get() {
            if let Some(file_list) = input.files() {
                add_files_from_list(file_list);
            }
            input.set_value("");
        }
    };

    let on_drop = move |ev: ev::DragEvent| {
        ev.prevent_default();
        is_dragging.set(false);
        if let Some(dt) = ev.data_transfer() {
            if let Some(file_list) = dt.files() {
                add_files_from_list(file_list);
            }
        }
    };

    let load_sample = move |_| {
        selected_files.set(Vec::new());
        policy_text.set(SAMPLE_POLICY_TEXT.to_string());
    };

    let word_count = move || policy_text.get().split_whitespace().count();

    let on_start_analysis = move |_| {
        let text_val = policy_text.get_untracked().trim().to_string();
        let files_val = selected_files.get_untracked();
        if files_val.is_empty() && text_val.is_empty() {
            return;
        }

        let actor = app_ctx.user.get_untracked().name;
        is_loading.set(true);
        leptos::task::spawn_local(async move {
            let result = analyze_workspace(&text_val, &files_val, &actor).await;
            is_loading.set(false);
            match result {
                Ok(resp) => {
                    on_analysis_complete.run((resp.workspace, resp.matched_count));
                }
                Err(err) => {
                    app_ctx.show_toast(format!("Analysis failed: {err}"), true);
                }
            }
        });
    };

    view! {
        <div class="analyze-container">
            <div class="analyze-card">
                <div style="display:flex;justify-content:space-between;align-items:flex-start;gap:16px;flex-wrap:wrap;margin-bottom:18px;">
                    <div>
                        <h1 class="font-manrope" style="font-size:22px;font-weight:800;color:#0F172A;">
                            "AI Policy-to-Control Mapper"
                        </h1>
                        <p class="lead-subtitle" style="margin-top:4px;">
                            "Upload internal policy documents to map ISO/IEC 27001:2022 Annex A coverage and identify which controls need stakeholder evidence."
                        </p>
                    </div>
                    <button
                        type="button"
                        class="btn-secondary"
                        on:click=load_sample
                    >
                        <Icon kind=IconKind::AutoAwesome size=15 color="#00338D" />
                        <span>"Load Sample Policy"</span>
                    </button>
                </div>

                <div class="ai-insight-box" style="margin-bottom:24px;">
                    <div style="font-size:12.5px;font-weight:700;color:#00338D;">
                        "Audit Accuracy Rule: Policy ≠ Operational Proof"
                    </div>
                    <p style="margin-top:4px;font-size:12.5px;color:#334155;line-height:1.5;">
                        "Controls matched from policy documents are flagged as Policy Covered (Evidence Pending) — never auto-marked Implemented. Stakeholders must upload operational proof and an Internal Auditor must approve it before compliance is verified."
                    </p>
                </div>

                <div>
                    <div class="section-kicker">"1. Upload Policy Documents"</div>

                    <input
                        node_ref=file_input_ref
                        type="file"
                        multiple
                        accept=".pdf,.docx,.txt,.md,.csv,.json"
                        style="display:none;"
                        on:change=on_file_change
                    />

                    <div
                        class=move || if is_dragging.get() { "upload-dropzone drag-over" } else { "upload-dropzone" }
                        on:click=move |_| {
                            if let Some(input) = file_input_ref.get() {
                                input.click();
                            }
                        }
                        on:dragover=move |ev: ev::DragEvent| {
                            ev.prevent_default();
                            is_dragging.set(true);
                        }
                        on:dragleave=move |_| is_dragging.set(false)
                        on:drop=on_drop
                    >
                        <Icon kind=IconKind::UploadFile size=38 color="#00338D" />
                        <div class="upload-title">"Drag & drop policy files here, or click to browse"</div>
                        <div class="upload-hint">"Existing uploaded evidence and auditor sign-offs in your workspace are preserved"</div>
                        <div class="format-pills-row">
                            <span class="format-pill">"PDF"</span>
                            <span class="format-pill">"DOCX"</span>
                            <span class="format-pill">"TXT"</span>
                            <span class="format-pill">"MD"</span>
                            <span class="format-pill">"CSV"</span>
                            <span class="format-pill">"JSON"</span>
                        </div>
                    </div>

                    {move || {
                        let files = selected_files.get();
                        if files.is_empty() {
                            view! { <div></div> }.into_any()
                        } else {
                            let rows: Vec<_> = files.into_iter().enumerate().map(|(idx, f)| {
                                let name = f.name();
                                let size = format_bytes(f.size() as u64);
                                view! {
                                    <div class="file-chip-row">
                                        <Icon kind=IconKind::InsertFile size=16 color="#00338D" />
                                        <span class="file-chip-name">{name}</span>
                                        <span style="font-size:11px;font-weight:700;color:#64748B;">{size}</span>
                                        <button
                                            type="button"
                                            class="icon-btn"
                                            style="padding:3px;"
                                            on:click=move |_| {
                                                selected_files.update(|list| {
                                                    if idx < list.len() {
                                                        list.remove(idx);
                                                    }
                                                });
                                            }
                                        >
                                            <Icon kind=IconKind::Close size=16 color="#64748B" />
                                        </button>
                                    </div>
                                }
                            }).collect();
                            view! {
                                <div class="selected-files-list">
                                    <div class="section-kicker">"Selected Documents"</div>
                                    {rows}
                                </div>
                            }.into_any()
                        }
                    }}
                </div>

                <div class="divider-label-row">
                    <span class="section-kicker">"2. Or Paste Policy Clauses"</span>
                    <div class="divider-line"></div>
                    <span style="font-size:11px;font-weight:700;color:#64748B;">
                        {move || format!("{} words", word_count())}
                    </span>
                </div>

                <textarea
                    rows="8"
                    class="policy-textarea"
                    placeholder="Paste your Information Security Policy, Access Control Standard, Backup Procedure, or multi-section policy text..."
                    prop:value=move || policy_text.get()
                    on:input=move |ev| {
                        let val = event_target_value(&ev);
                        if !val.is_empty() && !selected_files.get_untracked().is_empty() {
                            selected_files.set(Vec::new());
                        }
                        policy_text.set(val);
                    }
                ></textarea>

                <div style="margin-top:24px;">
                    <button
                        type="button"
                        class="btn-primary btn-full"
                        style="height:52px;"
                        disabled=move || {
                            is_loading.get()
                                || (selected_files.get().is_empty() && policy_text.get().trim().is_empty())
                        }
                        on:click=on_start_analysis
                    >
                        {move || if is_loading.get() {
                            view! {
                                <div class="spinner"></div>
                                <span>"ANALYZING WITH HYBRID BGE-LARGE ENGINE..."</span>
                            }.into_any()
                        } else {
                            view! {
                                <Icon kind=IconKind::AutoAwesome size=18 color="#ffffff" />
                                <span style="letter-spacing:0.8px;">"MAP POLICY COVERAGE TO ISO 27001"</span>
                            }.into_any()
                        }}
                    </button>
                </div>
            </div>
        </div>
    }
}
