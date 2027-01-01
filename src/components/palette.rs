use std::time::Duration;

use dioxus::prelude::*;
use lucide_dioxus::{CornerDownLeft, Search, X};

use crate::{
    app::SEARCH_SHORTCUT,
    commands::{self, Command, CommandGroup, RECENT_LIMIT},
    components::{IconButton, RouteIcon},
    database,
    router::Route,
};

#[derive(Clone, Copy)]
pub struct SearchRequests(pub Signal<u64>);

impl SearchRequests {
    pub fn open(mut self) {
        *self.0.write() += 1;
    }
}

#[component]
pub fn SidebarSearch(collapsed: bool) -> Element {
    let search = use_context::<SearchRequests>();
    rsx! {
        button {
            class: "button search-trigger rail-trigger",
            r#type: "button",
            aria_label: "Quick search",
            aria_describedby: collapsed.then_some("rail-search-tip"),
            aria_haspopup: "dialog",
            aria_controls: "command-palette",
            onclick: move |_| search.open(),
            span { class: "route-icon", aria_hidden: "true", Search { size: 17 } }
            span { class: "sidebar-copy", aria_hidden: "true", "Quick search" }
            kbd { class: "sidebar-shortcut", aria_hidden: "true", "{SEARCH_SHORTCUT}" }
            span { class: "rail-tooltip", id: "rail-search-tip", role: "tooltip",
                span { "Quick search · {SEARCH_SHORTCUT}" }
            }
        }
    }
}

#[component]
pub fn HeaderSearch() -> Element {
    let search = use_context::<SearchRequests>();
    rsx! {
        button {
            id: "quick-search",
            class: "button header-search",
            r#type: "button",
            aria_label: "Quick search",
            aria_haspopup: "dialog",
            aria_controls: "command-palette",
            aria_keyshortcuts: if cfg!(target_os = "macos") { "Meta+K" } else { "Control+K" },
            "data-shortcut-modifier": if cfg!(target_os = "macos") { "meta" } else { "control" },
            title: "Quick search ({SEARCH_SHORTCUT})",
            onclick: move |_| search.open(),
            span { class: "route-icon", aria_hidden: "true", Search { size: 16 } }
            span { class: "header-search-label", aria_hidden: "true", "Search" }
            kbd { class: "header-search-shortcut", aria_hidden: "true", "{SEARCH_SHORTCUT}" }
        }
    }
}

#[derive(Clone, PartialEq)]
struct Results {
    groups: Vec<(CommandGroup, Vec<Command>)>,
    pending: bool,
    unavailable: bool,
}

impl Results {
    fn routes(&self) -> impl Iterator<Item = Route> + '_ {
        self.groups
            .iter()
            .flat_map(|(_, commands)| commands.iter().map(|command| command.route))
    }

    fn selected(&self, preferred: Option<Route>) -> Option<Route> {
        preferred
            .filter(|route| self.routes().any(|item| item == *route))
            .or_else(|| self.routes().next())
    }

    fn step(&self, preferred: Option<Route>, forward: bool) -> Option<Route> {
        let routes = self.routes().collect::<Vec<_>>();
        let current = self.selected(preferred)?;
        let index = routes.iter().position(|route| *route == current)?;
        let delta = if forward { 1 } else { routes.len() - 1 };
        Some(routes[(index + delta) % routes.len()])
    }
}

fn option_id(route: Route) -> String {
    format!("command-option-{}", route.to_string().replace('/', "-"))
}

fn dismiss(focus_page: bool) {
    let action = document::eval(
        "const focusPage = await dioxus.recv();
         if (window.dismissSynapsePalette) window.dismissSynapsePalette(focusPage);
         else document.getElementById('command-palette')?.close();",
    );
    let _ = action.send(focus_page);
}

