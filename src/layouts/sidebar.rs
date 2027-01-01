use dioxus::prelude::*;
use lucide_dioxus::HardDrive;

use crate::{
    app::BRAND_LOGO,
    components::{RouteIcon, SidebarSearch},
    router::Route,
    state::ConversationSync,
};

#[component]
pub fn Sidebar(collapsed: bool) -> Element {
    let current = use_route::<Route>();
    let sync = use_context::<ConversationSync>().status;
    let current_section = current.parent();
    rsx! {
        aside { class: "sidebar flex min-w-0 flex-col", id: "workspace-sidebar",
            Link { to: Route::Overview {}, class: "brand rail-trigger", aria_label: "Synapse home",
                aria_describedby: collapsed.then_some("rail-home-tip"),
                span { class: "brand-logo", aria_hidden: "true",
                    img { src: BRAND_LOGO, alt: "", class: "brand-symbol" }
                    img { src: BRAND_LOGO, alt: "", class: "brand-wordmark" }
                }
                span { class: "rail-tooltip", id: "rail-home-tip", role: "tooltip",
                    span { "Synapse home" }
                }
            }

            div { class: "sidebar-body min-h-0 flex-1 overflow-y-auto",
                SidebarSearch { collapsed }
                nav { class: "sidebar-nav", aria_label: "Workspace navigation",
                    ul { class: "nav-group grid gap-1",
                        for route in Route::WORKSPACE {
                            li { key: "{route}", SidebarLink { route, collapsed, active: current == route, current_section: current_section == Some(route) } }
                        }
                    }
                    ul { class: "nav-group grid gap-1", aria_label: "Workspace management",
                        for route in Route::SYSTEM {
                            li { key: "{route}", SidebarLink { route, collapsed, active: current == route, current_section: current_section == Some(route) } }
                        }
                    }
                }
            }

            div {
                class: "sidebar-foot-wrap",
                div {
                    class: "sidebar-foot rail-trigger",
                    tabindex: if collapsed { Some("0") } else { None },
                    role: "group",
                    aria_label: "Local workspace",
                    aria_describedby: if collapsed { "rail-status-tip" } else { "sidebar-sync-status" },
                    span { class: "route-icon", aria_hidden: "true", HardDrive { size: 17 } }
                    div { class: "sidebar-status sidebar-copy", aria_hidden: if collapsed { "true" } else { "false" },
                        strong { "Local workspace" }
                        span { id: "sidebar-sync-status", "{sync.read().label()}" }
                    }
                    span { class: "rail-tooltip", id: "rail-status-tip", role: "tooltip",
                        span { "{sync.read().label()}" }
                    }
                }
            }
        }
    }
}

#[component]
fn SidebarLink(route: Route, collapsed: bool, active: bool, current_section: bool) -> Element {
    let label = route.label();
    let tooltip_id = format!("rail-{}-tip", &route.to_string()[1..]);
    rsx! {
        Link {
            to: route,
            class: "sidebar-item rail-trigger",
            aria_current: if active { Some("page") } else { current_section.then_some("location") },
            aria_label: label,
            aria_describedby: collapsed.then_some(tooltip_id.clone()),
            RouteIcon { route }
            span { class: "sidebar-copy", aria_hidden: "true", "{label}" }
            span { class: "rail-tooltip", id: tooltip_id, role: "tooltip",
                span { "{label}" }
            }
        }
    }
}
