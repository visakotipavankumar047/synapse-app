use chrono::{DateTime, Local, Utc};
use dioxus::prelude::*;
use synapse::ui::{
    close_dialog, use_toasts, Button, ButtonType, ButtonVariant, Dialog, InputField,
    StatusIndicator, ToastMessage, Tone,
};

use lucide_dioxus::{
    ArrowRight, BrainCircuit, CodeXml, FolderClosed, FolderOpen, MessageSquare, MousePointer2,
    Terminal, Zap, X,
};

use crate::{
    database,
    models::{Conversation, Project, Provider},
    router::Route,
};

#[component]
pub fn PanelLink(to: Route, label: &'static str) -> Element {
    rsx! {
        Link { to, class: "panel-link",
            "{label}"
            span { class: "route-icon", aria_hidden: "true", ArrowRight { size: 14 } }
        }
    }
}

#[component]
pub fn ProviderList(connected: Option<Vec<String>>, pending: bool) -> Element {
    rsx! {
        ul { class: "provider-list",
            for provider in Provider::ALL {
                ProviderStatus {
                    key: "{provider}", id: provider.id().to_owned(), label: provider.label().to_owned(), pending,
                    connected: connected.as_ref().map(|entries| entries.iter().any(|key| key == provider.id())),
                }
            }
            if let Some(entries) = &connected {
                for id in entries.iter().filter(|id| id.parse::<Provider>().is_err()) {
                    ProviderStatus { key: "{id}", id: id.clone(), label: id.clone(), connected: Some(true), pending: false }
                }
            }
        }
    }
}

#[component]
pub fn ProviderStatus(
    id: String,
    label: String,
    connected: Option<bool>,
    pending: bool,
) -> Element {
    let status = match connected {
        Some(true) => "Connected",
        Some(false) => "Not connected",
        None if pending => "Checking…",
        None => "Unavailable",
    };
    rsx! {
        li { class: "provider-row",
            span { class: "provider-icon", aria_hidden: "true",
                match id.as_str() {
                    "chatgpt" => rsx! { MessageSquare { size: 15 } },
                    "codex" => rsx! { CodeXml { size: 15 } },
                    "claude-code" => rsx! { Terminal { size: 15 } },
                    "claude" => rsx! { BrainCircuit { size: 15 } },
                    "gemini" => rsx! { Zap { size: 15 } },
                    "cursor" => rsx! { MousePointer2 { size: 15 } },
                    _ => rsx! { CodeXml { size: 15 } },
                }
            }
            span { class: "provider-name", "{label}" }
            StatusIndicator { label: status, tone: if connected == Some(true) { Tone::Success } else { Tone::Neutral } }
        }
    }
}

#[component]
pub fn ProjectRow(project: Project) -> Element {
    rsx! {
        li { class: "dashboard-row",
            span { class: "row-icon", aria_hidden: "true", FolderClosed { size: 17 } }
            div { class: "dashboard-row-copy",
                strong { "{project.name}" }
                if !project.description.is_empty() {
                    span { "{project.description}" }
                }
            }
            RecordedDate { timestamp: project.updated_at }
        }
    }
}

#[component]
pub fn ActivityItem(conversation: Conversation) -> Element {
    rsx! {
        li { class: "dashboard-row activity-item",
            span { class: "activity-node", aria_hidden: "true", MessageSquare { size: 14 } }
            div { class: "dashboard-row-copy",
                strong { "{conversation.title}" }
                span { "{Provider::display_name(&conversation.provider)}"
                    if let Some(project) = conversation.project {
                        " · {project}"
                    }
                }
            }
            RecordedDate { timestamp: conversation.updated_at }
        }
    }
}

#[component]
pub fn RecordedDate(timestamp: i64) -> Element {
    let Some(utc) = DateTime::<Utc>::from_timestamp_millis(timestamp) else {
        return rsx! { span { class: "recorded-date", "Date unavailable" } };
    };
    let label = utc.with_timezone(&Local).format("%b %-d, %Y").to_string();
    rsx! { time { class: "recorded-date", datetime: utc.to_rfc3339(), "{label}" } }
}

#[component]
pub fn FolderPickerField(
    id: String,
    value: String,
    on_change: EventHandler<String>,
    #[props(default)] disabled: bool,
) -> Element {
    rsx! {
        div { class: "project-folder-field",
            span { class: "ui-field-label",
                "Local directory "
                span { class: "field-optional", "(optional)" }
            }
            div { class: "project-folder-row",
                label {
                    class: "button secondary-button project-folder-trigger",
                    r#for: "{id}",
                    tabindex: if disabled { "-1" } else { "0" },
                    span { class: "route-icon", aria_hidden: "true", FolderOpen { size: 15 } }
                    if value.is_empty() { "Choose folder…" } else { "Change folder" }
                    input {
                        id: "{id}",
                        class: "sr-only",
                        r#type: "file",
                        directory: true,
                        disabled,
                        onchange: move |event| {
                            let files = event.files();
                            if let Some(first) = files.first() {
                                on_change.call(first.path().to_string_lossy().into_owned());
                            }
                        }
                    }
                }
                if !value.is_empty() {
                    span { class: "project-folder-path", title: "{value}", "{value}" }
                    button {
                        class: "icon-button",
                        r#type: "button",
                        aria_label: "Clear selected folder",
                        title: "Clear selected folder",
                        disabled,
                        onclick: move |_| on_change.call(String::new()),
                        X { size: 14 }
                    }
                }
            }
            span { class: "ui-field-hint", "Used to match conversations with verified working-directory metadata." }
        }
    }
}

