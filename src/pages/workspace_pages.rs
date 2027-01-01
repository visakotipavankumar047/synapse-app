use chrono::Utc;
use dioxus::prelude::*;
use lucide_dioxus::{
    BrainCircuit, ChartNoAxesColumnIncreasing, FileText, Info, MessageSquare, Trash,
};
use serde_json::json;
use synapse::ui::{
    close_dialog, show_dialog, use_toasts, Button, ButtonType, ButtonVariant, Dialog, InputField,
    MetricCard, SearchInput, Skeleton, SkeletonShape, StatusIndicator, ToastMessage, Tone,
};
use uuid::Uuid;

use crate::{
    components::{workspace::RecordedDate, EmptyState, PageHeader, Panel},
    database,
    handoff::{ensure_skill_installed, SYNAPSE_SKILL_MD},
    models::{MemoryKind, MemoryRecord, Provider},
    router::Route,
    state::WorkspaceRevision,
};

fn copy_text(text: String) {
    let action = document::eval(
        "const text = await dioxus.recv();
         try { await navigator.clipboard.writeText(text); } catch {}",
    );
    let _ = action.send(text);
}

#[component]
pub fn Memory() -> Element {
    const DIALOG_ID: &str = "wiki-new-memory-dialog";
    const FORM_ID: &str = "wiki-new-memory-form";

    let mut revision = use_context::<WorkspaceRevision>().0;
    let toasts = use_toasts();
    let mut search = use_signal(String::new);
    let mut title = use_signal(String::new);
    let mut content = use_signal(String::new);
    let mut kind = use_signal(|| MemoryKind::Note);
    let mut tags = use_signal(String::new);
    let mut error = use_signal(|| None::<&'static str>);

    let mut memories = use_resource(move || {
        revision.read();
        let query = search();
        database::workspace(move |db| Ok(database::MemoryRepo::list_all(db, &query)?))
    });

    rsx! {
        PageHeader { title: "Wiki", description: Route::Memory {}.description() }
        div { class: "projects-toolbar",
            div { class: "projects-search",
                SearchInput {
                    id: "wiki-search-input",
                    label: "Search wiki entries",
                    value: search(),
                    placeholder: "Search notes, facts, decisions, or tags…",
                    on_input: move |v| search.set(v),
                }
            }
            Button {
                onclick: move |_| {
                    title.set(String::new());
                    content.set(String::new());
                    tags.set(String::new());
                    kind.set(MemoryKind::Note);
                    error.set(None);
                    show_dialog(DIALOG_ID);
                },
                "New entry"
            }
        }
        Panel { title: "Workspace wiki",
            match &*memories.read() {
                Some(Ok(items)) if items.is_empty() => rsx! {
                    EmptyState {
                        icon: rsx! { FileText { size: 20 } },
                        title: if search().trim().is_empty() { "No wiki entries yet" } else { "No matching entries" },
                        description: "Save reusable decisions, architecture notes, and facts so any AI tool can recall them.",
                    }
                },
                Some(Ok(items)) => rsx! {
                    for mem in items {
                        {
                            let id = mem.id;
                            rsx! {
                                div { class: "memory-item", key: "{id}",
                                    div { class: "memory-item-head",
                                        strong { "{mem.title}" }
                                        div { class: "flex items-center gap-2",
                                            span { class: "project-chip project-chip-accent", "{mem.kind.as_str()}" }
                                            RecordedDate { timestamp: mem.updated_at.timestamp_millis() }
                                            button {
                                                class: "icon-button",
                                                r#type: "button",
                                                aria_label: "Delete {mem.title}",
                                                title: "Delete entry",
                                                onclick: move |_| {
                                                    spawn(async move {
                                                        let res = database::workspace(move |db| {
                                                            database::MemoryRepo::delete(db, id)?;
                                                            Ok(())
                                                        }).await;
                                                        if res.is_ok() {
                                                            *revision.write() += 1;
                                                            toasts.show(ToastMessage {
                                                                title: "Entry deleted".to_owned(),
                                                                detail: None,
                                                                tone: Tone::Success,
                                                            });
                                                        }
                                                    });
                                                },
                                                Trash { size: 13 }
                                            }
                                        }
                                    }
                                    if !mem.content.is_empty() {
                                        p { "{mem.content}" }
                                    }
                                    if !mem.tags.is_empty() {
                                        div { class: "memory-tags",
                                            for tag in &mem.tags {
                                                span { class: "project-chip", key: "{tag}", "{tag}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                },
                Some(Err(_)) => rsx! {
                    div { class: "dashboard-placeholder",
                        p { role: "alert", "Could not read workspace wiki entries." }
                        button { class: "button secondary-button", r#type: "button", onclick: move |_| memories.restart(), "Try again" }
                    }
                },
                None => rsx! { Skeleton { shape: SkeletonShape::Block } },
            }
        }
        Dialog {
            id: DIALOG_ID,
            title: "New wiki entry",
            description: "Save a reusable fact, decision, or note locally in SQLite.",
            class: "project-dialog",
            footer: rsx! {
                Button { variant: ButtonVariant::Secondary, onclick: move |_| close_dialog(DIALOG_ID), "Cancel" }
                Button { kind: ButtonType::Submit, form: FORM_ID, "Save entry" }
            },
            form {
                id: FORM_ID,
                class: "project-fields",
                onsubmit: move |event| {
                    event.prevent_default();
                    let t = title().trim().to_owned();
                    if t.is_empty() {
                        error.set(Some("Enter a title for this entry."));
                        return;
                    }
                    let c = content().trim().to_owned();
                    let tag_list: Vec<String> = tags()
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned)
                        .collect();
                    let now = Utc::now();
                    let record = MemoryRecord {
                        id: Uuid::new_v4(),
                        project_id: None,
                        conversation_id: None,
                        kind: kind(),
                        title: t,
                        content: c,
                        tags: tag_list,
                        created_at: now,
                        updated_at: now,
                    };
                    spawn(async move {
                        let res = database::workspace(move |db| {
                            database::MemoryRepo::upsert(db, &record)?;
                            Ok(())
                        }).await;
                        match res {
                            Ok(()) => {
                                close_dialog(DIALOG_ID);
                                *revision.write() += 1;
                                toasts.show(ToastMessage {
                                    title: "Wiki entry saved".to_owned(),
                                    detail: None,
                                    tone: Tone::Success,
                                });
                            }
                            Err(_) => error.set(Some("Could not save entry. Try again.")),
                        }
                    });
                },
                InputField {
                    id: "wiki-entry-title",
                    label: "Title",
                    value: title(),
                    on_input: move |v| title.set(v),
                    required: true,
                }
                label {
                    "Type"
                    select {
                        class: "ui-input",
                        value: kind().as_str(),
                        onchange: move |e| {
                            if let Ok(k) = e.value().parse::<MemoryKind>() {
                                kind.set(k);
                            }
                        },
                        option { value: "note", "Note" }
                        option { value: "decision", "Decision" }
                        option { value: "fact", "Fact" }
                        option { value: "preference", "Preference" }
                    }
                }
                label {
                    "Content"
                    textarea { class: "ui-input", rows: "4", value: "{content}", oninput: move |e| content.set(e.value()) }
                }
                InputField {
                    id: "wiki-entry-tags",
                    label: "Tags (comma-separated)",
                    value: tags(),
                    on_input: move |v| tags.set(v),
                    placeholder: "architecture, deployment",
                }
                if let Some(msg) = error() {
                    p { class: "ui-field-error", role: "alert", "{msg}" }
                }
            }
        }
    }
}

#[component]
pub fn Skills() -> Element {
    let toasts = use_toasts();
    let mcp_config = serde_json::to_string_pretty(&json!({
        "mcpServers": {
            "synapse": {
                "command": std::env::current_exe()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| "synapse".to_owned()),
                "args": ["mcp"]
            }
        }
    }))
    .unwrap_or_default();
    let mcp_copy = mcp_config.clone();

    let installed = use_resource(|| async move {
        let path = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .map(|h| h.join(".agents/skills/synapse/SKILL.md"));
        path.as_ref().is_some_and(|p| p.exists())
    });

    rsx! {
        PageHeader { title: "Skills", description: Route::Skills {}.description() }
        div { class: "settings-stack",
            Panel {
                title: "/synapse handoff skill",
                action: rsx! {
                    Button {
                        variant: ButtonVariant::Secondary,
                        onclick: move |_| {
                            spawn(async move {
                                let res = tokio::task::spawn_blocking(ensure_skill_installed).await;
                                match res {
                                    Ok(Ok(_)) => {
                                        toasts.show(ToastMessage {
                                            title: "Skill installed / updated".to_owned(),
                                            detail: Some("~/.agents/skills/synapse/SKILL.md".to_owned()),
                                            tone: Tone::Success,
                                        });
                                    }
                                    _ => {
                                        toasts.show(ToastMessage {
                                            title: "Could not install skill".to_owned(),
                                            detail: None,
                                            tone: Tone::Danger,
                                        });
                                    }
                                }
                            });
                        },
                        "Reinstall skill"
                    }
                },
                div { class: "settings-body",
                    div { class: "flex items-center justify-between gap-3 mb-3",
                        span { class: "conv-mono", "~/.agents/skills/synapse/SKILL.md" }
                        StatusIndicator {
                            label: if installed() == Some(true) { "Installed" } else { "Checking…" },
                            tone: if installed() == Some(true) { Tone::Success } else { Tone::Neutral },
                        }
                    }
                    pre { class: "ov-prompt-box", "{SYNAPSE_SKILL_MD}" }
                }
            }
            Panel {
                title: "Synapse MCP server",
                action: rsx! {
                    Button {
                        variant: ButtonVariant::Secondary,
                        onclick: move |_| {
                            copy_text(mcp_copy.clone());
                            toasts.show(ToastMessage {
                                title: "MCP config copied".to_owned(),
                                detail: None,
                                tone: Tone::Success,
                            });
                        },
                        "Copy JSON"
                    }
                },
                div { class: "settings-body",
                    p { "Add this block to Claude Code, Codex, Cursor, Antigravity, or Nessie to query your local Synapse SQLite database over stdio." }
                    pre { class: "ov-prompt-box", style: "margin-top: 10px;", "{mcp_config}" }
                }
            }
        }
    }
}

#[derive(Clone, PartialEq)]
struct AnalyticsData {
    projects: i64,
    conversations: i64,
    messages: i64,
    memories: i64,
    recorded_tokens: Option<i64>,
    by_provider: Vec<(String, i64)>,
}

#[component]
pub fn Analytics() -> Element {
    let revision = use_context::<WorkspaceRevision>().0;
    let mut stats = use_resource(move || {
        revision.read();
        database::workspace(|db| {
            let projects = db.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0))?;
            let (conversations, recorded_tokens): (i64, Option<i64>) = db.query_row(
                "SELECT COUNT(*), SUM(recorded_tokens) FROM conversations",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let messages = db.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))?;
            let memories = db.query_row("SELECT COUNT(*) FROM memories", [], |r| r.get(0))?;
            let mut stmt = db.prepare(
                "SELECT provider, COUNT(*) FROM conversations GROUP BY provider ORDER BY COUNT(*) DESC, provider ASC",
            )?;
            let by_provider = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(AnalyticsData {
                projects,
                conversations,
                messages,
                memories,
                recorded_tokens,
                by_provider,
            })
        })
    });

    rsx! {
        PageHeader { title: "Analytics", description: Route::Analytics {}.description() }
        match &*stats.read() {
            Some(Ok(data)) => rsx! {
                dl { class: "dashboard-metrics", aria_label: "Workspace analytics",
                    MetricCard {
                        label: "Chats",
                        value: data.conversations.to_string(),
                        detail: "Stored sessions",
                        icon: rsx! { MessageSquare { size: 16 } },
                    }
                    MetricCard {
                        label: "Messages",
                        value: data.messages.to_string(),
                        detail: "Indexed turns",
                        icon: rsx! { ChartNoAxesColumnIncreasing { size: 16 } },
                    }
                    MetricCard {
                        label: "Wiki & memories",
                        value: data.memories.to_string(),
                        detail: "Reusable entries",
                        icon: rsx! { BrainCircuit { size: 16 } },
                    }
                    MetricCard {
                        label: "Recorded tokens",
                        value: data.recorded_tokens.map(|t| t.to_string()).unwrap_or_else(|| "—".to_owned()),
                        detail: if data.recorded_tokens.is_some() { "Reported by exports" } else { "None reported yet" },
                        icon: rsx! { ChartNoAxesColumnIncreasing { size: 16 } },
                    }
                }
                Panel { title: "Chats by source",
                    if data.by_provider.is_empty() {
                        EmptyState {
                            icon: rsx! { ChartNoAxesColumnIncreasing { size: 20 } },
                            title: "No conversation data yet",
                            description: "Import exports from Sources to see real usage breakdowns here.",
                        }
                    } else {
                        ul { class: "provider-list",
                            for (provider, count) in &data.by_provider {
                                li { class: "provider-row", key: "{provider}",
                                    span { class: "provider-name", "{Provider::display_name(provider)}" }
                                    span { class: "project-chip project-chip-accent", "{count} chat(s)" }
                                }
                            }
                        }
                    }
                }
            },
            Some(Err(_)) => rsx! {
                div { class: "dashboard-notice",
                    p { role: "alert", "Could not compute workspace analytics." }
                    button { class: "button secondary-button", r#type: "button", onclick: move |_| stats.restart(), "Try again" }
                }
            },
            None => rsx! { Skeleton { shape: SkeletonShape::Block } },
        }
    }
}

#[component]
pub fn Feedback() -> Element {
    let toasts = use_toasts();
    let mut message = use_signal(String::new);

    rsx! {
        PageHeader { title: "Feedback", description: Route::Feedback {}.description() }
        div { class: "settings-stack",
            Panel { title: "Local feedback note",
                div { class: "settings-body",
                    p { "Synapse is local-first and never phones home. Save a note locally in SQLite or copy it to share with your team." }
                    textarea {
                        class: "ui-input",
                        rows: "5",
                        style: "margin-top: 12px;",
                        placeholder: "Describe a bug, feature request, or workflow idea…",
                        value: "{message}",
                        oninput: move |e| message.set(e.value()),
                    }
                    div { class: "flex items-center gap-2", style: "margin-top: 12px;",
                        Button {
                            disabled: message().trim().is_empty(),
                            onclick: move |_| {
                                let text = message().trim().to_owned();
                                spawn(async move {
                                    let res = database::workspace(move |db| {
                                        database::SettingsRepo::set(
                                            db,
                                            &format!("feedback.{}", Utc::now().timestamp_millis()),
                                            &json!({ "note": text }),
                                            Utc::now(),
                                        )?;
                                        Ok(())
                                    }).await;
                                    if res.is_ok() {
                                        message.set(String::new());
                                        toasts.show(ToastMessage {
                                            title: "Feedback saved locally".to_owned(),
                                            detail: None,
                                            tone: Tone::Success,
                                        });
                                    }
                                });
                            },
                            "Save note"
                        }
                        Button {
                            variant: ButtonVariant::Secondary,
                            disabled: message().trim().is_empty(),
                            onclick: move |_| {
                                copy_text(message());
                                toasts.show(ToastMessage {
                                    title: "Copied to clipboard".to_owned(),
                                    detail: None,
                                    tone: Tone::Success,
                                });
                            },
                            "Copy text"
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn Help() -> Element {
    rsx! {
        PageHeader { title: "Help", description: Route::Help {}.description() }
        div { class: "settings-stack",
            Panel { title: "Context handoff commands",
                dl { class: "shortcut-list",
                    div { dt { "List recent chats" } dd { code { "synapse list" } } }
                    div { dt { "List active contexts" } dd { code { "synapse projects" } } }
                    div { dt { "Export chat context" } dd { code { "synapse context <id|query>" } } }
                    div { dt { "Start local MCP server" } dd { code { "synapse mcp" } } }
                }
            }
            Panel { title: "How local-first syncing works",
                div { class: "settings-body",
                    p { "Synapse checks which AI desktop apps and CLIs are installed on this Mac, stores everything locally in SQLite, and never collects browser cookies or passwords. Use Sources to import supported .json or .jsonl exports, or connect any MCP client using the config on the Skills page." }
                }
            }
            Panel { title: "Need a fresh start?",
                div { class: "settings-body",
                    div { class: "flex items-center gap-2",
                        Info { size: 15 }
                        span { class: "conv-mono", "~/Library/Application Support/Synapse/workspace.sqlite3" }
                    }
                }
            }
        }
    }
}
