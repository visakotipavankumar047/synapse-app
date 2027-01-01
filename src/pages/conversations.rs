use dioxus::prelude::*;
use lucide_dioxus::{Bookmark, Download, FileText, FolderClosed, MessagesSquare, Plug, Terminal};
use synapse::ui::{
    use_toasts, Button, ButtonVariant, SearchInput, Skeleton, SkeletonShape, ToastMessage, Tone,
};

use crate::{
    components::{
        markdown::MarkdownView,
        workspace::{PanelLink, RecordedDate},
        EmptyState,
    },
    database,
    models::{ConversationDetailData, ConversationFilter, ConversationListItem, Provider},
    router::Route,
    state::WorkspaceRevision,
};

const LIST_PAGE_SIZE: usize = 30;
const MSG_PAGE_SIZE: usize = 40;

fn trigger_download(filename: String, content: String, mime: &str) {
    let action = document::eval(
        "const [name, content, mime] = await dioxus.recv();
         const blob = new Blob([content], { type: mime });
         const url = URL.createObjectURL(blob);
         const link = document.createElement('a');
         link.href = url;
         link.download = name;
         document.body.appendChild(link);
         link.click();
         link.remove();
         setTimeout(() => URL.revokeObjectURL(url), 1000);",
    );
    let _ = action.send((filename, content, mime.to_owned()));
}

fn provider_options(extra: &[String]) -> Vec<(String, String)> {
    let mut list: Vec<(String, String)> = Provider::ALL
        .into_iter()
        .map(|p| (p.id().to_owned(), p.label().to_owned()))
        .collect();
    for id in extra {
        if id.parse::<Provider>().is_err() && !list.iter().any(|(existing, _)| existing == id) {
            list.push((id.clone(), id.clone()));
        }
    }
    list
}

