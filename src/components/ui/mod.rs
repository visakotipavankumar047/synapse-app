use dioxus::prelude::*;

mod feedback;
mod fields;
mod layout;
mod navigation;
mod overlays;

pub use feedback::*;
pub use fields::*;
pub use layout::*;
pub use navigation::*;
pub use overlays::*;

/// Load alongside Synapse's tokens, base styles, animations, and Tailwind output.
pub const STYLESHEET: Asset = asset!("/assets/styles/ui.css");

fn focus(id: String) {
    let action = document::eval("document.getElementById(await dioxus.recv())?.focus();");
    let _ = action.send(id);
}
