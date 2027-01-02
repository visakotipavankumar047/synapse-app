use dioxus::prelude::*;
use synapse::ui::{self, ToastProvider};

use crate::{
    router::Route,
    state::{ConversationSync, Theme, WorkspaceRevision},
};

const APP_ICON: Asset = asset!("/assets/images/appicon.png");
pub const BRAND_LOGO: Asset = asset!("/assets/images/bglogo.png");
pub const SEARCH_SHORTCUT: &str = if cfg!(target_os = "macos") {
    "⌘ K"
} else {
    "Ctrl K"
};
const GEIST: Asset = asset!("/assets/fonts/Geist.ttf");
const JETBRAINS_MONO: Asset = asset!("/assets/fonts/JetBrainsMono.ttf");
const STYLESHEETS: [Asset; 11] = [
    asset!("/assets/tailwind.css"),
    asset!("/assets/styles/tokens.css"),
    asset!("/assets/styles/base.css"),
    asset!("/assets/styles/components.css"),
    asset!("/assets/styles/animations.css"),
    asset!("/assets/main.css"),
    asset!("/assets/styles/overview.css"),
    asset!("/assets/styles/header.css"),
    asset!("/assets/styles/projects.css"),
    asset!("/assets/styles/conversations.css"),
    ui::STYLESHEET,
];
const SHORTCUTS: Asset = asset!("/assets/shortcuts.js");

/// Resolve every startup asset using the same handler as the desktop webview.
#[cfg(feature = "desktop")]
pub(crate) fn check_ui_assets() -> anyhow::Result<()> {
    use anyhow::{ensure, Context};
    use dioxus::asset_resolver::native::serve_asset;

    for asset in
        STYLESHEETS
            .into_iter()
            .chain([APP_ICON, BRAND_LOGO, GEIST, JETBRAINS_MONO, SHORTCUTS])
    {
        let path = asset.to_string();
        let response = serve_asset(&path).with_context(|| format!("Could not load {path}"))?;
        ensure!(
            response.status().is_success() && !response.body().is_empty(),
            "Missing or empty UI asset: {path}"
        );
    }

    Ok(())
}

#[component]
pub fn App() -> Element {
    let mut revision = use_context_provider(|| WorkspaceRevision(Signal::new(0))).0;
    let sync_status = use_signal(Default::default);
    let sync = use_context_provider(|| ConversationSync {
        status: sync_status,
        revision,
    });
    #[cfg(feature = "desktop")]
    use_future(move || async move {
        sync.refresh();
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(120)).await;
            sync.refresh();
        }
    });
    let mut theme = use_context_provider(|| Signal::new(None::<Theme>));
    use_future(move || async move {
        let mut storage = document::eval("dioxus.send(localStorage.getItem('synapse.theme'));");
        if let Ok(Some(value)) = storage.recv::<Option<String>>().await {
            if theme.peek().is_none() {
                theme.set(value.parse().ok());
            }
        }
    });
    use_future(move || async move {
        let result = tokio::task::spawn_blocking(crate::handoff::ensure_skill_installed).await;
        if let Ok(Err(err)) = result {
            tracing::warn!(%err, "Could not install /synapse skill");
        }
    });
    use_future(move || async move {
        let tools = tokio::task::spawn_blocking(crate::integrations::detect_installed_tools)
            .await
            .unwrap_or_default();
        if !tools.is_empty() {
            let res = crate::database::workspace(move |conn| {
                crate::integrations::detect::sync_detected_providers(conn, &tools)
            })
            .await;
            if res.is_ok() {
                *revision.write() += 1;
            }
        }
    });

    rsx! {
        document::Title { "Synapse" }
        document::Link { rel: "icon", href: APP_ICON }
        for sheet in STYLESHEETS {
            document::Stylesheet { key: "{sheet}", href: sheet }
        }
        document::Style {
            "@font-face {{ font-family: Geist; src: url('{GEIST}') format('truetype'); font-weight: 100 900; font-display: swap; }}
            @font-face {{ font-family: 'JetBrains Mono'; src: url('{JETBRAINS_MONO}') format('truetype'); font-weight: 100 800; font-display: swap; }}"
        }
        document::Script { src: SHORTCUTS }
        div { class: "app", "data-theme": theme().unwrap_or_default().value(),
            ToastProvider { Router::<Route> {} }
        }
    }
}
