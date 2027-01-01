use dioxus::prelude::*;
use lucide_dioxus::RefreshCw;

use crate::state::{ConversationSync, ConversationSyncStatus};

#[component]
pub fn SyncConversationsButton() -> Element {
    let sync = use_context::<ConversationSync>();
    let running = matches!((sync.status)(), ConversationSyncStatus::Running);
    rsx! {
        button {
            class: "button secondary-button header-primary",
            r#type: "button",
            disabled: running,
            onclick: move |_| sync.refresh(),
            span { class: "route-icon", aria_hidden: "true", RefreshCw { size: 14 } }
            if running { "Syncing…" } else { "Sync conversations" }
        }
    }
}
