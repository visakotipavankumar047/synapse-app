use crate::{
    components::{CommandPalette, SearchRequests},
    router::Route,
};
use dioxus::prelude::*;

mod header;
mod sidebar;
use header::DesktopHeader;
use sidebar::Sidebar;

#[component]
pub fn DesktopShell() -> Element {
    let collapsed = use_signal(|| false);
    use_context_provider(|| SearchRequests(Signal::new(0)));

    rsx! {
        div { class: "desktop-shell", "data-collapsed": collapsed(),
            a { class: "skip-link", href: "#workspace-main", "Skip to content" }
            Sidebar { collapsed: collapsed() }
            div { class: "workspace-frame",
                DesktopHeader { collapsed }
                WorkspaceContent {}
            }
            CommandPalette {}
        }
    }
}

#[component]
fn WorkspaceContent() -> Element {
    let route = use_route::<Route>();
    rsx! {
        main {
            key: "{route}",
            id: "workspace-main",
            class: "workspace-main",
            tabindex: "-1",
            div { class: "page page-enter", Outlet::<Route> {} }
        }
    }
}
