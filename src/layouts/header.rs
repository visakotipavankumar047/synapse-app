use dioxus::prelude::*;
use lucide_dioxus::{ArrowRight, ChevronRight, Moon, PanelLeft, Plug, RefreshCw, Sun};

use crate::{
    components::{HeaderSearch, SyncConversationsButton},
    database,
    router::Route,
    state::{apply_theme, ConversationSync, Theme, WorkspaceRevision},
};

#[component]
pub fn DesktopHeader(mut collapsed: Signal<bool>) -> Element {
    let route = use_route::<Route>();
    let toggle_label = if collapsed() {
        "Expand sidebar"
    } else {
        "Collapse sidebar"
    };

    rsx! {
        header { class: "topbar flex items-center justify-between",
            div { class: "topbar-left flex min-w-0 items-center",
                button {
                    class: "icon-button sidebar-toggle",
                    r#type: "button",
                    aria_label: toggle_label,
                    title: toggle_label,
                    aria_controls: "workspace-sidebar",
                    aria_expanded: if collapsed() { "false" } else { "true" },
                    onclick: move |_| collapsed.toggle(),
                    span { class: "route-icon", aria_hidden: "true", PanelLeft { size: 18 } }
                }
                span { class: "header-divider", aria_hidden: "true" }
                nav { class: "breadcrumb", aria_label: "Breadcrumb",
                    Link { to: Route::Overview {}, class: "breadcrumb-root", aria_label: "Local workspace overview",
                        span { class: "breadcrumb-workspace", "Local workspace" }
                        span { class: "breadcrumb-compact", "Local" }
                    }
                    span { class: "route-icon breadcrumb-chevron", aria_hidden: "true", ChevronRight { size: 13 } }
                    span { class: "breadcrumb-current", aria_current: "page", "{route.label()}" }
                }
            }
            div { class: "topbar-actions flex items-center",
                HeaderSearch {}
                ConnectionStatus {}
                ThemeToggle {}
                HeaderAction { route }
            }
        }
    }
}

#[component]
fn ConnectionStatus() -> Element {
    let revision = use_context::<WorkspaceRevision>().0;
    let sync = use_context::<ConversationSync>().status;
    let connections = use_resource(move || {
        revision.read();
        database::workspace(|db| database::connected_providers(db))
    });
    let (summary, detail) = match &*connections.read() {
        Some(Ok(providers)) => (
            format!("{} connected", providers.len()),
            format!("{} connected AI providers", providers.len()),
        ),
        Some(Err(_)) => (
            "Connection status unavailable".to_owned(),
            "Provider connection status could not be read".to_owned(),
        ),
        None => (
            "Checking connections…".to_owned(),
            "Checking provider connections".to_owned(),
        ),
    };

    rsx! {
        div { class: "header-status",
            Link {
                to: Route::Integrations {},
                class: "header-status-item header-connections",
                title: detail.clone(),
                aria_label: detail,
                span { class: "route-icon", aria_hidden: "true", Plug { size: 15 } }
                span { class: "header-status-label", aria_hidden: "true", "{summary}" }
            }
            span {
                class: "header-status-item header-sync",
                role: "img",
                aria_label: sync.read().label(),
                title: sync.read().label(),
                span { class: "route-icon", aria_hidden: "true", RefreshCw { size: 14 } }
                span { class: "header-status-label", aria_hidden: "true", "{sync.read().label()}" }
            }
        }
    }
}

#[component]
fn ThemeToggle() -> Element {
    let preference = use_context::<Signal<Option<Theme>>>();
    let mut checking_system = use_signal(|| false);

    rsx! {
        button {
            class: "icon-button theme-toggle",
            r#type: "button",
            aria_label: "Switch between light and dark themes",
            title: "Switch between light and dark themes",
            onclick: move |_| {
                let theme = preference().unwrap_or_default();
                if theme != Theme::System {
                    apply_theme(preference, theme.opposite(false));
                } else if !checking_system() {
                    checking_system.set(true);
                    spawn(async move {
                        let mut system = document::eval("dioxus.send(matchMedia('(prefers-color-scheme: dark)').matches);");
                        if let Ok(dark) = system.recv::<bool>().await {
                            if preference().unwrap_or_default() == Theme::System {
                                apply_theme(preference, Theme::System.opposite(dark));
                            }
                        }
                        checking_system.set(false);
                    });
                }
            },
            span { class: "route-icon theme-moon", aria_hidden: "true", Moon { size: 17 } }
            span { class: "route-icon theme-sun", aria_hidden: "true", Sun { size: 17 } }
        }
    }
}

#[component]
fn HeaderAction(route: Route) -> Element {
    let unavailable = match route {
        Route::Overview {} | Route::Conversations {} | Route::ConversationDetails { .. } => {
            return rsx! {
                SyncConversationsButton {}
            }
        }
        Route::Analytics {} | Route::Projects {} | Route::ProjectDetails { .. } => {
            return rsx! {
                Link { to: Route::Conversations {}, class: "button primary-button header-primary",
                    "All conversations"
                    span { class: "route-icon", aria_hidden: "true", ArrowRight { size: 14 } }
                }
            }
        }
        Route::ContextFlow {} => "Transfer context",
        Route::Memory {}
        | Route::Skills {}
        | Route::Integrations {}
        | Route::ProviderDetails { .. }
        | Route::Feedback {}
        | Route::Settings {}
        | Route::Help {} => return rsx! {},
    };

    rsx! {
        button {
            class: "button secondary-button header-primary",
            r#type: "button",
            aria_disabled: "true",
            aria_label: "{unavailable}, unavailable",
            title: "{unavailable} is unavailable in this build",
            "{unavailable}"
        }
    }
}
