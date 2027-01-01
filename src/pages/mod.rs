use dioxus::prelude::*;
use lucide_dioxus::{FolderOpen, Monitor, Moon, Sun};
use synapse::ui::{StatusIndicator, Tone};

use crate::{
    app::SEARCH_SHORTCUT,
    components::{
        workspace::ProviderList, EmptyState, PageHeader, Panel, RouteIcon, SyncConversationsButton,
    },
    database,
    integrations::{default_registry, detect_installed_tools},
    router::Route,
    state::{apply_theme, ConversationSync, ConversationSyncStatus, Theme, WorkspaceRevision},
};

mod conversations;
mod library;
mod overview;
mod records;
mod workspace_pages;

pub use conversations::Conversations;
pub use library::Projects;
pub use overview::Overview;
pub use records::{ConversationDetails, ProjectDetails, ProviderDetails};
pub use workspace_pages::{Analytics, Feedback, Help, Memory, Skills};

#[component]
fn CollectionPage(
    route: Route,
    empty_title: &'static str,
    empty_description: &'static str,
) -> Element {
    rsx! {
        PageHeader { title: route.label(), description: route.description() }
        section { class: "panel collection-panel", aria_label: route.label(),
            EmptyState {
                icon: rsx! { RouteIcon { route, size: 22 } },
                title: empty_title,
                description: empty_description,
            }
        }
    }
}

#[component]
pub fn ContextFlow() -> Element {
    rsx! { CollectionPage {
        route: Route::ContextFlow {},
        empty_title: "No context flow to show",
        empty_description: "This view will trace context from its original source to the AI sessions that use it.",
    } }
}

#[component]
pub fn Integrations() -> Element {
    let revision = use_context::<WorkspaceRevision>().0;
    let sync = use_context::<ConversationSync>();
    let mut providers = use_resource(move || {
        revision.read();
        database::workspace(|db| database::connected_providers(db))
    });
    let detected = use_resource(|| async move {
        tokio::task::spawn_blocking(detect_installed_tools)
            .await
            .unwrap_or_default()
    });
    let state = providers.read();
    let failed = matches!(&*state, Some(Err(_)));
    let connected = state
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .cloned();
    let pending = state.is_none();
    let status = sync.status.read();
    let busy = matches!(*status, ConversationSyncStatus::Running);

    rsx! {
        PageHeader {
            title: "Integrations",
            description: "Sync local AI histories and import conversation exports from your accounts.",
        }
        div { class: "settings-stack",
            Panel { title: "Conversation sync", action: rsx! { SyncConversationsButton {} },
                div { class: "settings-body", role: "status",
                    strong { "{status.label()}" }
                    if let ConversationSyncStatus::Finished(report) = &*status {
                        p { "{report.checked} sources checked · {report.unchanged} unchanged · {report.conversations_added} new conversations · {report.messages_added} messages added" }
                        if report.failures > 0 {
                            p { "{report.failures} sources could not be read or imported. Refresh to retry." }
                        }
                    }
                    p { "Codex, Claude Code, Gemini CLI, and Cursor histories are checked automatically. Use an account export for ChatGPT or Claude cloud conversations." }
                }
            }
            Panel { title: "AI tools",
                match &*detected.read() {
                    Some(tools) => rsx! {
                        ul { class: "provider-list",
                            for tool in tools {
                                {
                                    let provider = tool.id;
                                    let can_import = default_registry().get(provider).is_some();
                                    let input_id = format!("conversation-export-{provider}");
                                    rsx! {
                                        li { class: "provider-row", key: "{provider}",
                                            div { class: "dashboard-row-copy",
                                                strong { "{tool.display_name}" }
                                                span { "{tool.detail}" }
                                            }
                                            StatusIndicator {
                                                label: if tool.installed { "Installed" } else { "Not detected" },
                                                tone: if tool.installed { Tone::Info } else { Tone::Neutral },
                                            }
                                            if can_import {
                                                label {
                                                    class: "button secondary-button sync-export-picker",
                                                    "data-disabled": busy,
                                                    r#for: input_id.clone(),
                                                    FolderOpen { size: 14 }
                                                    "Import export"
                                                    input {
                                                        id: input_id,
                                                        class: "sr-only",
                                                        r#type: "file",
                                                        aria_label: "Import {tool.display_name} conversation export",
                                                        accept: if matches!(provider, "chatgpt" | "claude") { ".json,.jsonl,.zip" } else { ".json,.jsonl" },
                                                        multiple: true,
                                                        disabled: busy,
                                                        onchange: move |event| {
                                                            let paths = event.files().iter().map(|file| file.path()).collect();
                                                            sync.import(provider.to_owned(), paths);
                                                        },
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                    None => rsx! { p { class: "dashboard-placeholder", role: "status", "Checking installed AI tools…" } },
                }
            }
            Panel { title: "AI providers",
                if failed {
                    div { class: "dashboard-notice",
                        p { role: "alert", "Could not read provider connection status." }
                        button { class: "button secondary-button", r#type: "button", onclick: move |_| providers.restart(), "Try again" }
                    }
                }
                ProviderList { connected, pending }
            }
        }
    }
}

#[component]
pub fn Settings() -> Element {
    let theme = use_context::<Signal<Option<Theme>>>();

    rsx! {
        PageHeader { title: "Settings", description: Route::Settings {}.description() }
        div { class: "settings-stack",
            Panel { title: "Appearance",
                div { class: "settings-body",
                    p { id: "appearance-help", "Choose how Synapse looks on this device." }
                    fieldset { class: "theme-options", aria_label: "Color theme", aria_describedby: "appearance-help",
                        for choice in Theme::ALL {
                            label { class: "theme-option", key: "{choice.value()}",
                                input {
                                    r#type: "radio",
                                    name: "theme",
                                    checked: theme().unwrap_or_default() == choice,
                                    onchange: move |_| {
                                        apply_theme(theme, choice);
                                    }
                                }
                                span { class: "route-icon", aria_hidden: "true",
                                    match choice {
                                        Theme::System => rsx! { Monitor { size: 18 } },
                                        Theme::Light => rsx! { Sun { size: 18 } },
                                        Theme::Dark => rsx! { Moon { size: 18 } },
                                    }
                                }
                                "{choice.label()}"
                            }
                        }
                    }
                }
            }
            Panel { title: "Keyboard shortcuts",
                dl { class: "shortcut-list",
                    div { dt { "Open quick search" } dd { kbd { "{SEARCH_SHORTCUT}" } } }
                    div { dt { "Move through search results" } dd { kbd { "↑" } kbd { "↓" } } }
                    div { dt { "Open the highlighted result" } dd { kbd { "Return" } } }
                    div { dt { "Close quick search" } dd { kbd { "Esc" } } }
                }
            }
        }
    }
}