#[component]
pub fn CommandPalette() -> Element {
    let requests = use_context::<SearchRequests>().0;
    let mut query = use_signal(String::new);
    let mut active = use_signal(|| None::<Route>);
    let mut executed = use_signal(|| false);
    let mut recent = use_signal(Vec::<Route>::new);
    let navigator = use_navigator();
    let current = use_route::<Route>();

    use_future(move || async move {
        let mut store = document::eval(
            "try { dioxus.send(JSON.parse(localStorage.getItem('synapse.commandHistory')) ?? []); }
             catch { dioxus.send([]); }",
        );
        if let Ok(routes) = store.recv::<Vec<String>>().await {
            if recent.peek().is_empty() {
                let mut restored = Vec::new();
                for route in routes
                    .into_iter()
                    .take(RECENT_LIMIT)
                    .rev()
                    .filter_map(|path| path.parse().ok())
                {
                    commands::remember(&mut restored, route);
                }
                recent.set(restored);
            }
        }
    });

    use_effect(move || {
        if requests() == 0 {
            return;
        }
        query.set(String::new());
        active.set(None);
        executed.set(false);
        document::eval(
            "const palette = document.getElementById('command-palette');
             delete palette.dataset.closing;
             if (!palette.open) palette.showModal();
             document.getElementById('palette-query').focus();",
        );
    });

    let lookup = use_resource(move || {
        let text = query.read().trim().to_owned();
        async move {
            if text.is_empty() {
                return (text, Ok((Vec::new(), Vec::new())));
            }
            tokio::time::sleep(Duration::from_millis(110)).await;
            let term = text.clone();
            let records =
                database::workspace(move |db| database::search_workspace(db, &term)).await;
            (text, records)
        }
    });

    let recent_records = use_resource(move || {
        let routes = recent
            .read()
            .iter()
            .copied()
            .filter(|route| {
                matches!(
                    route,
                    Route::ProjectDetails { .. } | Route::ConversationDetails { .. }
                )
            })
            .collect::<Vec<_>>();
        async move {
            if routes.is_empty() {
                return Ok(Vec::new());
            }
            database::workspace(move |db| commands::recent_records(db, &routes)).await
        }
    });

    let results = use_memo(move || {
        let text = query.read().trim().to_owned();
        let recents = recent.read();
        let mut groups = Vec::new();
        if text.is_empty() && !recents.is_empty() {
            let records = recent_records.read();
            let entries = records.as_ref().and_then(|result| result.as_ref().ok());
            groups.push((
                CommandGroup::Recent,
                recents
                    .iter()
                    .copied()
                    .filter_map(|route| {
                        Command::registered(route).or_else(|| {
                            entries?
                                .iter()
                                .find(|command| command.route == route)
                                .cloned()
                        })
                    })
                    .collect(),
            ));
        }
        let navigation = commands::registered(CommandGroup::Navigation, &text);
        let providers = commands::registered(CommandGroup::Providers, &text);
        let mut pending = false;
        let mut unavailable = false;
        if !text.is_empty() {
            match &*lookup.read() {
                Some((term, Ok((projects, conversations)))) if *term == text => {
                    groups.push((
                        CommandGroup::Projects,
                        projects.iter().cloned().map(Command::project).collect(),
                    ));
                    groups.push((
                        CommandGroup::Conversations,
                        conversations
                            .iter()
                            .cloned()
                            .map(Command::conversation)
                            .collect(),
                    ));
                }
                Some((term, Err(_))) if *term == text => unavailable = true,
                _ => pending = true,
            }
        }
        for (group, mut entries) in [
            (CommandGroup::Navigation, navigation),
            (CommandGroup::Providers, providers),
        ] {
            if text.is_empty() {
                entries.retain(|command| !recents.contains(&command.route));
            }
            groups.push((group, entries));
        }

        groups.retain(|(_, commands)| !commands.is_empty());
        Results {
            groups,
            pending,
            unavailable,
        }
    });

    let choose = use_callback(move |route: Route| {
        if executed() {
            return;
        }
        executed.set(true);
        let history = recent.with_mut(|routes| {
            commands::remember(routes, route);
            routes.iter().map(ToString::to_string).collect::<Vec<_>>()
        });
        let store = document::eval(
            "localStorage.setItem('synapse.commandHistory', JSON.stringify(await dioxus.recv()));",
        );
        let _ = store.send(history);
        let navigate = route != current;
        dismiss(navigate);
        if navigate {
            navigator.push(route);
        }
    });

    let results_view = results.read();
    let selection = results_view.selected(active());
    rsx! {
        dialog {
            id: "command-palette",
            class: "palette command-palette",
            aria_label: "Command palette",
            onkeydown: move |event| {
                if event.key() == Key::Escape && !event.is_composing() {
                    event.prevent_default();
                    dismiss(false);
                }
            },
            div { class: "palette-search",
                span { class: "route-icon", aria_hidden: "true", Search { size: 20 } }
                input {
                    id: "palette-query",
                    r#type: "text",
                    role: "combobox",
                    autocomplete: "off",
                    autofocus: true,
                    maxlength: "160",
                    aria_label: "Search commands, projects, and conversations",
                    aria_autocomplete: "list",
                    aria_controls: "palette-results",
                    aria_expanded: if results_view.groups.is_empty() { "false" } else { "true" },
                    aria_activedescendant: selection.map(option_id),
                    placeholder: "Search commands, projects, conversations…",
                    value: "{query}",
                    oninput: move |event| {
                        query.set(event.value());
                        active.set(None);
                        document::eval("document.getElementById('palette-scroller').scrollTop = 0;");
                    },
                    onkeydown: move |event| {
                        if event.is_composing() || executed() { return; }
                        let view = results.read();
                        let selected = view.selected(active());
                        match event.key() {
                            Key::ArrowDown | Key::ArrowUp => {
                                let Some(target) = view.step(selected, event.key() == Key::ArrowDown) else { return; };
                                event.prevent_default();
                                active.set(Some(target));
                                let scroll = document::eval("document.getElementById(await dioxus.recv())?.scrollIntoView({block:'nearest'});");
                                let _ = scroll.send(option_id(target));
                            }
                            Key::Enter => {
                                event.prevent_default();
                                if let Some(route) = selected { choose.call(route); }
                            }
                            _ => {}
                        }
                    }
                }
                IconButton { label: "Close command palette", onclick: move |_| dismiss(false), X { size: 17 } }
            }

            div { id: "palette-scroller", class: "palette-content",
                div { id: "palette-results", role: "listbox", aria_label: "Search results",
                    for (group, commands) in &results_view.groups {
                        div { class: "palette-group", key: "{group.label()}", role: "group", aria_label: group.label(),
                            p { class: "palette-label", aria_hidden: "true", "{group.label()}" }
                            for command in commands {
                                {
                                    let route = command.route;
                                    rsx! {
                                        div {
                                            key: "{route}",
                                            id: option_id(route),
                                            class: "palette-option",
                                            role: "option",
                                            aria_selected: if selection == Some(route) { "true" } else { "false" },
                                            onmousedown: move |event| event.prevent_default(),
                                            onmousemove: move |_| { if active() != Some(route) { active.set(Some(route)); } },
                                            onclick: move |_| choose.call(route),
                                            span { class: "palette-option-icon", RouteIcon { route, size: 16 } }
                                            span { class: "palette-option-copy",
                                                strong { "{command.title}" }
                                                if !command.detail.is_empty() {
                                                    span { "{command.detail}" }
                                                }
                                            }
                                            if selection == Some(route) {
                                                span { class: "route-icon palette-return", aria_hidden: "true", CornerDownLeft { size: 15 } }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if results_view.pending {
                    p { class: "palette-message", role: "status", "Searching workspace…" }
                } else if results_view.unavailable {
                    p { class: "palette-message", role: "status", "Project and conversation search is unavailable." }
                } else if results_view.groups.is_empty() {
                    div { class: "palette-empty", role: "status",
                        strong { "No results found" }
                        p { "Try a project name, conversation title, provider, or page." }
                    }
                }
            }
            footer { class: "palette-footer",
                span { kbd { "↑" } kbd { "↓" } " Navigate" }
                span { kbd { "↵" } " Open" }
                span { kbd { "Esc" } " Close" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_survives_new_groups_and_wraps_between_them() {
        let overview = Route::Overview {};
        let provider = Route::ProviderDetails {
            provider: crate::models::Provider::Cursor,
        };
        let results = Results {
            groups: vec![
                (
                    CommandGroup::Navigation,
                    vec![Command::registered(overview).unwrap()],
                ),
                (
                    CommandGroup::Providers,
                    vec![Command::registered(provider).unwrap()],
                ),
            ],
            pending: false,
            unavailable: false,
        };
        assert_eq!(results.selected(Some(provider)), Some(provider));
        assert_eq!(results.step(Some(provider), true), Some(overview));
        assert_eq!(results.step(None, false), Some(provider));
        assert_eq!(results.selected(Some(Route::Projects {})), Some(overview));
    }
}
