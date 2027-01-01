use std::collections::HashMap;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, Utc};
use dioxus::prelude::*;
use lucide_dioxus::{
    ArrowUpRight, BrainCircuit, ChevronLeft, ChevronRight, FolderClosed, MessagesSquare, Plug,
};
use synapse::ui::{EmptyState, Skeleton, SkeletonShape};

use crate::{
    database,
    models::{Conversation, OverviewData, Project, Provider},
    router::Route,
    state::WorkspaceRevision,
};

const HEATMAP_WEEKS: i64 = 48;

#[derive(Clone)]
struct ResumeItem {
    route: Route,
    title: String,
    summary: String,
    prompt: String,
    open_label: String,
    provider_label: Option<String>,
}

fn relative_time(timestamp_ms: i64) -> String {
    let Some(then) = DateTime::<Utc>::from_timestamp_millis(timestamp_ms) else {
        return "Date unavailable".to_owned();
    };
    let delta = Utc::now().signed_duration_since(then);
    let secs = delta.num_seconds().max(0);
    if secs < 60 {
        "just now".to_owned()
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86400)
    }
}

fn resume_items(data: &OverviewData) -> Vec<ResumeItem> {
    if !data.conversations.is_empty() {
        return data
            .conversations
            .iter()
            .map(|c: &Conversation| {
                let provider = Provider::display_name(&c.provider).to_owned();
                let summary = match &c.project {
                    Some(project) => {
                        format!("Continue your {provider} session linked to {project}.")
                    }
                    None => format!("Continue your {provider} session from your local workspace."),
                };
                ResumeItem {
                    route: Route::ConversationDetails { id: c.id },
                    title: c.title.clone(),
                    summary,
                    prompt: format!(
                        "$synapse Get context on \"{}\" and continue from the latest decision.",
                        c.title
                    ),
                    open_label: format!("Open {provider}"),
                    provider_label: Some(provider),
                }
            })
            .collect();
    }

    data.projects
        .iter()
        .map(|p: &Project| {
            let summary = if p.description.is_empty() {
                "Organize files, conversations, and project memories in this local workspace."
                    .to_owned()
            } else {
                p.description.clone()
            };
            ResumeItem {
                route: Route::ProjectDetails { id: p.id },
                title: p.name.clone(),
                summary,
                prompt: format!(
                    "$synapse Summarize context and recent decisions for project \"{}\".",
                    p.name
                ),
                open_label: "Open project".to_owned(),
                provider_label: None,
            }
        })
        .collect()
}

fn activity_level(count: i64) -> u8 {
    match count {
        0 => 0,
        1 => 1,
        2..=3 => 2,
        4..=6 => 3,
        _ => 4,
    }
}

fn build_heatmap(
    activity_days: &[(String, i64)],
) -> (Vec<Option<&'static str>>, Vec<Vec<(NaiveDate, i64)>>) {
    let counts: HashMap<String, i64> = activity_days.iter().cloned().collect();
    let today = Local::now().date_naive();
    // Align end column to the current week's Saturday (Sun..Sat rows).
    let days_from_sun = today.weekday().num_days_from_sunday() as i64;
    let current_week_sun = today - Duration::days(days_from_sun);
    let start_sun = current_week_sun - Duration::weeks(HEATMAP_WEEKS - 1);

    let mut month_labels = Vec::with_capacity(HEATMAP_WEEKS as usize);
    let mut columns = Vec::with_capacity(HEATMAP_WEEKS as usize);
    let mut prev_month = 0u32;

    for w in 0..HEATMAP_WEEKS {
        let week_sun = start_sun + Duration::weeks(w);
        let month = week_sun.month();
        let label = if w > 0 && month != prev_month {
            match month {
                1 => Some("Jan"),
                2 => Some("Feb"),
                3 => Some("Mar"),
                4 => Some("Apr"),
                5 => Some("May"),
                6 => Some("Jun"),
                7 => Some("Jul"),
                8 => Some("Aug"),
                9 => Some("Sep"),
                10 => Some("Oct"),
                11 => Some("Nov"),
                12 => Some("Dec"),
                _ => None,
            }
        } else {
            None
        };
        prev_month = month;
        month_labels.push(label);

        let mut col = Vec::with_capacity(7);
        for d in 0..7 {
            let day = week_sun + Duration::days(d);
            let key = day.format("%Y-%m-%d").to_string();
            let count = counts.get(&key).copied().unwrap_or(0);
            col.push((day, count));
        }
        columns.push(col);
    }

    (month_labels, columns)
}

