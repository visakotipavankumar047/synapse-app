use dioxus::prelude::*;
use lucide_dioxus::{
    Bookmark, BrainCircuit, ChartNoAxesColumnIncreasing, FileText, Info, LayoutGrid, MessageSquare,
    MessagesSquare, Plug, Settings, Workflow,
};

use crate::router::Route;

pub use synapse::ui::{EmptyState, IconButton};

mod conversation_sync;
pub mod markdown;
mod palette;
pub use conversation_sync::SyncConversationsButton;
pub mod workspace;
pub use palette::{CommandPalette, HeaderSearch, SearchRequests, SidebarSearch};

#[component]
pub fn RouteIcon(route: Route, #[props(default = 17)] size: usize) -> Element {
    rsx! {
        span { class: "route-icon", aria_hidden: "true",
            match route {
                Route::Overview {} => rsx! { LayoutGrid { size, stroke_width: 2 } },
                Route::Memory {} => rsx! { FileText { size } },
                Route::Projects {} | Route::ProjectDetails { .. } => rsx! { Bookmark { size } },
                Route::Skills {} => rsx! { BrainCircuit { size } },
                Route::Conversations {} | Route::ConversationDetails { .. } => rsx! { MessagesSquare { size } },
                Route::ContextFlow {} => rsx! { Workflow { size } },
                Route::Integrations {} | Route::ProviderDetails { .. } => rsx! { Plug { size } },
                Route::Analytics {} => rsx! { ChartNoAxesColumnIncreasing { size } },
                Route::Feedback {} => rsx! { MessageSquare { size } },
                Route::Settings {} => rsx! { Settings { size } },
                Route::Help {} => rsx! { Info { size } },
            }
        }
    }
}

#[component]
pub fn PageHeader(#[props(into)] title: String, #[props(into)] description: String) -> Element {
    rsx! {
        header { class: "page-heading",
            h1 { "{title}" }
            p { "{description}" }
        }
    }
}

#[component]
pub fn Panel(title: &'static str, action: Option<Element>, children: Element) -> Element {
    rsx! {
        section { class: "panel",
            header { class: "panel-heading", h2 { "{title}" } {action} }
            {children}
        }
    }
}
