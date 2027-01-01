use dioxus::prelude::*;

mod app;
mod commands;
mod components;
mod database;
mod error;
mod handoff;
mod integrations;
mod layouts;
mod mcp;
mod models;
mod pages;
mod router;
mod state;

fn main() {
    match handoff::maybe_run_cli() {
        Ok(true) => return,
        Ok(false) => {}
        Err(error) => {
            eprintln!("synapse: {error:#}");
            std::process::exit(1);
        }
    }

    #[cfg(feature = "desktop")]
    dioxus::LaunchBuilder::desktop()
        .with_cfg(desktop_config())
        .launch(app::App);

    #[cfg(not(feature = "desktop"))]
    dioxus::launch(app::App);
}

#[cfg(feature = "desktop")]
fn desktop_config() -> dioxus::desktop::Config {
    use dioxus::desktop::{tao::dpi::LogicalSize, Config, WindowBuilder};

    let window = WindowBuilder::new()
        .with_title("Synapse")
        .with_inner_size(LogicalSize::new(1240.0, 810.0))
        .with_min_inner_size(LogicalSize::new(680.0, 540.0));

    let config = Config::new().with_window(window);
    #[cfg(target_os = "macos")]
    let config = config.with_on_window(|_, _| set_dock_icon());
    config
}

#[cfg(all(target_os = "macos", feature = "desktop"))]
fn set_dock_icon() {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let main_thread = MainThreadMarker::new().expect("desktop windows open on the main thread");
    let png = NSData::with_bytes(include_bytes!("../assets/images/appicon.png"));
    let icon = NSImage::initWithData(NSImage::alloc(), &png).expect("appicon.png is a valid PNG");

    // AppKit requires a non-null icon and access from the main thread.
    unsafe { NSApplication::sharedApplication(main_thread).setApplicationIconImage(Some(&icon)) };
}