#[component]
pub fn EditProjectDialog(
    id: String,
    project: Signal<Option<Project>>,
    on_saved: EventHandler<()>,
) -> Element {
    let form_id = format!("{id}-form");
    let mut name = use_signal(String::new);
    let mut description = use_signal(String::new);
    let mut root_path = use_signal(String::new);
    let mut saving = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let mut hydrated_for = use_signal(|| None::<i64>);
    let toasts = use_toasts();

    use_effect(move || {
        let current = project();
        let next_id = current.as_ref().map(|p| p.id);
        if let Some(proj) = current {
            if *hydrated_for.peek() != Some(proj.id) {
                hydrated_for.set(Some(proj.id));
                name.set(proj.name);
                description.set(proj.description);
                root_path.set(proj.root_path.unwrap_or_default());
                error.set(None);
            }
        } else if *hydrated_for.peek() != next_id {
            hydrated_for.set(None);
        }
    });

    let dialog_id = id.clone();
    let close_id = id.clone();
    let submit_dialog_id = id.clone();
    let name_input_id = format!("{id}-name");
    let folder_input_id = format!("{id}-folder");

    rsx! {
        Dialog {
            id: dialog_id,
            title: "Edit project",
            description: "Rename this project, update its description, or change its local directory.",
            class: "project-dialog",
            prevent_dismiss: saving(),
            footer: rsx! {
                Button { variant: ButtonVariant::Secondary, disabled: saving(),
                    onclick: move |_| close_dialog(&close_id), "Cancel" }
                Button { kind: ButtonType::Submit, form: form_id.clone(), disabled: saving(),
                    if saving() { "Saving…" } else { "Save changes" }
                }
            },
            form {
                id: form_id,
                class: "project-fields",
                onsubmit: move |event| {
                    event.prevent_default();
                    let Some(target) = project() else { return; };
                    if saving() { return; }

                    let project_name = name().trim().to_owned();
                    let project_description = description().trim().to_owned();
                    let project_path = root_path().trim().to_owned();
                    if project_name.is_empty() || project_name.chars().count() > database::PROJECT_NAME_LIMIT {
                        error.set(Some("Enter a project name between 1 and 80 characters.".to_owned()));
                        return;
                    }
                    if project_description.chars().count() > database::PROJECT_DESCRIPTION_LIMIT {
                        error.set(Some("Keep the description to 240 characters or fewer.".to_owned()));
                        return;
                    }
                    saving.set(true);
                    error.set(None);
                    let dialog_to_close = submit_dialog_id.clone();
                    spawn(async move {
                        let result = database::workspace(move |db| {
                            let now = Utc::now();
                            database::ProjectRepo::update(
                                db,
                                target.id,
                                &project_name,
                                &project_description,
                                now,
                            )?;
                            let path = (!project_path.is_empty()).then_some(project_path.as_str());
                            database::ProjectRepo::set_directory(db, target.id, path, now)?;
                            Ok(())
                        }).await;
                        saving.set(false);
                        match result {
                            Ok(()) => {
                                hydrated_for.set(None);
                                close_dialog(&dialog_to_close);
                                on_saved.call(());
                                toasts.show(ToastMessage {
                                    title: "Project updated".to_owned(),
                                    detail: None,
                                    tone: Tone::Success,
                                });
                            }
                            Err(error_details) => {
                                let text = error_details.to_string();
                                let message = if text.contains("UNIQUE constraint failed") {
                                    "Another project already uses that local directory."
                                } else {
                                    "Could not save your changes. Try again."
                                };
                                tracing::warn!(%error_details, "Could not update project");
                                error.set(Some(message.to_owned()));
                            }
                        }
                    });
                },
                InputField {
                    id: name_input_id,
                    label: "Project name",
                    value: name(),
                    on_input: move |value| name.set(value),
                    autofocus: true,
                    required: true,
                    disabled: saving(),
                    max_length: database::PROJECT_NAME_LIMIT as u32,
                }
                label {
                    "Description "
                    span { class: "field-optional", "(optional)" }
                    textarea {
                        class: "ui-input",
                        rows: "3",
                        maxlength: "{database::PROJECT_DESCRIPTION_LIMIT}",
                        value: "{description}",
                        disabled: saving(),
                        oninput: move |e| description.set(e.value()),
                    }
                }
                FolderPickerField {
                    id: folder_input_id,
                    value: root_path(),
                    on_change: move |path| root_path.set(path),
                    disabled: saving(),
                }
                if let Some(message) = error() {
                    p { class: "ui-field-error", role: "alert", "{message}" }
                }
            }
        }
    }
}