#[component]
pub fn Conversations() -> Element {
    let mut revision = use_context::<WorkspaceRevision>().0;
    let toasts = use_toasts();

    let mut search = use_signal(String::new);
    let mut provider_filter = use_signal(|| None::<String>);
    let mut bookmarked_only = use_signal(|| false);
    let mut cursors = use_signal(|| vec![None::<(i64, i64)>]);
    let mut selected_id = use_signal(|| None::<i64>);
    let mut msg_offset = use_signal(|| 0usize);
    let mut busy = use_signal(|| false);

    let list_res = use_resource(move || {
        revision.read();
        let before = cursors.read().last().copied().flatten();
        let filter = ConversationFilter {
            search: search(),
            provider: provider_filter(),
            bookmarked_only: bookmarked_only(),
        };
        database::workspace(move |db| {
            let (rows, next) =
                database::ConversationRepo::list_filtered(db, &filter, before, LIST_PAGE_SIZE)?;
            let providers = database::ConversationRepo::list_providers(db)?;
            let connected = database::connected_providers(db)?;
            Ok((before, rows, next, providers, connected))
        })
    });

    let detail_res = use_resource(move || {
        revision.read();
        let id = selected_id();
        let offset = msg_offset();
        async move {
            let Some(id) = id else {
                return Ok(None);
            };
            database::workspace(move |db| {
                Ok(database::ConversationRepo::details(
                    db,
                    id,
                    MSG_PAGE_SIZE,
                    offset,
                )?)
            })
            .await
        }
    });

    let current_cursor = cursors.read().last().copied().flatten();

    let mut toggle_bookmark = move |id: i64, next: bool| {
        if busy() {
            return;
        }
        busy.set(true);
        spawn(async move {
            let res = database::workspace(move |db| {
                database::ConversationRepo::set_bookmarked(db, id, next)?;
                Ok(())
            })
            .await;
            busy.set(false);
            if res.is_ok() {
                *revision.write() += 1;
            } else {
                toasts.show(ToastMessage {
                    title: "Could not update bookmark".to_owned(),
                    detail: Some("Please try again.".to_owned()),
                    tone: Tone::Danger,
                });
            }
        });
    };

    let mut assign_project = move |conv_id: i64, project_id: Option<i64>| {
        if busy() {
            return;
        }
        busy.set(true);
        spawn(async move {
            let res = database::workspace(move |db| {
                database::ProjectRepo::assign_conversation(db, conv_id, project_id)?;
                Ok(())
            })
            .await;
            busy.set(false);
            if res.is_ok() {
                *revision.write() += 1;
                toasts.show(ToastMessage {
                    title: "Project assignment updated".to_owned(),
                    detail: None,
                    tone: Tone::Success,
                });
            } else {
                toasts.show(ToastMessage {
                    title: "Could not update project".to_owned(),
                    detail: Some("Please try again.".to_owned()),
                    tone: Tone::Danger,
                });
            }
        });
    };

    let export_conv = move |conv_id: i64, as_json: bool| {
        spawn(async move {
            let res = database::workspace(move |db| {
                if as_json {
                    Ok(database::ConversationRepo::export_json(db, conv_id)?)
                } else {
                    Ok(database::ConversationRepo::export_markdown(db, conv_id)?)
                }
            })
            .await;
            match res {
                Ok(Some(content)) => {
                    let (ext, mime) = if as_json {
                        ("json", "application/json")
                    } else {
                        ("md", "text/markdown")
                    };
                    trigger_download(
                        format!("synapse-conversation-{conv_id}.{ext}"),
                        content,
                        mime,
                    );
                    toasts.show(ToastMessage {
                        title: format!("Exported as {}", ext.to_uppercase()),
                        detail: None,
                        tone: Tone::Success,
                    });
                }
                _ => {
                    toasts.show(ToastMessage {
                        title: "Export failed".to_owned(),
                        detail: Some("Could not read conversation for export.".to_owned()),
                        tone: Tone::Danger,
                    });
                }
            }
        });
    };

    let list_view = match &*list_res.read() {
        Some(Ok((before, rows, next, stored_providers, connected))) => {
            let options = provider_options(stored_providers);
            let loading = *before != current_cursor;
            let at_start = cursors.read().len() == 1;
            let next_cursor = *next;
            let has_filters =
                !search().trim().is_empty() || provider_filter().is_some() || bookmarked_only();

            rsx! {
                div { class: "conv-left-controls",
                    SearchInput {
                        id: "conv-search-input",
                        label: "Search conversations",
                        value: search(),
                        placeholder: "Search sessions…",
                        on_input: move |val| {
                            search.set(val);
                            cursors.set(vec![None]);
                        },
                    }
                    div { class: "conv-filter-row",
                        select {
                            class: "conv-select",
                            aria_label: "Filter by AI provider",
                            value: provider_filter().unwrap_or_default(),
                            onchange: move |e| {
                                let v = e.value();
                                provider_filter.set((!v.is_empty()).then_some(v));
                                cursors.set(vec![None]);
                            },
                            option { value: "", "All providers" }
                            for (id, label) in options {
                                {
                                    let status = if connected.iter().any(|c| c == &id) {
                                        " (connected)"
                                    } else {
                                        ""
                                    };
                                    rsx! { option { key: "{id}", value: "{id}", "{label}{status}" } }
                                }
                            }
                        }
                        button {
                            class: "conv-bookmark-filter",
                            r#type: "button",
                            aria_label: "Filter bookmarked conversations",
                            aria_pressed: if bookmarked_only() { "true" } else { "false" },
                            title: "Show bookmarked only",
                            onclick: move |_| {
                                bookmarked_only.toggle();
                                cursors.set(vec![None]);
                            },
                            Bookmark { size: 14 }
                        }
                    }
                }

                if rows.is_empty() {
                    div { class: "conv-list-empty",
                        EmptyState {
                            icon: rsx! { MessagesSquare { size: 18 } },
                            title: if has_filters { "No matching sessions" } else { "No conversations yet" },
                            description: if has_filters {
                                "Try another query or reset filters."
                            } else {
                                "Synapse checks local AI histories automatically. Use Sync conversations to check again or import a cloud export in Integrations."
                            },
                        }
                    }
                } else {
                    ul { class: "conv-list", role: "listbox", aria_label: "Conversations",
                        for item in rows {
                            {
                                let conv_id = item.conversation.id;
                                let is_selected = selected_id() == Some(conv_id);
                                rsx! {
                                    ConversationRowItem {
                                        key: "{conv_id}",
                                        item: item.clone(),
                                        selected: is_selected,
                                        on_select: move |_| {
                                            selected_id.set(Some(conv_id));
                                            msg_offset.set(0);
                                        },
                                    }
                                }
                            }
                        }
                    }
                    div { class: "history-pagination",
                        button {
                            class: "button secondary-button",
                            r#type: "button",
                            aria_disabled: if loading || at_start { "true" } else { "false" },
                            onclick: move |_| {
                                if loading || at_start { return; }
                                let mut c = cursors.write();
                                if c.len() > 1 { c.pop(); }
                            },
                            "Newer"
                        }
                        span { role: "status", "Page {cursors.read().len()}" }
                        button {
                            class: "button secondary-button",
                            r#type: "button",
                            aria_disabled: if loading || next_cursor.is_none() { "true" } else { "false" },
                            onclick: move |_| {
                                if loading { return; }
                                if let Some(n) = next_cursor {
                                    cursors.write().push(Some(n));
                                }
                            },
                            "Older"
                        }
                    }
                }
            }
        }
        Some(Err(_)) => rsx! {
            div { class: "dashboard-placeholder",
                p { role: "alert", "Could not read conversation history." }
            }
        },
        None => rsx! {
            div { class: "conv-left-loading",
                p { class: "sr-only", role: "status", "Loading conversations…" }
                for i in 0..5 {
                    Skeleton { key: "{i}", shape: SkeletonShape::Block }
                }
            }
        },
    };

    let center_and_right = match &*detail_res.read() {
        Some(Ok(Some(detail))) => {
            let conv_id = detail.conversation.id;
            let is_bookmarked = detail.conversation.bookmarked;
            let offset = msg_offset();
            let total = detail.total_messages as usize;
            let has_prev = offset > 0;
            let has_next = offset + detail.messages.len() < total;
            let detail_cloned = detail.clone();

            rsx! {
                section { class: "conv-center", aria_label: "Conversation history",
                    header { class: "conv-detail-header",
                        div { class: "conv-detail-title",
                            h2 { "{detail.conversation.title}" }
                            div { class: "conv-detail-sub",
                                span { class: "project-chip project-chip-accent",
                                    "{Provider::display_name(&detail.conversation.provider)}"
                                }
                                if let Some(ref project) = detail.conversation.project {
                                    span { class: "project-chip", "{project}" }
                                }
                                span { class: "recorded-date", "{detail.total_messages} messages" }
                            }
                        }
                        div { class: "conv-detail-actions",
                            button {
                                class: "icon-button",
                                r#type: "button",
                                aria_label: if is_bookmarked { "Remove bookmark" } else { "Bookmark conversation" },
                                aria_pressed: if is_bookmarked { "true" } else { "false" },
                                title: if is_bookmarked { "Remove bookmark" } else { "Bookmark" },
                                disabled: busy(),
                                onclick: move |_| toggle_bookmark(conv_id, !is_bookmarked),
                                Bookmark { size: 15 }
                            }
                            Button {
                                variant: ButtonVariant::Secondary,
                                onclick: move |_| export_conv(conv_id, false),
                                Download { size: 13 }
                                "MD"
                            }
                            Button {
                                variant: ButtonVariant::Secondary,
                                onclick: move |_| export_conv(conv_id, true),
                                Download { size: 13 }
                                "JSON"
                            }
                        }
                    }

                    div { class: "conv-messages",
                        if detail.messages.is_empty() {
                            EmptyState {
                                icon: rsx! { MessagesSquare { size: 20 } },
                                title: "No stored messages",
                                description: "This session record does not contain individual messages yet.",
                            }
                        } else {
                            if has_prev {
                                div { class: "conv-msg-pager",
                                    Button {
                                        variant: ButtonVariant::Secondary,
                                        onclick: move |_| msg_offset.set(offset.saturating_sub(MSG_PAGE_SIZE)),
                                        "Previous messages"
                                    }
                                }
                            }
                            for msg in &detail.messages {
                                {
                                    let msg_id = msg.id;
                                    let msg_attachments: Vec<_> = detail
                                        .attachments
                                        .iter()
                                        .filter(|a| a.message_id == msg_id)
                                        .collect();
                                    let msg_tools: Vec<_> = detail
                                        .tool_calls
                                        .iter()
                                        .filter(|t| t.message_id == msg_id)
                                        .collect();
                                    rsx! {
                                        article {
                                            key: "{msg_id}",
                                            class: "conv-message",
                                            "data-role": msg.role.as_str(),
                                            header { class: "conv-message-head",
                                                span { class: "conv-role-badge", "{msg.role.as_str()}" }
                                                RecordedDate { timestamp: msg.created_at.timestamp_millis() }
                                            }
                                            MarkdownView { content: msg.content.clone() }
                                            if !msg_attachments.is_empty() {
                                                div { class: "conv-attachments",
                                                    for att in msg_attachments {
                                                        span { key: "{att.id}", class: "project-chip",
                                                            FileText { size: 12 }
                                                            "{att.name}"
                                                        }
                                                    }
                                                }
                                            }
                                            for call in msg_tools {
                                                details { key: "{call.id}", class: "conv-tool-call",
                                                    summary {
                                                        Terminal { size: 13 }
                                                        "{call.tool_name}"
                                                        span { class: "project-chip", "{call.status.as_str()}" }
                                                    }
                                                    pre { class: "conv-tool-json",
                                                        "{serde_json::to_string_pretty(&call.arguments).unwrap_or_default()}"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if has_next {
                                div { class: "conv-msg-pager",
                                    Button {
                                        variant: ButtonVariant::Secondary,
                                        onclick: move |_| msg_offset.set(offset + MSG_PAGE_SIZE),
                                        "Next messages"
                                    }
                                }
                            }
                        }
                    }
                }

                ConversationInspector {
                    detail: detail_cloned,
                    busy: busy(),
                    on_assign_project: move |proj_id| assign_project(conv_id, proj_id),
                }
            }
        }
        Some(Ok(None)) => rsx! {
            section { class: "conv-center conv-center-empty",
                EmptyState {
                    icon: rsx! { MessagesSquare { size: 22 } },
                    title: "Select a conversation",
                    description: "Choose a saved session on the left to read its history, inspect metadata, or export it.",
                }
            }
            aside { class: "conv-right conv-right-empty", aria_label: "Session inspector",
                p { class: "conv-muted", "No session selected." }
            }
        },
        Some(Err(_)) => rsx! {
            section { class: "conv-center conv-center-empty",
                p { role: "alert", "Could not load conversation details." }
            }
            aside { class: "conv-right conv-right-empty", aria_label: "Session inspector" }
        },
        None => rsx! {
            section { class: "conv-center conv-center-empty",
                p { class: "sr-only", role: "status", "Loading conversation…" }
                Skeleton { shape: SkeletonShape::Block }
            }
            aside { class: "conv-right conv-right-empty", aria_label: "Session inspector" }
        },
    };

    rsx! {
        div { class: "conv-workspace",
            aside { class: "conv-left", aria_label: "Conversation list",
                header { class: "conv-panel-title",
                    h1 { "Conversations" }
                    PanelLink { to: Route::Integrations {}, label: "Adapters" }
                }
                {list_view}
            }
            {center_and_right}
        }
    }
}

#[component]
fn ConversationRowItem(
    item: ConversationListItem,
    selected: bool,
    on_select: EventHandler<()>,
) -> Element {
    let conv = item.conversation;
    rsx! {
        li {
            button {
                class: "conv-list-item",
                r#type: "button",
                role: "option",
                aria_selected: if selected { "true" } else { "false" },
                onclick: move |_| on_select.call(()),
                div { class: "conv-list-item-head",
                    strong { "{conv.title}" }
                    if conv.bookmarked {
                        Bookmark { size: 12 }
                    }
                }
                div { class: "conv-list-item-meta",
                    span { "{Provider::display_name(&conv.provider)}" }
                    if let Some(ref project) = conv.project {
                        span { "· {project}" }
                    }
                    span { class: "conv-list-date",
                        RecordedDate { timestamp: conv.updated_at }
                    }
                }
            }
        }
    }
}

#[component]
fn ConversationInspector(
    detail: ConversationDetailData,
    busy: bool,
    on_assign_project: EventHandler<Option<i64>>,
) -> Element {
    let total_input: i64 = detail.token_usage.iter().map(|u| u.input_tokens).sum();
    let total_output: i64 = detail.token_usage.iter().map(|u| u.output_tokens).sum();
    let total_cached: i64 = detail.token_usage.iter().map(|u| u.cached_tokens).sum();
    let total_sum: i64 = detail.token_usage.iter().map(|u| u.total_tokens).sum();
    let has_token_rows = !detail.token_usage.is_empty();

    rsx! {
        aside { class: "conv-right", aria_label: "Session metadata",
            div { class: "conv-inspector-section",
                h3 { "Session" }
                dl { class: "conv-meta-dl",
                    div {
                        dt { "Provider" }
                        dd { Plug { size: 12 } " {Provider::display_name(&detail.conversation.provider)}" }
                    }
                    if let Some(ref session_id) = detail.source_session_id {
                        div { dt { "Session ID" } dd { class: "conv-mono", "{session_id}" } }
                    }
                    if let Some(ref prov) = detail.source_provenance {
                        div { dt { "Provenance" } dd { "{prov}" } }
                    }
                    if !detail.models.is_empty() {
                        div { dt { "Model" } dd { "{detail.models.join(\", \")}" } }
                    }
                }
            }

            div { class: "conv-inspector-section",
                h3 { "Project" }
                select {
                    class: "conv-select",
                    aria_label: "Assign project",
                    disabled: busy,
                    value: detail.project_id.map(|id| id.to_string()).unwrap_or_default(),
                    onchange: move |e| {
                        let next = e.value().parse::<i64>().ok();
                        on_assign_project.call(next);
                    },
                    option { value: "", "Unassigned" }
                    for project in &detail.available_projects {
                        option { key: "{project.id}", value: "{project.id}", "{project.name}" }
                    }
                }
                if let Some(pid) = detail.project_id {
                    div { class: "conv-project-link",
                        FolderClosed { size: 13 }
                        PanelLink { to: Route::ProjectDetails { id: pid }, label: "Open project" }
                    }
                }
            }

            div { class: "conv-inspector-section",
                h3 { "Timestamps" }
                dl { class: "conv-meta-dl",
                    if let Some(created) = detail.external_created_at {
                        div { dt { "Created" } dd { RecordedDate { timestamp: created } } }
                    }
                    div { dt { "Updated" } dd { RecordedDate { timestamp: detail.conversation.updated_at } } }
                    if let Some(imported) = detail.imported_at {
                        div { dt { "Imported" } dd { RecordedDate { timestamp: imported } } }
                    }
                }
            }

            div { class: "conv-inspector-section",
                h3 { "Token usage" }
                if has_token_rows {
                    dl { class: "conv-meta-dl",
                        div { dt { "Input" } dd { "{total_input}" } }
                        div { dt { "Output" } dd { "{total_output}" } }
                        div { dt { "Cached" } dd { "{total_cached}" } }
                        div { dt { "Total" } dd { strong { "{total_sum}" } } }
                    }
                } else if let Some(tokens) = detail.recorded_tokens {
                    dl { class: "conv-meta-dl",
                        div { dt { "Recorded" } dd { strong { "{tokens}" } } }
                    }
                } else {
                    p { class: "conv-muted", "No token usage recorded for this session." }
                }
            }

            div { class: "conv-inspector-section",
                h3 { "Referenced files" }
                if detail.referenced_files.is_empty() {
                    p { class: "conv-muted", "No attachments or referenced files." }
                } else {
                    ul { class: "conv-files-list",
                        for file in &detail.referenced_files {
                            li { key: "{file}", title: "{file}",
                                FileText { size: 12 }
                                span { "{file}" }
                            }
                        }
                    }
                }
            }
        }
    }
}
