use dioxus::prelude::*;
use lucide_dioxus::X;

use super::IconButton;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Neutral,
    Info,
    Success,
    Warning,
    Danger,
}

impl Tone {
    pub(crate) fn value(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Info => "info",
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Danger => "danger",
        }
    }
}

#[component]
pub fn StatusIndicator(#[props(into)] label: String, #[props(default)] tone: Tone) -> Element {
    rsx! {
        span { class: "ui-status inline-flex items-center", "data-tone": tone.value(),
            span { class: "ui-status-dot", aria_hidden: "true" }
            "{label}"
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Indeterminate,
    Determinate {
        completed: u64,
        total: std::num::NonZeroU64,
    },
}

#[component]
pub fn ProgressIndicator(#[props(into)] label: String, progress: Progress) -> Element {
    let (value, max) = match progress {
        Progress::Indeterminate => (None, 1),
        Progress::Determinate { completed, total } => {
            (Some(completed.min(total.get())), total.get())
        }
    };

    rsx! {
        div { class: "ui-progress grid",
            span { class: "ui-progress-label", "{label}" }
            progress { aria_label: label, value: value.map(|value| value.to_string()), max: max.to_string() }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkeletonShape {
    #[default]
    Text,
    Block,
    Circle,
}

#[component]
pub fn Skeleton(
    #[props(default)] shape: SkeletonShape,
    #[props(default, into)] class: String,
) -> Element {
    let shape = match shape {
        SkeletonShape::Text => "text",
        SkeletonShape::Block => "block",
        SkeletonShape::Circle => "circle",
    };
    rsx! { span { class: "ui-skeleton {class}", "data-shape": shape, aria_hidden: "true" } }
}

#[component]
pub fn EmptyState(
    #[props(into)] title: String,
    #[props(into)] description: String,
    icon: Element,
    action: Option<Element>,
) -> Element {
    rsx! {
        div { class: "empty-state",
            span { class: "empty-icon", aria_hidden: "true", {icon} }
            h3 { "{title}" }
            p { "{description}" }
            {action}
        }
    }
}

/// Place cards inside a definition list.
#[component]
pub fn MetricCard(
    #[props(into)] label: String,
    value: String,
    detail: String,
    icon: Element,
) -> Element {
    rsx! {
        div { class: "metric-card",
            dt {
                span { class: "metric-icon", aria_hidden: "true", {icon} }
                "{label}"
            }
            dd {
                strong { "{value}" }
                span { "{detail}" }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastMessage {
    pub title: String,
    pub detail: Option<String>,
    pub tone: Tone,
}

#[derive(Clone, Copy)]
pub struct Toasts {
    messages: Signal<Vec<(u64, ToastMessage)>>,
    next_id: Signal<u64>,
}

impl Toasts {
    /// Notices stay visible until dismissed so there is no reading-time limit.
    pub fn show(mut self, message: ToastMessage) -> u64 {
        let mut next = self.next_id.write();
        *next += 1;
        let id = *next;
        self.messages.write().push((id, message));
        id
    }

    pub fn dismiss(mut self, id: u64) {
        self.messages
            .write()
            .retain(|(message_id, _)| *message_id != id);
    }
}

/// Returns a handle to the nearest [ToastProvider].
pub fn use_toasts() -> Toasts {
    use_context()
}

#[component]
pub fn ToastProvider(children: Element) -> Element {
    let messages = use_signal(Vec::new);
    let next_id = use_signal(|| 0);
    use_context_provider(|| Toasts { messages, next_id });
    rsx! { {children} ToastViewport {} }
}

#[component]
fn ToastViewport() -> Element {
    let toasts = use_toasts();
    rsx! {
        section { class: "ui-toast-viewport", aria_label: "Notifications",
            div { class: "ui-toast-log", aria_live: "polite", aria_relevant: "additions",
                for (id, notice) in toasts.messages.read().iter().filter(|(_, notice)| notice.tone != Tone::Danger) {
                    Toast { key: "{id}", id: *id, notice: notice.clone() }
                }
            }
            div { class: "ui-toast-log", aria_live: "assertive", aria_relevant: "additions",
                for (id, notice) in toasts.messages.read().iter().filter(|(_, notice)| notice.tone == Tone::Danger) {
                    Toast { key: "{id}", id: *id, notice: notice.clone() }
                }
            }
        }
    }
}

#[component]
fn Toast(id: u64, notice: ToastMessage) -> Element {
    let toasts = use_toasts();
    rsx! {
        div { class: "ui-toast", "data-tone": notice.tone.value(),
            div { class: "ui-toast-copy",
                strong { "{notice.title}" }
                if let Some(detail) = notice.detail {
                    p { "{detail}" }
                }
            }
            IconButton { label: format!("Dismiss {}", notice.title), onclick: move |_| toasts.dismiss(id), X { size: 16 } }
        }
    }
}
