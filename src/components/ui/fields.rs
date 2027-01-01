use dioxus::prelude::*;
use lucide_dioxus::Search;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    #[default]
    Primary,
    Secondary,
    Ghost,
    Destructive,
}

impl ButtonVariant {
    fn class(self) -> &'static str {
        match self {
            Self::Primary => "primary-button",
            Self::Secondary => "secondary-button",
            Self::Ghost => "ghost-button",
            Self::Destructive => "destructive-button",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonType {
    #[default]
    Button,
    Submit,
    Reset,
}

impl ButtonType {
    fn value(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Submit => "submit",
            Self::Reset => "reset",
        }
    }
}

#[component]
pub fn Button(
    #[props(default)] variant: ButtonVariant,
    #[props(default)] kind: ButtonType,
    #[props(default)] disabled: bool,
    #[props(default, into)] class: String,
    #[props(into)] form: Option<String>,
    onclick: Option<EventHandler<MouseEvent>>,
    #[props(extends = GlobalAttributes)] attributes: Vec<Attribute>,
    children: Element,
) -> Element {
    rsx! {
        button {
            class: "button {variant.class()} {class}",
            r#type: kind.value(),
            form,
            disabled,
            onclick: move |event| {
                if let Some(handler) = onclick {
                    handler.call(event);
                }
            },
            ..attributes,
            {children}
        }
    }
}

#[component]
pub fn IconButton(
    #[props(into)] label: String,
    #[props(default)] disabled: bool,
    #[props(default, into)] class: String,
    onclick: EventHandler<MouseEvent>,
    #[props(extends = GlobalAttributes)] attributes: Vec<Attribute>,
    children: Element,
) -> Element {
    rsx! {
        button {
            class: "icon-button {class}",
            r#type: "button",
            aria_label: label.clone(),
            title: label,
            disabled,
            onclick,
            ..attributes,
            span { class: "inline-flex items-center", aria_hidden: "true", {children} }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputKind {
    #[default]
    Text,
    Email,
    Password,
    Search,
}

impl InputKind {
    fn value(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Email => "email",
            Self::Password => "password",
            Self::Search => "search",
        }
    }
}

#[component]
pub fn InputField(
    #[props(into)] id: String,
    #[props(into)] label: String,
    value: String,
    on_input: EventHandler<String>,
    #[props(default)] kind: InputKind,
    #[props(default)] disabled: bool,
    #[props(default)] required: bool,
    #[props(default)] hide_label: bool,
    #[props(default)] autofocus: bool,
    #[props(into)] placeholder: Option<String>,
    #[props(into)] hint: Option<String>,
    #[props(into)] error: Option<String>,
    max_length: Option<u32>,
) -> Element {
    let description = match (hint.is_some(), error.is_some()) {
        (true, true) => Some(format!("{id}-hint {id}-error")),
        (true, false) => Some(format!("{id}-hint")),
        (false, true) => Some(format!("{id}-error")),
        (false, false) => None,
    };

    rsx! {
        div { class: "ui-field grid",
            label { class: if hide_label { "sr-only" } else { "ui-field-label" }, r#for: id.clone(), "{label}" }
            div { class: "ui-field-control flex items-center", "data-search": kind == InputKind::Search,
                if kind == InputKind::Search {
                    span { class: "ui-input-icon", aria_hidden: "true", Search { size: 16 } }
                }
                input {
                    id: id.clone(),
                    class: "ui-input",
                    r#type: kind.value(),
                    value,
                    placeholder,
                    autofocus,
                    disabled,
                    required,
                    maxlength: max_length.map(|length| length.to_string()),
                    aria_invalid: error.as_ref().map(|_| "true"),
                    aria_describedby: description,
                    oninput: move |event| on_input.call(event.value()),
                }
            }
            if let Some(hint) = hint {
                span { class: "ui-field-hint", id: "{id}-hint", "{hint}" }
            }
            if let Some(ref error) = error {
                span { class: "ui-field-error", id: "{id}-error", "{error}" }
            }
        }
    }
}

#[component]
pub fn SearchInput(
    #[props(into)] id: String,
    #[props(into)] label: String,
    value: String,
    on_input: EventHandler<String>,
    #[props(into)] placeholder: Option<String>,
    #[props(default)] disabled: bool,
) -> Element {
    rsx! {
        InputField { id, label, value, on_input, placeholder, disabled, kind: InputKind::Search, hide_label: true }
    }
}

#[component]
pub fn ToggleSwitch(
    #[props(into)] label: String,
    checked: bool,
    on_change: EventHandler<bool>,
    #[props(default)] disabled: bool,
) -> Element {
    rsx! {
        label { class: "ui-switch inline-flex items-center",
            input {
                class: "ui-switch-input",
                r#type: "checkbox",
                role: "switch",
                checked,
                disabled,
                onchange: move |event| on_change.call(event.checked()),
            }
            span { class: "ui-switch-track", aria_hidden: "true" }
            span { "{label}" }
        }
    }
}
