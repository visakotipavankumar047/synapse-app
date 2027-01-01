use dioxus::prelude::*;
use lucide_dioxus::ChevronDown;

use super::{Button, ButtonVariant, Tone};

/// IDs identify a single dialog and its title and description in the document.
pub fn show_dialog(id: &str) {
    let action = document::eval(
        "const dialog = document.getElementById(await dioxus.recv());
         if (dialog && !dialog.open) dialog.showModal();",
    );
    let _ = action.send(id);
}

pub fn close_dialog(id: &str) {
    let action = document::eval("document.getElementById(await dioxus.recv())?.close();");
    let _ = action.send(id);
}

#[component]
pub fn Dialog(
    #[props(into)] id: String,
    #[props(into)] title: String,
    #[props(into)] description: Option<String>,
    #[props(default)] prevent_dismiss: bool,
    #[props(default, into)] class: String,
    children: Element,
    footer: Option<Element>,
) -> Element {
    let described_by = description.as_ref().map(|_| format!("{id}-description"));

    rsx! {
        dialog {
            id: id.clone(),
            class: "ui-dialog {class}",
            aria_labelledby: "{id}-title",
            aria_describedby: described_by,
            onkeydown: move |event| {
                if prevent_dismiss && event.key() == Key::Escape {
                    event.prevent_default();
                }
            },
            header { class: "ui-dialog-heading",
                h2 { id: "{id}-title", "{title}" }
                if let Some(description) = description {
                    p { id: "{id}-description", "{description}" }
                }
            }
            div { class: "ui-dialog-body", {children} }
            if let Some(footer) = footer {
                footer { class: "ui-dialog-footer flex items-center", {footer} }
            }
        }
    }
}

