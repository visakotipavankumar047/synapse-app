use std::rc::Rc;

use dioxus::prelude::*;

use super::focus;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub disabled: bool,
}

impl Choice {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            disabled: false,
        }
    }
}

#[derive(Clone, Copy)]
enum TabMove {
    Previous,
    Next,
    First,
    Last,
}

fn move_tab(choices: &[Choice], current: usize, direction: TabMove) -> Option<usize> {
    let indices: Vec<_> = choices
        .iter()
        .enumerate()
        .filter_map(|(index, choice)| (!choice.disabled).then_some(index))
        .collect();
    let offset = indices.iter().position(|index| *index == current);
    match direction {
        TabMove::First => indices.first().copied(),
        TabMove::Last => indices.last().copied(),
        TabMove::Next => offset.and_then(|index| indices.get((index + 1) % indices.len()).copied()),
        TabMove::Previous => offset.and_then(|index| {
            indices
                .get((index + indices.len() - 1) % indices.len())
                .copied()
        }),
    }
}

#[component]
pub fn Tabs(
    #[props(into)] id: String,
    #[props(into)] label: String,
    choices: Vec<Choice>,
    selected: String,
    on_select: EventHandler<String>,
    #[props(default)] disabled: bool,
) -> Element {
    let choices = Rc::new(choices);
    let selected_index = choices
        .iter()
        .position(|choice| !choice.disabled && choice.id == selected);
    let first = selected_index.or_else(|| move_tab(&choices, 0, TabMove::First));

    rsx! {
        div { class: "ui-tabs flex items-center", role: "tablist", aria_label: label,
            for (index, choice) in choices.iter().enumerate() {
                {
                    let item = choice.id.clone();
                    let group = id.clone();
                    let options = Rc::clone(&choices);
                    rsx! {
                        button {
                            key: "{choice.id}",
                            class: "ui-tab",
                            r#type: "button",
                            role: "tab",
                            id: "{id}-tab-{choice.id}",
                            aria_controls: "{id}-panel-{choice.id}",
                            aria_selected: if selected_index == Some(index) { "true" } else { "false" },
                            tabindex: if first == Some(index) && !disabled { "0" } else { "-1" },
                            disabled: disabled || choice.disabled,
                            onclick: move |_| on_select.call(item.clone()),
                            onkeydown: move |event| {
                                let direction = match event.key() {
                                    Key::ArrowLeft => TabMove::Previous,
                                    Key::ArrowRight => TabMove::Next,
                                    Key::Home => TabMove::First,
                                    Key::End => TabMove::Last,
                                    _ => return,
                                };
                                event.prevent_default();
                                if let Some(next) = move_tab(&options, index, direction) {
                                    let next = options[next].id.clone();
                                    focus(format!("{group}-tab-{next}"));
                                    on_select.call(next);
                                }
                            },
                            "{choice.label}"
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn TabPanel(
    #[props(into)] group: String,
    #[props(into)] tab: String,
    active: bool,
    children: Element,
) -> Element {
    rsx! {
        div {
            id: "{group}-panel-{tab}",
            role: "tabpanel",
            aria_labelledby: "{group}-tab-{tab}",
            hidden: !active,
            tabindex: "0",
            {children}
        }
    }
}

#[component]
pub fn SegmentedControl(
    #[props(into)] name: String,
    #[props(into)] label: String,
    choices: Vec<Choice>,
    selected: String,
    on_select: EventHandler<String>,
    #[props(default)] disabled: bool,
) -> Element {
    rsx! {
        fieldset { class: "ui-segmented inline-flex items-center", disabled,
            legend { class: "sr-only", "{label}" }
            for option in choices {
                {
                    let item = option.id.clone();
                    rsx! {
                        label { class: "ui-segment", key: "{option.id}",
                            input {
                                r#type: "radio",
                                name: name.clone(),
                                value: option.id.clone(),
                                checked: option.id == selected,
                                disabled: option.disabled,
                                onchange: move |_| on_select.call(item.clone()),
                            }
                            span { "{option.label}" }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_navigation_wraps_and_skips_disabled_tabs() {
        let mut options = [
            Choice::new("a", "A"),
            Choice::new("b", "B"),
            Choice::new("c", "C"),
        ];
        options[1].disabled = true;
        assert_eq!(move_tab(&options, 0, TabMove::Next), Some(2));
        assert_eq!(move_tab(&options, 0, TabMove::Previous), Some(2));
        assert_eq!(move_tab(&options, 2, TabMove::Next), Some(0));
        assert_eq!(move_tab(&options, 0, TabMove::Last), Some(2));
        options.iter_mut().for_each(|option| option.disabled = true);
        assert_eq!(move_tab(&options, 0, TabMove::First), None);
    }
}
