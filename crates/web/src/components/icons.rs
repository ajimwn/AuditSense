use leptos::prelude::*;

#[allow(dead_code)]
#[derive(Clone, Copy)]
pub enum IconKind {
    VerifiedUser,
    Shield,
    HistoryToggle,
    Mail,
    Lock,
    Person,
    Visibility,
    VisibilityOff,
    Dashboard,
    Analytics,
    FactCheck,
    History,
    Notifications,
    ChevronDown,
    ChevronRight,
    ChevronLeft,
    Logout,
    Insights,
    AssignmentLate,
    ArrowForward,
    UploadFile,
    InsertFile,
    Close,
    Search,
    AutoAwesome,
    Calendar,
    Inventory,
    Camera,
    Assignment,
    Paperclip,
    Download,
    Lightbulb,
    CheckCircle,
    Trash,
    Plus,
    Refresh,
}

#[component]
pub fn Icon(
    kind: IconKind,
    #[prop(default = 20)] size: u32,
    #[prop(default = "currentColor")] color: &'static str,
) -> impl IntoView {
    let s = size.to_string();
    let path_markup = match kind {
        IconKind::VerifiedUser => view! {
            <path d="M12 2L4 5v6.09c0 5.05 3.41 9.76 8 10.91 4.59-1.15 8-5.86 8-10.91V5l-8-3zm-1.06 13.54L7.4 12l1.41-1.41 2.12 2.12 4.24-4.24 1.41 1.41-5.64 5.66z" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::Shield => view! {
            <path d="M12 2L4 5v6c0 5.55 3.84 10.74 8 12 4.16-1.26 8-6.45 8-12V5l-8-3z" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::HistoryToggle => view! {
            <path d="M12 8v5l3 2M3.05 11a9 9 0 1 1 .5 4m-.5 5v-5h5" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::Mail => view! {
            <rect x="3" y="5" width="18" height="14" rx="2" fill="none" stroke=color stroke-width="1.8"/>
            <path d="M3 7l9 6 9-6" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round"/>
        }.into_any(),
        IconKind::Lock => view! {
            <rect x="5" y="11" width="14" height="10" rx="2" fill="none" stroke=color stroke-width="1.8"/>
            <path d="M8 11V7a4 4 0 1 1 8 0v4" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round"/>
        }.into_any(),
        IconKind::Person => view! {
            <circle cx="12" cy="8" r="4" fill="none" stroke=color stroke-width="1.8"/>
            <path d="M4 20c0-4 3.6-6 8-6s8 2 8 6" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round"/>
        }.into_any(),
        IconKind::Visibility => view! {
            <path d="M2 12s3.6-6 10-6 10 6 10 6-3.6 6-10 6-10-6-10-6z" fill="none" stroke=color stroke-width="1.8"/>
            <circle cx="12" cy="12" r="2.5" fill="none" stroke=color stroke-width="1.8"/>
        }.into_any(),
        IconKind::VisibilityOff => view! {
            <path d="M3 3l18 18M10.6 10.6a2.5 2.5 0 0 0 2.8 2.8M9.9 5.2A10.7 10.7 0 0 1 12 5c6.4 0 10 7 10 7a16.8 16.8 0 0 1-3.3 4.1M6.6 6.6A17 17 0 0 0 2 12s3.6 7 10 7a10.4 10.4 0 0 0 4.4-1" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round"/>
        }.into_any(),
        IconKind::Dashboard => view! {
            <rect x="3" y="3" width="7" height="7" rx="1.5" fill="none" stroke=color stroke-width="1.8"/>
            <rect x="14" y="3" width="7" height="7" rx="1.5" fill="none" stroke=color stroke-width="1.8"/>
            <rect x="3" y="14" width="7" height="7" rx="1.5" fill="none" stroke=color stroke-width="1.8"/>
            <rect x="14" y="14" width="7" height="7" rx="1.5" fill="none" stroke=color stroke-width="1.8"/>
        }.into_any(),
        IconKind::Analytics => view! {
            <rect x="3" y="3" width="18" height="18" rx="2" fill="none" stroke=color stroke-width="1.8"/>
            <path d="M8 17v-5M12 17V7M16 17v-3" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round"/>
        }.into_any(),
        IconKind::FactCheck => view! {
            <rect x="3" y="4" width="18" height="16" rx="2" fill="none" stroke=color stroke-width="1.8"/>
            <path d="M7 9h5M7 13h4M14.5 11.5l1.5 1.5 3-3" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::History => view! {
            <path d="M3 12a9 9 0 1 0 3-6.7L3 8" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
            <path d="M3 3v5h5M12 7v5l3 2" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::Notifications => view! {
            <path d="M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9M13.7 21a2 2 0 0 1-3.4 0" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::ChevronDown => view! {
            <path d="M6 9l6 6 6-6" fill="none" stroke=color stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::ChevronRight => view! {
            <path d="M9 6l6 6-6 6" fill="none" stroke=color stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::ChevronLeft => view! {
            <path d="M15 6l-6 6 6 6" fill="none" stroke=color stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::Logout => view! {
            <path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4M16 17l5-5-5-5M21 12H9" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::Insights => view! {
            <path d="M3 17l6-6 4 4 8-8M17 7h4v4" fill="none" stroke=color stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::AssignmentLate => view! {
            <rect x="5" y="4" width="14" height="17" rx="2" fill="none" stroke=color stroke-width="1.8"/>
            <path d="M9 4V2h6v2M12 9v4M12 16h.01" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round"/>
        }.into_any(),
        IconKind::ArrowForward => view! {
            <path d="M5 12h14M13 6l6 6-6 6" fill="none" stroke=color stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::UploadFile => view! {
            <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" fill="none" stroke=color stroke-width="1.8" stroke-linejoin="round"/>
            <path d="M14 2v6h6M12 18v-6M9 15l3-3 3 3" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::InsertFile => view! {
            <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" fill="none" stroke=color stroke-width="1.8" stroke-linejoin="round"/>
            <path d="M14 2v6h6" fill="none" stroke=color stroke-width="1.8" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::Close => view! {
            <path d="M18 6L6 18M6 6l12 12" fill="none" stroke=color stroke-width="2" stroke-linecap="round"/>
        }.into_any(),
        IconKind::Search => view! {
            <circle cx="11" cy="11" r="7" fill="none" stroke=color stroke-width="2"/>
            <path d="M21 21l-4.35-4.35" fill="none" stroke=color stroke-width="2" stroke-linecap="round"/>
        }.into_any(),
        IconKind::AutoAwesome => view! {
            <path d="M12 3l1.6 4.4L18 9l-4.4 1.6L12 15l-1.6-4.4L6 9l4.4-1.6L12 3zM18.5 15l.8 2.2 2.2.8-2.2.8-.8 2.2-.8-2.2-2.2-.8 2.2-.8.8-2.2z" fill=color/>
        }.into_any(),
        IconKind::Calendar => view! {
            <rect x="3" y="4" width="18" height="17" rx="2" fill="none" stroke=color stroke-width="1.8"/>
            <path d="M16 2v4M8 2v4M3 10h18" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round"/>
        }.into_any(),
        IconKind::Inventory => view! {
            <rect x="3" y="4" width="18" height="4" rx="1" fill="none" stroke=color stroke-width="1.8"/>
            <path d="M5 8v11a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8M10 12h4" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round"/>
        }.into_any(),
        IconKind::Camera => view! {
            <path d="M23 19a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4l2-3h6l2 3h4a2 2 0 0 1 2 2z" fill="none" stroke=color stroke-width="1.8" stroke-linejoin="round"/>
            <circle cx="12" cy="13" r="4" fill="none" stroke=color stroke-width="1.8"/>
        }.into_any(),
        IconKind::Assignment => view! {
            <rect x="5" y="4" width="14" height="17" rx="2" fill="none" stroke=color stroke-width="1.8"/>
            <path d="M9 4V2h6v2M9 11h6M9 15h4" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round"/>
        }.into_any(),
        IconKind::Paperclip => view! {
            <path d="M21.44 11.05l-9.19 9.19a6 6 0 0 1-8.49-8.49l9.19-9.19a4 4 0 0 1 5.66 5.66l-9.2 9.19a2 2 0 0 1-2.83-2.83l8.49-8.48" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::Download => view! {
            <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::Lightbulb => view! {
            <path d="M9 18h6M10 22h4M12 2a7 7 0 0 0-4 12.74V17a1 1 0 0 0 1 1h6a1 1 0 0 0 1-1v-2.26A7 7 0 0 0 12 2z" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::CheckCircle => view! {
            <circle cx="12" cy="12" r="9" fill="none" stroke=color stroke-width="1.8"/>
            <path d="M8.5 12.5l2.3 2.3 4.7-4.8" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::Trash => view! {
            <path d="M3 6h18M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2m3 0v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6h14zM10 11v6M14 11v6" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
        IconKind::Plus => view! {
            <path d="M12 5v14M5 12h14" fill="none" stroke=color stroke-width="2" stroke-linecap="round"/>
        }.into_any(),
        IconKind::Refresh => view! {
            <path d="M23 4v6h-6M1 20v-6h6M3.51 9a9 9 0 0 1 14.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0 0 20.49 15" fill="none" stroke=color stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
        }.into_any(),
    };

    view! {
        <svg width=s.clone() height=s viewBox="0 0 24 24" style="display:block;flex-shrink:0;">
            {path_markup}
        </svg>
    }
}