#[component]
pub fn ConfirmDialog(
    #[props(into)] id: String,
    #[props(into)] title: String,
    #[props(into)] description: String,
    #[props(into)] confirm_label: String,
    #[props(default)] destructive: bool,
    #[props(default)] disabled: bool,
    on_confirm: EventHandler<()>,
) -> Element {
    let cancel_id = id.clone();
    let confirm_id = id.clone();

    rsx! {
        Dialog {
            id,
            title,
            description,
            footer: rsx! {
                Button { variant: ButtonVariant::Secondary, autofocus: true,
                    onclick: move |_| close_dialog(&cancel_id), "Cancel" }
                Button {
                    variant: if destructive { ButtonVariant::Destructive } else { ButtonVariant::Primary },
                    disabled,
                    onclick: move |_| {
                        close_dialog(&confirm_id);
                        on_confirm.call(());
                    },
                    "{confirm_label}"
                }
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TooltipAlign {
    Start,
    #[default]
    Center,
    End,
}

/// The tooltip appears on pointer hover and on focus within its trigger. Set the
/// trigger's `aria-describedby` to this tooltip's ID.
#[component]
pub fn Tooltip(
    #[props(into)] id: String,
    #[props(into)] label: String,
    #[props(default)] align: TooltipAlign,
    #[props(default)] disabled: bool,
    children: Element,
) -> Element {
    let mut dismissed = use_signal(|| false);
    rsx! {
        span {
            class: "ui-tooltip-trigger",
            "data-tooltip-hidden": disabled || dismissed(),
            onkeydown: move |event| {
                if !disabled && !dismissed() && event.key() == Key::Escape {
                    event.prevent_default();
                    event.stop_propagation();
                    dismissed.set(true);
                }
            },
            onfocusout: move |_| dismissed.set(false),
            onmouseleave: move |_| dismissed.set(false),
            {children}
            if !disabled {
                span { class: "ui-tooltip", id, role: "tooltip",
                    "data-align": match align { TooltipAlign::Start => "start", TooltipAlign::Center => "center", TooltipAlign::End => "end" },
                    span { "{label}" }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItem {
    pub id: String,
    pub label: String,
    pub disabled: bool,
    pub tone: Tone,
}

impl MenuItem {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            disabled: false,
            tone: Tone::Neutral,
        }
    }
}

fn open_menu(id: &str, from_end: bool) {
    let action = document::eval(
        "const [id, fromEnd] = await dioxus.recv();
         const menu = document.getElementById(id);
         const trigger = document.getElementById(id + '-trigger');
         if (!menu || !trigger) return;
         if (menu.matches(':popover-open')) {
             menu.hidePopover();
             return;
         }
         menu.showPopover({source: trigger});
         trigger.setAttribute('aria-expanded', 'true');
         const anchor = trigger.getBoundingClientRect();
         const x = Math.max(8, Math.min(anchor.left, innerWidth - menu.offsetWidth - 8));
         const below = anchor.bottom + 5;
         const y = below + menu.offsetHeight <= innerHeight - 8
             ? below : Math.max(8, anchor.top - menu.offsetHeight - 5);
         menu.style.left = x + 'px';
         menu.style.top = y + 'px';
         const items = [...menu.querySelectorAll('button:not(:disabled)')];
         (fromEnd ? items.at(-1) : items[0])?.focus();
         const close = () => { if (menu.matches(':popover-open')) menu.hidePopover(); };
         window.addEventListener('resize', close, { once: true });
         menu.addEventListener('toggle', function cleanup(event) {
             if (event.newState === 'closed') {
                 trigger.setAttribute('aria-expanded', 'false');
                 window.removeEventListener('resize', close);
                 menu.removeEventListener('toggle', cleanup);
             }
         });",
    );
    let _ = action.send((id, from_end));
}

fn close_menu(id: &str, restore_focus: bool) {
    let action = document::eval(
        "const [id, restore] = await dioxus.recv();
         if (restore) document.getElementById(id)?.hidePopover();
         if (restore) document.getElementById(id + '-trigger')?.focus();
         else setTimeout(() => document.getElementById(id)?.hidePopover(), 0);",
    );
    let _ = action.send((id, restore_focus));
}

fn move_in_menu(id: &str, direction: &str) {
    let action = document::eval(
        "const [id, direction] = await dioxus.recv();
         const menu = document.getElementById(id);
         if (!menu) return;
         const items = [...menu.querySelectorAll('button:not(:disabled)')];
         if (!items.length) return;
         const index = items.indexOf(document.activeElement);
         const next = direction === 'first' ? 0 : direction === 'last' ? items.length - 1
             : (index + (direction === 'next' ? 1 : -1) + items.length) % items.length;
         items[next].focus();",
    );
    let _ = action.send((id, direction));
}

#[component]
pub fn DropdownMenu(
    #[props(into)] id: String,
    #[props(into)] label: String,
    items: Vec<MenuItem>,
    on_select: EventHandler<String>,
    #[props(default)] disabled: bool,
) -> Element {
    let trigger_id = id.clone();
    let arrow_id = id.clone();
    let menu_id = id.clone();
    let disabled = disabled || items.iter().all(|item| item.disabled);

    rsx! {
        div { class: "ui-dropdown",
            button {
                class: "button secondary-button",
                r#type: "button",
                id: "{id}-trigger",
                aria_haspopup: "menu",
                aria_expanded: "false",
                aria_controls: id.clone(),
                "popovertarget": id.clone(),
                disabled,
                onclick: move |event| {
                    event.prevent_default();
                    open_menu(&trigger_id, false);
                },
                onkeydown: move |event| {
                    if matches!(event.key(), Key::ArrowDown | Key::ArrowUp) {
                        event.prevent_default();
                        open_menu(&arrow_id, event.key() == Key::ArrowUp);
                    }
                },
                "{label}"
                span { class: "inline-flex", aria_hidden: "true", ChevronDown { size: 14 } }
            }
            div {
                id: id.clone(),
                class: "ui-dropdown-menu",
                "popover": "auto",
                role: "menu",
                aria_labelledby: "{id}-trigger",
                onkeydown: move |event| {
                    let direction = match event.key() {
                        Key::ArrowDown => "next",
                        Key::ArrowUp => "previous",
                        Key::Home => "first",
                        Key::End => "last",
                        Key::Escape => {
                            event.prevent_default();
                            close_menu(&menu_id, true);
                            return;
                        }
                        Key::Tab => {
                            close_menu(&menu_id, false);
                            return;
                        }
                        _ => return,
                    };
                    event.prevent_default();
                    move_in_menu(&menu_id, direction);
                },
                for item in items {
                    {
                        let selection = item.id.clone();
                        let menu_id = id.clone();
                        rsx! {
                            button {
                                key: "{item.id}",
                                class: "ui-menu-item",
                                role: "menuitem",
                                r#type: "button",
                                tabindex: "-1",
                                disabled: disabled || item.disabled,
                                "data-tone": item.tone.value(),
                                onclick: move |_| {
                                    close_menu(&menu_id, true);
                                    on_select.call(selection.clone());
                                },
                                "{item.label}"
                            }
                        }
                    }
                }
            }
        }
    }
}
