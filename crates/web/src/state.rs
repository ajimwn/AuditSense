use auditsense_shared::UserRole;
use leptos::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq)]
pub struct ToastState {
    pub message: String,
    pub is_error: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CurrentUser {
    pub name: String,
    pub role: UserRole,
    pub department: String,
}

impl Default for CurrentUser {
    fn default() -> Self {
        Self {
            name: "John Auditor".to_string(),
            role: UserRole::Auditor,
            department: "Internal Audit".to_string(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct AppContext {
    pub toast: RwSignal<Option<ToastState>>,
    pub user: RwSignal<CurrentUser>,
}

impl AppContext {
    pub fn show_toast(&self, message: impl Into<String>, is_error: bool) {
        let msg = message.into();
        self.toast.set(Some(ToastState {
            message: msg.clone(),
            is_error,
        }));
        let toast_sig = self.toast;
        leptos::task::spawn_local(async move {
            gloo_timers::future::TimeoutFuture::new(3500).await;
            if let Some(current) = toast_sig.get_untracked() {
                if current.message == msg {
                    toast_sig.set(None);
                }
            }
        });
    }
}