#[component]
pub fn Overview() -> Element {
    let revision = use_context::<WorkspaceRevision>().0;
    let mut active_index = use_signal(|| 0usize);
    let mut copied = use_signal(|| false);

    let mut snapshot = use_resource(move || {
        revision.read();
        database::workspace(database::overview)
    });

    let rendered = match &*snapshot.read() {
        Some(Ok(data)) => {
            let items = resume_items(data);
            let idx = if items.is_empty() {
                0
            } else {
                active_index() % items.len()
            };
            let current = items.get(idx).cloned();
            let latest = data.conversations.first().cloned();
            let (month_labels, columns) = build_heatmap(&data.activity_days);
            let total_items = items.len();

            rsx! {
                div { class: "ov-shell",
                    header { class: "ov-hero-heading",
                        h1 { "Resume your recent work" }
                        p { "Pick up forgotten threads, revisit decisions, and turn past work into your next step." }
                    }

                    if let Some(item) = current {
                        {
                            let prompt_to_copy = item.prompt.clone();
                            let open_route = item.route;
                            rsx! {
                                section { class: "ov-resume-card", aria_label: "Resume recent work",
                                    div { class: "ov-resume-top",
                                        span { class: "ov-resume-icon", aria_hidden: "true",
                                            if item.provider_label.is_some() {
                                                MessagesSquare { size: 15 }
                                            } else {
                                                FolderClosed { size: 15 }
                                            }
                                        }
                                        strong { class: "ov-resume-title", "{item.title}" }
                                        Link {
                                            to: open_route,
                                            class: "icon-button ov-resume-more",
                                            aria_label: "Open details",
                                            title: "Open details",
                                            "⋯"
                                        }
                                    }
                                    p { class: "ov-resume-summary", "{item.summary}" }
                                    pre { class: "ov-prompt-box", "{item.prompt}" }
                                    div { class: "ov-resume-footer",
                                        div { class: "ov-carousel",
                                            button {
                                                class: "ov-carousel-btn",
                                                r#type: "button",
                                                aria_label: "Previous item",
                                                disabled: total_items <= 1,
                                                onclick: move |_| {
                                                    if total_items > 1 {
                                                        copied.set(false);
                                                        active_index.set((idx + total_items - 1) % total_items);
                                                    }
                                                },
                                                ChevronLeft { size: 14 }
                                            }
                                            div { class: "ov-dots", aria_hidden: "true",
                                                for dot in 0..total_items {
                                                    span {
                                                        key: "{dot}",
                                                        class: if dot == idx { "ov-dot ov-dot-active" } else { "ov-dot" },
                                                    }
                                                }
                                            }
                                            button {
                                                class: "ov-carousel-btn",
                                                r#type: "button",
                                                aria_label: "Next item",
                                                disabled: total_items <= 1,
                                                onclick: move |_| {
                                                    if total_items > 1 {
                                                        copied.set(false);
                                                        active_index.set((idx + 1) % total_items);
                                                    }
                                                },
                                                ChevronRight { size: 14 }
                                            }
                                        }
                                        div { class: "ov-resume-actions",
                                            button {
                                                class: "button secondary-button ov-copy-btn",
                                                r#type: "button",
                                                onclick: move |_| {
                                                    let text = prompt_to_copy.clone();
                                                    let action = document::eval(
                                                        "const text = await dioxus.recv();
                                                         try { await navigator.clipboard.writeText(text); } catch {}",
                                                    );
                                                    let _ = action.send(text);
                                                    copied.set(true);
                                                    spawn(async move {
                                                        tokio::time::sleep(std::time::Duration::from_millis(1600)).await;
                                                        copied.set(false);
                                                    });
                                                },
                                                if copied() { "Copied" } else { "Copy prompt" }
                                            }
                                            Link { to: open_route, class: "ov-open-btn",
                                                ArrowUpRight { size: 14 }
                                                "{item.open_label}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        section { class: "ov-resume-card ov-resume-empty", aria_label: "No recent work",
                            EmptyState {
                                icon: rsx! { MessagesSquare { size: 20 } },
                                title: "No recent work yet",
                                description: "Create a project or import a conversation from Integrations to resume it here.",
                                action: rsx! {
                                    div { class: "ov-empty-actions",
                                        Link { to: Route::Projects {}, class: "button primary-button", "Go to Projects" }
                                        Link { to: Route::Integrations {}, class: "button secondary-button",
                                            Plug { size: 14 }
                                            "Integrations"
                                        }
                                    }
                                },
                            }
                        }
                    }

                    section { class: "ov-section", aria_label: "Activity heatmap",
                        div { class: "ov-section-head",
                            div { class: "ov-latest-line",
                                if let Some(conv) = latest {
                                    span { class: "ov-muted", "Latest:" }
                                    Link {
                                        to: Route::ConversationDetails { id: conv.id },
                                        class: "ov-latest-link",
                                        "{conv.title}"
                                    }
                                    span { class: "ov-muted", "{relative_time(conv.updated_at)}" }
                                } else {
                                    span { class: "ov-muted", "No conversation activity recorded yet" }
                                }
                            }
                            Link { to: Route::Conversations {}, class: "ov-section-link", "All conversations" }
                        }
                        div { class: "ov-heatmap-card",
                            div { class: "ov-heatmap-months",
                                span { class: "ov-heatmap-day-spacer" }
                                for (i, label) in month_labels.into_iter().enumerate() {
                                    span { key: "{i}", class: "ov-heatmap-month",
                                        if let Some(text) = label { "{text}" }
                                    }
                                }
                            }
                            div { class: "ov-heatmap-body",
                                div { class: "ov-heatmap-days", aria_hidden: "true",
                                    span { "" }
                                    span { "Mon" }
                                    span { "" }
                                    span { "Wed" }
                                    span { "" }
                                    span { "Fri" }
                                    span { "" }
                                }
                                div { class: "ov-heatmap-grid", role: "img", aria_label: "Activity over the past year",
                                    for (w_idx, col) in columns.into_iter().enumerate() {
                                        div { key: "{w_idx}", class: "ov-heatmap-col",
                                            for (d_idx, (day, count)) in col.into_iter().enumerate() {
                                                span {
                                                    key: "{d_idx}",
                                                    class: "ov-heatmap-cell",
                                                    "data-level": "{activity_level(count)}",
                                                    title: format!("{day}: {count} session(s)"),
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            div { class: "ov-heatmap-legend", aria_hidden: "true",
                                span { "Less" }
                                for lvl in 0..=4 {
                                    span { key: "{lvl}", class: "ov-heatmap-cell", "data-level": "{lvl}" }
                                }
                                span { "More" }
                            }
                        }
                    }

                    section { class: "ov-section", aria_label: "Recent contexts",
                        div { class: "ov-section-head",
                            h2 { "Recent Contexts" }
                            Link { to: Route::Projects {}, class: "ov-section-link", "All projects" }
                        }
                        if data.projects.is_empty() {
                            div { class: "ov-contexts-empty",
                                BrainCircuit { size: 15 }
                                span { "Projects and saved context will appear here as you organize your workspace." }
                            }
                        } else {
                            div { class: "ov-contexts-grid",
                                for project in &data.projects {
                                    Link {
                                        key: "{project.id}",
                                        to: Route::ProjectDetails { id: project.id },
                                        class: "ov-context-card",
                                        div { class: "ov-context-top",
                                            FolderClosed { size: 14 }
                                            strong { "{project.name}" }
                                        }
                                        div { class: "ov-context-foot",
                                            span { "{relative_time(project.updated_at)}" }
                                            span { aria_hidden: "true", "⋯" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Some(Err(_)) => rsx! {
            div { class: "ov-shell",
                header { class: "ov-hero-heading",
                    h1 { "Resume your recent work" }
                }
                div { class: "dashboard-notice",
                    p { role: "alert", "Could not read the local workspace." }
                    button { class: "button secondary-button", r#type: "button", onclick: move |_| snapshot.restart(), "Try again" }
                }
            }
        },
        None => rsx! {
            div { class: "ov-shell",
                header { class: "ov-hero-heading",
                    h1 { "Resume your recent work" }
                    p { "Pick up forgotten threads, revisit decisions, and turn past work into your next step." }
                }
                p { class: "sr-only", role: "status", "Loading workspace overview" }
                Skeleton { shape: SkeletonShape::Block, class: "ov-skeleton-hero" }
                Skeleton { shape: SkeletonShape::Block, class: "ov-skeleton-map" }
            }
        },
    };
    rendered
}
