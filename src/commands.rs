use crate::{
    database,
    models::{Conversation, Project, Provider},
    router::Route,
};

pub const RECENT_LIMIT: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandGroup {
    Recent,
    Navigation,
    Projects,
    Conversations,
    Providers,
}

impl CommandGroup {
    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Recent commands",
            Self::Navigation => "Navigation",
            Self::Projects => "Projects",
            Self::Conversations => "Conversations",
            Self::Providers => "AI providers",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub route: Route,
    pub title: String,
    pub detail: String,
}

impl Command {
    pub fn registered(route: Route) -> Option<Self> {
        let title = route.label().to_owned();
        let detail = match route {
            Route::ProviderDetails { .. } => "View provider status",
            route if Route::WORKSPACE.contains(&route) || Route::SYSTEM.contains(&route) => {
                route.description()
            }
            _ => return None,
        };
        Some(Self {
            route,
            title,
            detail: detail.to_owned(),
        })
    }

    pub fn project(project: Project) -> Self {
        Self {
            route: Route::ProjectDetails { id: project.id },
            title: project.name,
            detail: project.description,
        }
    }

    pub fn conversation(conversation: Conversation) -> Self {
        let provider = Provider::display_name(&conversation.provider);
        let detail = conversation.project.map_or_else(
            || provider.to_owned(),
            |project| format!("{provider} · {project}"),
        );
        Self {
            route: Route::ConversationDetails {
                id: conversation.id,
            },
            title: conversation.title,
            detail,
        }
    }

    fn matches(&self, query: &str) -> bool {
        let searchable = format!("{} {} {}", self.title, self.detail, self.route).to_lowercase();
        query
            .split_whitespace()
            .all(|word| searchable.contains(word))
    }
}

/// Registry for built-in commands. Search results add data-driven destinations.
pub fn registered(group: CommandGroup, query: &str) -> Vec<Command> {
    let query = query.to_lowercase();
    match group {
        CommandGroup::Navigation => Route::WORKSPACE
            .into_iter()
            .chain(Route::SYSTEM)
            .filter_map(Command::registered)
            .filter(|command| command.matches(&query))
            .collect(),
        CommandGroup::Providers => Provider::ALL
            .into_iter()
            .map(|provider| Route::ProviderDetails { provider })
            .filter_map(Command::registered)
            .filter(|command| command.matches(&query))
            .collect(),
        _ => Vec::new(),
    }
}

pub fn remember(history: &mut Vec<Route>, route: Route) {
    history.retain(|previous| *previous != route);
    history.insert(0, route);
    history.truncate(RECENT_LIMIT);
}

pub fn recent_records(db: &rusqlite::Connection, routes: &[Route]) -> anyhow::Result<Vec<Command>> {
    let mut commands = Vec::new();
    for route in routes {
        let command = match *route {
            Route::ProjectDetails { id } => database::project(db, id)?.map(Command::project),
            Route::ConversationDetails { id } => {
                database::conversation(db, id)?.map(Command::conversation)
            }
            _ => None,
        };
        commands.extend(command);
    }
    Ok(commands)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_navigation_and_provider_commands() {
        assert_eq!(
            registered(CommandGroup::Navigation, "wiki")[0].route,
            Route::Memory {}
        );
        assert_eq!(registered(CommandGroup::Navigation, "").len(), 10);
        assert_eq!(
            registered(CommandGroup::Providers, "claude code")[0].route,
            Route::ProviderDetails {
                provider: Provider::ClaudeCode
            }
        );
        assert!(registered(CommandGroup::Navigation, "missingword").is_empty());
    }

    #[test]
    fn recents_keep_unique_commands_and_record_destinations() {
        let mut history = Vec::new();
        for route in Route::WORKSPACE {
            remember(&mut history, route);
        }
        remember(&mut history, Route::Conversations {});
        remember(&mut history, Route::ProjectDetails { id: 42 });
        assert_eq!(history.len(), RECENT_LIMIT);
        assert_eq!(history[0], Route::ProjectDetails { id: 42 });
        assert_eq!(history[1], Route::Conversations {});
        assert_eq!(
            history
                .iter()
                .filter(|route| **route == Route::Conversations {})
                .count(),
            1
        );
    }
}
