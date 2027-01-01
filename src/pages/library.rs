use chrono::Utc;
use dioxus::prelude::*;
use lucide_dioxus::{
    Archive, BrainCircuit, FolderClosed, FolderOpen, FolderPen, FolderUp, LayoutGrid, LayoutList,
    MessagesSquare, Trash,
};
use synapse::ui::{
    show_dialog, use_toasts, Choice, ConfirmDialog, SearchInput, SegmentedControl, Skeleton,
    SkeletonShape, StatusIndicator, ToastMessage, Tone,
};

use crate::{
    components::{
        workspace::{EditProjectDialog, RecordedDate},
        EmptyState, PageHeader, Panel,
    },
    database,
    models::{Project, ProjectFilter, ProjectSort, ProjectSummary, ProjectViewMode, Provider},
    router::Route,
    state::WorkspaceRevision,
};

#[component]
pub fn Projects() -> Element {
    const EDIT_DIALOG_ID: &str = "projects-edit-dialog";
    const DELETE_DIALOG_ID: &str = "projects-delete-dialog";

    let mut revision = use_context::<WorkspaceRevision>().0;
    let toasts = use_toasts();

    let mut search = use_signal(String::new);
    let mut filter = use_signal(ProjectFilter::default);
    let mut sort = use_signal(ProjectSort::default);
    let mut view_mode = use_signal(ProjectViewMode::default);

    let mut editing = use_signal(|| None::<Project>);
    let mut deleting = use_signal(|| None::<Project>);
    let mut busy_id = use_signal(|| None::<i64>);

    let mut projects_res = use_resource(move || {
        revision.read();
        let query = search();
        let current_filter = filter();
        let current_sort = sort();
        database::workspace(move |db| {
            let items =
                database::ProjectRepo::list_summaries(db, &query, current_filter, current_sort)?;
            let connected = database::connected_providers(db)?;
            Ok((items, connected))
        })
    });

    let toggle_archive = move |project: Project| {
        if busy_id().is_some() {
            return;
        }
        let next_archived = !project.archived;
        busy_id.set(Some(project.id));
        spawn(async move {
            let result = database::workspace(move |db| {
                database::ProjectRepo::set_archived(db, project.id, next_archived, Utc::now())?;
                Ok(())
            })
            .await;
            busy_id.set(None);
            match result {
                Ok(()) => {
                    *revision.write() += 1;
                    toasts.show(ToastMessage {
                        title: if next_archived {
                            "Project archived".to_owned()
                        } else {
                            "Project restored".to_owned()
                        },
                        detail: Some(project.name),
                        tone: Tone::Success,
                    });
                }
                Err(err) => {
                    tracing::warn!(%err, "Could not update project archive status");
                    toasts.show(ToastMessage {
                        title: "Could not update project".to_owned(),
                        detail: Some("Please try again.".to_owned()),
                        tone: Tone::Danger,
                    });
                }
            }
        });
    };

    let confirm_delete = move |_| {
        let Some(target) = deleting() else {
            return;
        };
        if busy_id().is_some() {
            return;
        }
        busy_id.set(Some(target.id));
        spawn(async move {
            let result = database::workspace(move |db| {
                database::ProjectRepo::delete(db, target.id)?;
                Ok(())
            })
            .await;
            busy_id.set(None);
            deleting.set(None);
            match result {
                Ok(()) => {
                    *revision.write() += 1;
                    toasts.show(ToastMessage {
                        title: "Project deleted".to_owned(),
                        detail: Some(
                            "Linked conversations and memories were kept unassigned.".to_owned(),
                        ),
                        tone: Tone::Success,
                    });
                }
                Err(err) => {
                    tracing::warn!(%err, "Could not delete project");
                    toasts.show(ToastMessage {
                        title: "Could not delete project".to_owned(),
                        detail: Some("Please try again.".to_owned()),
                        tone: Tone::Danger,
                    });
                }
            }
        });
    };

    let filter_choices = vec![
        Choice::new("active", "Active"),
        Choice::new("archived", "Archived"),
        Choice::new("all", "All"),
    ];
    let has_active_filters = !search().trim().is_empty() || filter() != ProjectFilter::Active;

    rsx! {
        PageHeader { title: "Projects", description: Route::Projects {}.description() }

        div { class: "projects-toolbar", role: "region", aria_label: "Project filters",
            div { class: "projects-search",
                SearchInput {
                    id: "projects-search-input",
                    label: "Search projects",
                    value: search(),
                    placeholder: "Search by name, description, or directory…",
                    on_input: move |val| search.set(val),
                }
            }
            div { class: "projects-toolbar-controls",
                SegmentedControl {
                    name: "project-filter",
                    label: "Filter projects by status",
                    choices: filter_choices,
                    selected: filter().as_str().to_owned(),
                    on_select: move |val: String| {
                        if let Ok(next) = val.parse::<ProjectFilter>() {
                            filter.set(next);
                        }
                    },
                }
                select {
                    class: "projects-sort",
                    aria_label: "Sort projects",
                    value: sort().as_str(),
                    onchange: move |e| {
                        if let Ok(next) = e.value().parse::<ProjectSort>() {
                            sort.set(next);
                        }
                    },
                    option { value: "recent", "Last activity" }
                    option { value: "name", "Name (A–Z)" }
                    option { value: "conversations", "Most conversations" }
                }
                div { class: "projects-view-toggle", role: "group", aria_label: "View mode",
                    button {
                        class: "icon-button projects-view-btn",
                        r#type: "button",
                        aria_label: "Grid view",
                        title: "Grid view",
                        aria_pressed: if view_mode() == ProjectViewMode::Grid { "true" } else { "false" },
                        onclick: move |_| view_mode.set(ProjectViewMode::Grid),
                        LayoutGrid { size: 15 }
                    }
                    button {
                        class: "icon-button projects-view-btn",
                        r#type: "button",
                        aria_label: "List view",
                        title: "List view",
                        aria_pressed: if view_mode() == ProjectViewMode::List { "true" } else { "false" },
                        onclick: move |_| view_mode.set(ProjectViewMode::List),
                        LayoutList { size: 15 }
                    }
                }
            }
        }

        match &*projects_res.read() {
            Some(Ok((items, connected))) => {
                rsx! {
                    if !connected.is_empty() {
                        div { class: "projects-providers-bar", aria_label: "Connected AI providers",
                            span { class: "projects-providers-label", "Connected providers" }
                            for provider_id in connected {
                                StatusIndicator {
                                    key: "{provider_id}",
                                    label: Provider::display_name(provider_id).to_owned(),
                                    tone: Tone::Success,
                                }
                            }
                        }
                    }

                    if items.is_empty() {
                        Panel { title: "Local projects",
                            if has_active_filters {
                                EmptyState {
                                    title: "No matching projects",
                                    description: "Try a different search term or reset your filters.",
                                    icon: rsx! { FolderClosed { size: 20 } },
                                    action: rsx! {
                                        button {
                                            class: "button secondary-button",
                                            r#type: "button",
                                            onclick: move |_| {
                                                search.set(String::new());
                                                filter.set(ProjectFilter::Active);
                                            },
                                            "Clear filters"
                                        }
                                    },
                                }
                            } else {
                                EmptyState {
                                    title: "No projects yet",
                                    description: "Projects created by directory assignment or imports will appear here.",
                                    icon: rsx! { FolderClosed { size: 20 } },
                                }
                            }
                        }
                    } else if view_mode() == ProjectViewMode::Grid {
                        div { class: "projects-grid", role: "list", aria_label: "Projects",
                            for summary in items {
                                ProjectCard {
                                    key: "{summary.project.id}",
                                    summary: summary.clone(),
                                    busy: busy_id() == Some(summary.project.id),
                                    on_edit: move |proj| {
                                        editing.set(Some(proj));
                                        show_dialog(EDIT_DIALOG_ID);
                                    },
                                    on_archive: toggle_archive,
                                    on_delete: move |proj| {
                                        deleting.set(Some(proj));
                                        show_dialog(DELETE_DIALOG_ID);
                                    },
                                }
                            }
                        }
                    } else {
                        Panel { title: "Local projects",
                            div { role: "list", aria_label: "Projects",
                                for summary in items {
                                    ProjectListItem {
                                        key: "{summary.project.id}",
                                        summary: summary.clone(),
                                        busy: busy_id() == Some(summary.project.id),
                                        on_edit: move |proj| {
                                            editing.set(Some(proj));
                                            show_dialog(EDIT_DIALOG_ID);
                                        },
                                        on_archive: toggle_archive,
                                        on_delete: move |proj| {
                                            deleting.set(Some(proj));
                                            show_dialog(DELETE_DIALOG_ID);
                                        },
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Some(Err(_)) => rsx! {
                Panel { title: "Local projects",
                    div { class: "dashboard-placeholder",
                        p { role: "alert", "Could not read the local projects." }
                        button {
                            class: "button secondary-button",
                            r#type: "button",
                            onclick: move |_| projects_res.restart(),
                            "Try again"
                        }
                    }
                }
            },
            None => rsx! {
                p { class: "sr-only", role: "status", "Loading projects…" }
                div { class: "projects-skeleton-grid",
                    for index in 0..3 {
                        Skeleton { key: "{index}", shape: SkeletonShape::Block }
                    }
                }
            },
        }

        EditProjectDialog {
            id: EDIT_DIALOG_ID.to_owned(),
            project: editing,
            on_saved: move |_| *revision.write() += 1,
        }

        ConfirmDialog {
            id: DELETE_DIALOG_ID.to_owned(),
            title: deleting()
                .map(|p| format!("Delete \"{}\"?", p.name))
                .unwrap_or_else(|| "Delete project?".to_owned()),
            description: "The project record will be removed from this workspace. Associated conversations and memories will be preserved without a project assignment.".to_owned(),
            confirm_label: "Delete project".to_owned(),
            destructive: true,
            disabled: busy_id().is_some(),
            on_confirm: confirm_delete,
        }
    }
}

#[component]
fn ProjectCard(
    summary: ProjectSummary,
    busy: bool,
    on_edit: EventHandler<Project>,
    on_archive: EventHandler<Project>,
    on_delete: EventHandler<Project>,
) -> Element {
    let project = summary.project;
    let edit_target = project.clone();
    let archive_target = project.clone();
    let delete_target = project.clone();
    let archived = project.archived;

    rsx! {
        article { class: "project-card", role: "listitem", "data-archived": archived,
            div { class: "project-card-head",
                span { class: "row-icon", aria_hidden: "true", FolderClosed { size: 16 } }
                div { class: "project-card-title-group",
                    Link {
                        to: Route::ProjectDetails { id: project.id },
                        class: "project-card-title",
                        "{project.name}"
                    }
                    if archived {
                        span { class: "project-chip", "Archived" }
                    }
                }
            }
            if !project.description.is_empty() {
                p { class: "project-card-desc", "{project.description}" }
            }
            if let Some(ref path) = project.root_path {
                div { class: "project-path-line", title: "{path}",
                    FolderOpen { size: 13 }
                    span { "{path}" }
                }
            }
            if !summary.providers.is_empty() {
                div { class: "memory-tags",
                    for prov in &summary.providers {
                        span { class: "project-chip project-chip-accent", key: "{prov}",
                            "{Provider::display_name(prov)}"
                        }
                    }
                }
            }
            div { class: "project-card-meta",
                span { class: "project-stat", title: "Associated conversations",
                    MessagesSquare { size: 13 }
                    "{summary.conversation_count}"
                }
                span { class: "project-stat", title: "Project memories",
                    BrainCircuit { size: 13 }
                    "{summary.memory_count}"
                }
                RecordedDate { timestamp: summary.last_activity_at }
            }
            div { class: "project-card-actions",
                Link { to: Route::ProjectDetails { id: project.id }, class: "button secondary-button", "Open" }
                button {
                    class: "icon-button",
                    r#type: "button",
                    aria_label: "Edit {project.name}",
                    title: "Edit {project.name}",
                    disabled: busy,
                    onclick: move |_| on_edit.call(edit_target.clone()),
                    FolderPen { size: 14 }
                }
                button {
                    class: "icon-button",
                    r#type: "button",
                    aria_label: if archived { format!("Restore {}", project.name) } else { format!("Archive {}", project.name) },
                    title: if archived { "Restore project" } else { "Archive project" },
                    disabled: busy,
                    onclick: move |_| on_archive.call(archive_target.clone()),
                    if archived { FolderUp { size: 14 } } else { Archive { size: 14 } }
                }
                button {
                    class: "icon-button",
                    r#type: "button",
                    aria_label: "Delete {project.name}",
                    title: "Delete {project.name}",
                    disabled: busy,
                    onclick: move |_| on_delete.call(delete_target.clone()),
                    Trash { size: 14 }
                }
            }
        }
    }
}

#[component]
fn ProjectListItem(
    summary: ProjectSummary,
    busy: bool,
    on_edit: EventHandler<Project>,
    on_archive: EventHandler<Project>,
    on_delete: EventHandler<Project>,
) -> Element {
    let project = summary.project;
    let edit_target = project.clone();
    let archive_target = project.clone();
    let delete_target = project.clone();
    let archived = project.archived;

    rsx! {
        div { class: "project-list-row", role: "listitem", "data-archived": archived,
            span { class: "row-icon", aria_hidden: "true", FolderClosed { size: 16 } }
            div { class: "project-list-info",
                div { class: "flex items-center gap-2",
                    Link {
                        to: Route::ProjectDetails { id: project.id },
                        class: "project-card-title",
                        "{project.name}"
                    }
                    if archived {
                        span { class: "project-chip", "Archived" }
                    }
                }
                if !project.description.is_empty() {
                    span { class: "project-card-desc", "{project.description}" }
                }
                if let Some(ref path) = project.root_path {
                    div { class: "project-path-line", title: "{path}",
                        FolderOpen { size: 12 }
                        span { "{path}" }
                    }
                }
            }
            div { class: "project-list-stats",
                span { class: "project-stat", title: "Associated conversations",
                    MessagesSquare { size: 13 }
                    "{summary.conversation_count}"
                }
                span { class: "project-stat", title: "Project memories",
                    BrainCircuit { size: 13 }
                    "{summary.memory_count}"
                }
                RecordedDate { timestamp: summary.last_activity_at }
            }
            div { class: "project-card-actions",
                button {
                    class: "icon-button",
                    r#type: "button",
                    aria_label: "Edit {project.name}",
                    title: "Edit {project.name}",
                    disabled: busy,
                    onclick: move |_| on_edit.call(edit_target.clone()),
                    FolderPen { size: 14 }
                }
                button {
                    class: "icon-button",
                    r#type: "button",
                    aria_label: if archived { format!("Restore {}", project.name) } else { format!("Archive {}", project.name) },
                    title: if archived { "Restore project" } else { "Archive project" },
                    disabled: busy,
                    onclick: move |_| on_archive.call(archive_target.clone()),
                    if archived { FolderUp { size: 14 } } else { Archive { size: 14 } }
                }
                button {
                    class: "icon-button",
                    r#type: "button",
                    aria_label: "Delete {project.name}",
                    title: "Delete {project.name}",
                    disabled: busy,
                    onclick: move |_| on_delete.call(delete_target.clone()),
                    Trash { size: 14 }
                }
            }
        }
    }
}
