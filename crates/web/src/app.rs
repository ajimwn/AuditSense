use crate::api::load_from_storage;
use crate::screens::login::LoginScreen;
use crate::screens::main_layout::MainLayout;
use crate::state::{AppContext, CurrentUser, ToastState};
use leptos::prelude::*;
use leptos_router::components::{Redirect, Route, Router, Routes};
use leptos_router::path;

#[component]
pub fn App() -> impl IntoView {
    let saved_user = load_from_storage::<CurrentUser>("auditsense_user").unwrap_or_default();
    let toast = RwSignal::new(Option::<ToastState>::None);
    let user = RwSignal::new(saved_user);
    provide_context(AppContext { toast, user });

    view! {
        <Router>
            <Routes fallback=|| view! { <Redirect path="/login" /> }>
                <Route path=path!("/") view=|| view! { <Redirect path="/login" /> } />
                <Route path=path!("/login") view=LoginScreen />
                <Route path=path!("/main") view=MainLayout />
            </Routes>
        </Router>

        {move || toast.get().map(|t| {
            let cls = if t.is_error { "snackbar-toast error" } else { "snackbar-toast success" };
            view! { <div class=cls>{t.message}</div> }
        })}
    }
}
