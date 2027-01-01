use dioxus::{html::input_data::MouseButton, prelude::*};

#[component]
pub fn ScrollableList(
    #[props(into)] label: String,
    #[props(default = 360)] max_height: u32,
    #[props(default)] ordered: bool,
    #[props(default, into)] list_class: String,
    children: Element,
) -> Element {
    rsx! {
        div {
            class: "ui-scroll-list overflow-y-auto",
            style: "max-block-size: {max_height}px;",
            role: "region",
            aria_label: label,
            tabindex: "0",
            if ordered {
                ol { class: "ui-list {list_class}", role: "list", {children} }
            } else {
                ul { class: "ui-list {list_class}", role: "list", {children} }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SplitAxis {
    #[default]
    SideBySide,
    Stacked,
}

impl SplitAxis {
    fn along(self, event: &PointerEvent) -> f64 {
        let point = event.client_coordinates();
        match self {
            Self::SideBySide => point.x,
            Self::Stacked => point.y,
        }
    }

    fn step(self, key: Key) -> Option<i32> {
        match (self, key) {
            (Self::SideBySide, Key::ArrowLeft) | (Self::Stacked, Key::ArrowUp) => Some(-1),
            (Self::SideBySide, Key::ArrowRight) | (Self::Stacked, Key::ArrowDown) => Some(1),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitSize {
    pub preferred: u32,
    pub min: u32,
    pub max: u32,
}

impl SplitSize {
    fn bounds(self) -> (u32, u32) {
        (self.min, self.max.max(self.min))
    }

    fn clamp(self, size: i64) -> u32 {
        let (min, max) = self.bounds();
        size.clamp(i64::from(min), i64::from(max)) as u32
    }
}

#[derive(Clone, Copy)]
struct Drag {
    pointer: i32,
    origin: f64,
    size: u32,
}

#[component]
pub fn ResizablePanels(
    #[props(into)] id: String,
    #[props(into)] label: String,
    size: SplitSize,
    on_resize: EventHandler<u32>,
    first: Element,
    second: Element,
    #[props(default)] axis: SplitAxis,
    #[props(default)] disabled: bool,
) -> Element {
    let mut drag = use_signal(|| None::<Drag>);
    let handle_id = format!("{id}-handle");
    let width = size.clamp(i64::from(size.preferred));
    let (min, max) = size.bounds();
    let side_by_side = axis == SplitAxis::SideBySide;

    rsx! {
        div {
            class: "ui-split grid",
            "data-direction": if side_by_side { "row" } else { "column" },
            "data-dragging": drag.read().is_some(),
            style: "--split-size: {width}px;",
            div { class: "ui-split-pane", id: "{id}-first", {first} }
            div {
                class: "ui-split-handle",
                id: handle_id.clone(),
                role: "separator",
                tabindex: if disabled { "-1" } else { "0" },
                aria_label: label,
                aria_controls: "{id}-first",
                aria_orientation: if side_by_side { "vertical" } else { "horizontal" },
                aria_valuemin: "{min}",
                aria_valuemax: "{max}",
                aria_valuenow: "{width}",
                aria_valuetext: "{width} pixels",
                aria_disabled: if disabled { "true" } else { "false" },
                onpointerdown: move |event| {
                    if disabled || !event.is_primary() || event.trigger_button().is_some_and(|button| button != MouseButton::Primary) {
                        return;
                    }
                    let pointer = event.pointer_id();
                    drag.set(Some(Drag { pointer, origin: axis.along(&event), size: width }));
                    let action = document::eval(
                        "const [id, pointer] = await dioxus.recv();
                         try { document.getElementById(id)?.setPointerCapture(pointer); } catch { /* pointer already ended */ }",
                    );
                    let _ = action.send((&handle_id, pointer));
                },
                onpointermove: move |event| {
                    if let Some(active) = drag() {
                        if !disabled && active.pointer == event.pointer_id() {
                            let delta = (axis.along(&event) - active.origin).round() as i64;
                            let next = size.clamp(i64::from(active.size).saturating_add(delta));
                            if next != width { on_resize.call(next); }
                        }
                    }
                },
                onpointerup: move |event| {
                    if drag().is_some_and(|active| active.pointer == event.pointer_id()) { drag.set(None); }
                },
                onpointercancel: move |event| {
                    if drag().is_some_and(|active| active.pointer == event.pointer_id()) { drag.set(None); }
                },
                onlostpointercapture: move |event| {
                    if drag().is_some_and(|active| active.pointer == event.pointer_id()) { drag.set(None); }
                },
                onkeydown: move |event| {
                    if disabled { return; }
                    let next = match event.key() {
                        Key::Home => min,
                        Key::End => max,
                        key => {
                            let Some(direction) = axis.step(key) else { return; };
                            let step = if event.modifiers().shift() { 32 } else { 8 };
                            size.clamp(i64::from(width) + i64::from(direction * step))
                        }
                    };
                    event.prevent_default();
                    if next != width { on_resize.call(next); }
                },
            }
            div { class: "ui-split-pane", {second} }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_sizes_stay_within_limits() {
        let size = SplitSize {
            preferred: 140,
            min: 80,
            max: 320,
        };
        assert_eq!(size.clamp(-20), 80);
        assert_eq!(size.clamp(140), 140);
        assert_eq!(size.clamp(i64::MAX), 320);
        assert_eq!(SplitSize { max: 24, ..size }.clamp(120), 80);
    }
}
