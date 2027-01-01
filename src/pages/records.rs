use chrono::Utc;
use dioxus::prelude::*;
use lucide_dioxus::{
    Archive, BrainCircuit, FolderOpen, FolderPen, FolderUp, MessagesSquare, Plug, Trash, X,
};
use synapse::ui::{
    close_dialog, show_dialog, use_toasts, Button, ButtonType, ButtonVariant, ConfirmDialog,
    Dialog, InputField, MetricCard, Skeleton, SkeletonShape, ToastMessage, Tone,
};
use uuid::Uuid;

use crate::{
    components::{
        workspace::{EditProjectDialog, PanelLink, ProviderList, ProviderStatus, RecordedDate},
        EmptyState, PageHeader, Panel,
    },
    database,
    models::{MemoryKind, MemoryRecord, Project, Provider},
    router::Route,
    state::WorkspaceRevision,
};

#[component]
pub fn ProjectDetails(id: i64) -> Element {
    const EDIT_DIALOG_ID: &str = "project-detail-edit-dialog";
    const DELETE_DIALOG_ID: &str = "project-detail-delete-dialog";
    const MEMORY_DIALOG_ID: &str = "project-detail-memory-dialog";
    const MEMORY_FORM_ID: &str = "project-detail-memory-form";

    let mut revision = use_context::<WorkspaceRevision>().0;
    let navigator = use_navigator();
    let toasts = use_toasts();

    let mut edit_target = use_signal(|| None::<Project>);
    let mut selected_conv = use_signal(String::new);
    let mut busy = use_signal(|| false);

    let mut mem_title = use_signal(String::new);
    let mut mem_content = use_signal(String::new);
    let mut mem_kind = use_signal(|| MemoryKind::Note);
    let mut mem_tags = use_signal(String::new);
    let mut mem_error = use_signal(|| None::<&'static str>);

    let mut record = use_resource(move || {
        revision.read();
        database::workspace(move |db| Ok(database::ProjectRepo::details(db, id)?))
    });

    let rendered = match &*record.read() {
        Some(Ok(Some(details))) => {
            let project = details.summary.project.clone();
            let project_for_edit = project.clone();
            let project_for_archive = project.clone();
            let archived = project.archived;
            let last_activity = details.summary.last_activity_at;
            let conv_count = details.summary.conversation_count;
            let memory_count = details.summary.memory_count;
            let connected_count = details.connected_providers.len();

            rsx! {
                div { class: "project-detail-header",
                    div {
                        PageHeader {
                            title: project.name.clone(),
                            description: if project.description.is_empty() {
                                "Project information recorded in this workspace.".to_owned()
                            } else {
                                project.description.clone()
                            },
                        }
                        if archived {
                            span { class: "project-chip", "Archived" }
                        }
                    }
                    div { class: "project-detail-actions",
                        PanelLink { to: Route::Projects {}, label: "All projects" }
                        Button {
                            variant: ButtonVariant::Secondary,
                            disabled: busy(),
                            onclick: move |_| {
                                edit_target.set(Some(project_for_edit.clone()));
                                show_dialog(EDIT_DIALOG_ID);
                            },
                            FolderPen { size: 14 }
                            "Edit"
                        }
                        Button {
                            variant: ButtonVariant::Secondary,
                            disabled: busy(),
                            onclick: move |_| {
                                let target = project_for_archive.clone();
                                let next_archived = !target.archived;
                                busy.set(true);
                                spawn(async move {
                                    let res = database::workspace(move |db| {
                                        database::ProjectRepo::set_archived(db, target.id, next_archived, Utc::now())?;
                                        Ok(())
                                    }).await;
                                    busy.set(false);
                                    if res.is_ok() {
                                        *revision.write() += 1;
                                        toasts.show(ToastMessage {
                                            title: if next_archived { "Project archived".to_owned() } else { "Project restored".to_owned() },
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
                            },
                            if archived { FolderUp { size: 14 } } else { Archive { size: 14 } }
                            if archived { "Restore" } else { "Archive" }
                        }
                        Button {
                            variant: ButtonVariant::Destructive,
                            disabled: busy(),
                            onclick: move |_| show_dialog(DELETE_DIALOG_ID),
                            Trash { size: 14 }
                            "Delete"
                        }
                    }
                }

                dl { class: "dashboard-metrics", aria_label: "Project metrics",
                    MetricCard {
                        label: "Conversations",
                        value: conv_count.to_string(),
                        detail: "Linked AI sessions",
                        icon: rsx! { MessagesSquare { size: 16 } },
                    }
                    MetricCard {
                        label: "Memories",
                        value: memory_count.to_string(),
                        detail: "Notes, facts, and decisions",
                        icon: rsx! { BrainCircuit { size: 16 } },
                    }
                    MetricCard {
                        label: "Connected providers",
                        value: connected_count.to_string(),
                        detail: "Active local integrations",
                        icon: rsx! { Plug { size: 16 } },
                    }
                    div { class: "metric-card",
                        dt {
                            span { class: "metric-icon", aria_hidden: "true", FolderOpen { size: 16 } }
                            "Last activity"
                        }
                        dd {
                            strong { RecordedDate { timestamp: last_activity } }
                            span { "Most recent update" }
                        }
                    }
                }

                div { class: "overview-columns",
                    div { class: "overview-column",
                        Panel { title: "Associated conversations",
                            if !details.unassigned_conversations.is_empty() {
                                div { class: "project-assign-row",
                                    select {
                                        class: "ui-input",
                                        aria_label: "Select an unassigned conversation to link",
                                        value: "{selected_conv}",
                                        onchange: move |e| selected_conv.set(e.value()),
                                        option { value: "", "Assign an existing conversation…" }
                                        for conv in &details.unassigned_conversations {
                                            option { key: "{conv.id}", value: "{conv.id}",
                                                "{conv.title} ({Provider::display_name(&conv.provider)})"
                                            }
                                        }
                                    }
                                    Button {
                                        variant: ButtonVariant::Secondary,
                                        disabled: busy() || selected_conv().is_empty(),
                                        onclick: move |_| {
                                            let Ok(conv_id) = selected_conv().parse::<i64>() else { return; };
                                            busy.set(true);
                                            spawn(async move {
                                                let res = database::workspace(move |db| {
                                                    database::ProjectRepo::assign_conversation(db, conv_id, Some(id))?;
                                                    Ok(())
                                                }).await;
                                                busy.set(false);
                                                if res.is_ok() {
                                                    selected_conv.set(String::new());
                                                    *revision.write() += 1;
                                                    toasts.show(ToastMessage {
                                                        title: "Conversation assigned".to_owned(),
                                                        detail: None,
                                                        tone: Tone::Success,
                                                    });
                                                } else {
                                                    toasts.show(ToastMessage {
                                                        title: "Could not assign conversation".to_owned(),
                                                        detail: Some("Please try again.".to_owned()),
                                                        tone: Tone::Danger,
                                                    });
                                                }
                                            });
                                        },
                                        "Assign"
                                    }
                                }
                            }
                            if details.conversations.is_empty() {
                                EmptyState {
                                    icon: rsx! { MessagesSquare { size: 20 } },
                                    title: "No linked conversations",
                                    description: "Conversations with matching working-directory metadata or explicit assignment will appear here.",
                                }
                            } else {
                                ul { class: "dashboard-list",
                                    for conv in &details.conversations {
                                        {
                                            let conv_id = conv.id;
                                            rsx! {
                                                li { class: "dashboard-row", key: "{conv_id}",
                                                    div { class: "dashboard-row-copy",
                                                        Link {
                                                            to: Route::ConversationDetails { id: conv_id },
                                                            class: "project-card-title",
                                                            "{conv.title}"
                                                        }
                                                        span { "{Provider::display_name(&conv.provider)}" }
                                                    }
                                                    RecordedDate { timestamp: conv.updated_at }
                                                    button {
                                                        class: "icon-button",
                                                        r#type: "button",
                                                        aria_label: "Unassign {conv.title}",
                                                        title: "Remove from project",
                                                        disabled: busy(),
                                                        onclick: move |_| {
                                                            busy.set(true);
                                                            spawn(async move {
                                                                let res = database::workspace(move |db| {
                                                                    database::ProjectRepo::assign_conversation(db, conv_id, None)?;
                                                                    Ok(())
                                                                }).await;
                                                                busy.set(false);
                                                                if res.is_ok() {
                                                                    *revision.write() += 1;
                                                                }
                                                            });
                                                        },
                                                        X { size: 14 }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        Panel {
                            title: "Project memory",
                            action: rsx! {
                                Button {
                                    variant: ButtonVariant::Secondary,
                                    onclick: move |_| {
                                        mem_title.set(String::new());
                                        mem_content.set(String::new());
                                        mem_tags.set(String::new());
                                        mem_kind.set(MemoryKind::Note);
                                        mem_error.set(None);
                                        show_dialog(MEMORY_DIALOG_ID);
                                    },
                                    "Add memory"
                                }
                            },
                            if details.memories.is_empty() {
                                EmptyState {
                                    icon: rsx! { BrainCircuit { size: 20 } },
                                    title: "No project memories yet",
                                    description: "Capture reusable decisions, facts, or notes for this project.",
                                }
                            } else {
                                for mem in &details.memories {
                                    div { class: "memory-item", key: "{mem.id}",
                                        div { class: "memory-item-head",
                                            strong { "{mem.title}" }
                                            span { class: "project-chip project-chip-accent", "{mem.kind.as_str()}" }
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
                    }

                    div { class: "overview-column",
                        Panel { title: "Local directory",
                            div { class: "palette-record-detail",
                                if let Some(ref path) = project.root_path {
                                    div { class: "project-path-line", title: "{path}",
                                        FolderOpen { size: 14 }
                                        span { "{path}" }
                                    }
                                } else {
                                    p { "No local directory assigned. Use Edit to pick a folder for verified session matching." }
                                }
                            }
                        }
                        Panel { title: "Connected AI providers", action: rsx! { PanelLink { to: Route::Integrations {}, label: "Manage" } },
                            ProviderList {
                                connected: Some(details.connected_providers.clone()),
                                pending: false,
                            }
                        }
                    }
                }

                EditProjectDialog {
                    id: EDIT_DIALOG_ID.to_owned(),
                    project: edit_target,
                    on_saved: move |_| *revision.write() += 1,
                }

                ConfirmDialog {
                    id: DELETE_DIALOG_ID.to_owned(),
                    title: format!("Delete \"{}\"?", project.name),
                    description: "The project record will be removed from this workspace. Associated conversations and memories will be preserved without a project assignment.".to_owned(),
                    confirm_label: "Delete project".to_owned(),
                    destructive: true,
                    disabled: busy(),
                    on_confirm: move |_| {
                        busy.set(true);
                        spawn(async move {
                            let res = database::workspace(move |db| {
                                database::ProjectRepo::delete(db, id)?;
                                Ok(())
                            }).await;
                            busy.set(false);
                            if res.is_ok() {
                                *revision.write() += 1;
                                toasts.show(ToastMessage {
                                    title: "Project deleted".to_owned(),
                                    detail: None,
                                    tone: Tone::Success,
                                });
                                navigator.push(Route::Projects {});
                            } else {
                                toasts.show(ToastMessage {
                                    title: "Could not delete project".to_owned(),
                                    detail: Some("Please try again.".to_owned()),
                                    tone: Tone::Danger,
                                });
                            }
                        });
                    },
                }

                Dialog {
                    id: MEMORY_DIALOG_ID,
                    title: "Add project memory",
                    description: "Save a reusable fact, decision, or note for this project.",
                    class: "project-dialog",
                    footer: rsx! {
                        Button { variant: ButtonVariant::Secondary, onclick: move |_| close_dialog(MEMORY_DIALOG_ID), "Cancel" }
                        Button { kind: ButtonType::Submit, form: MEMORY_FORM_ID, "Save memory" }
                    },
                    form {
                        id: MEMORY_FORM_ID,
                        class: "project-fields",
                        onsubmit: move |event| {
                            event.prevent_default();
                            let title = mem_title().trim().to_owned();
                            let content = mem_content().trim().to_owned();
                            if title.is_empty() {
                                mem_error.set(Some("Enter a title for this memory."));
                                return;
                            }
                            let tags: Vec<String> = mem_tags()
                                .split(',')
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(ToOwned::to_owned)
                                .collect();
                            let now = Utc::now();
                            let record = MemoryRecord {
                                id: Uuid::new_v4(),
                                project_id: Some(id),
                                conversation_id: None,
                                kind: mem_kind(),
                                title,
                                content,
                                tags,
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
                                        close_dialog(MEMORY_DIALOG_ID);
                                        *revision.write() += 1;
                                        toasts.show(ToastMessage {
                                            title: "Memory saved".to_owned(),
                                            detail: None,
                                            tone: Tone::Success,
                                        });
                                    }
                                    Err(_) => mem_error.set(Some("Could not save memory. Try again.")),
                                }
                            });
                        },
                        InputField {
                            id: "project-memory-title",
                            label: "Title",
                            value: mem_title(),
                            on_input: move |v| mem_title.set(v),
                            required: true,
                        }
                        label {
                            "Kind"
                            select {
                                class: "ui-input",
                                value: mem_kind().as_str(),
                                onchange: move |e| {
                                    if let Ok(k) = e.value().parse::<MemoryKind>() {
                                        mem_kind.set(k);
                                    }
                                },
                                option { value: "note", "Note" }
                                option { value: "decision", "Decision" }
                                option { value: "fact", "Fact" }
                                option { value: "preference", "Preference" }
                            }
                        }
                        label {
                            "Details"
                            textarea {
                                class: "ui-input",
                                rows: "3",
                                value: "{mem_content}",
                                oninput: move |e| mem_content.set(e.value()),
                            }
                        }
                        InputField {
                            id: "project-memory-tags",
                            label: "Tags (comma-separated)",
                            value: mem_tags(),
                            on_input: move |v| mem_tags.set(v),
                            placeholder: "architecture, sqlite",
                        }
                        if let Some(err) = mem_error() {
                            p { class: "ui-field-error", role: "alert", "{err}" }
                        }
                    }
                }
            }
        }
        Some(Ok(None)) => rsx! {
            PageHeader { title: "Project details", description: "Project information recorded in this workspace." }
            Panel { title: "Project", action: rsx! { PanelLink { to: Route::Projects {}, label: "All projects" } },
                p { class: "dashboard-placeholder", "This project is no longer in the workspace." }
            }
        },
        Some(Err(_)) => rsx! {
            PageHeader { title: "Project details", description: "Project information recorded in this workspace." }
            Panel { title: "Project", action: rsx! { PanelLink { to: Route::Projects {}, label: "All projects" } },
                div { class: "dashboard-placeholder",
                    p { role: "alert", "Could not read the project." }
                    button { class: "button secondary-button", r#type: "button", onclick: move |_| record.restart(), "Try again" }
                }
            }
        },
        None => rsx! {
            PageHeader { title: "Project details", description: "Project information recorded in this workspace." }
            p { class: "sr-only", role: "status", "Loading project…" }
            Skeleton { shape: SkeletonShape::Block }
        },
    };
    rendered
}

#[component]
pub fn ConversationDetails(id: i64) -> Element {
    let mut record =
        use_resource(move || database::workspace(move |db| database::conversation(db, id)));
    rsx! {
        PageHeader { title: "Conversation details", description: "Session information recorded in this workspace." }
        Panel { title: "Conversation", action: rsx! { PanelLink { to: Route::Conversations {}, label: "All conversations" } },
            match &*record.read() {
                Some(Ok(Some(conversation))) => rsx! {
                    div { class: "palette-record-detail",
                        h3 { "{conversation.title}" }
                        dl {
                            div { dt { "Provider" } dd { "{Provider::display_name(&conversation.provider)}" } }
                            if let Some(project) = &conversation.project {
                                div { dt { "Project" } dd { "{project}" } }
                            }
                            div { dt { "Updated" } dd { RecordedDate { timestamp: conversation.updated_at } } }
                        }
                    }
                },
                Some(Ok(None)) => rsx! { p { class: "dashboard-placeholder", "This conversation is no longer in the workspace." } },
                Some(Err(_)) => rsx! {
                    div { class: "dashboard-placeholder",
                        p { role: "alert", "Could not read the conversation." }
                        button { class: "button secondary-button", r#type: "button", onclick: move |_| record.restart(), "Try again" }
                    }
                },
                None => rsx! { p { class: "dashboard-placeholder", role: "status", "Loading conversation…" } },
            }
        }
    }
}

#[component]
pub fn ProviderDetails(provider: Provider) -> Element {
    let mut status = use_resource(|| database::workspace(|db| database::connected_providers(db)));
    let state = status.read();
    let failed = matches!(&*state, Some(Err(_)));
    let connected = state
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .map(|providers| providers.iter().any(|key| key == provider.id()));
    rsx! {
        PageHeader { title: provider.label(), description: "Connection status recorded in this workspace." }
        if failed {
            div { class: "dashboard-notice",
                p { role: "alert", "Could not read provider connection status." }
                button { class: "button secondary-button", r#type: "button", onclick: move |_| status.restart(), "Try again" }
            }
        }
        Panel { title: "AI provider", action: rsx! { PanelLink { to: Route::Integrations {}, label: "All providers" } },
            ul { class: "provider-list",
                ProviderStatus { id: provider.id().to_owned(), label: provider.label().to_owned(), connected, pending: state.is_none() }
            }
        }
    }
}
