use dioxus::prelude::*;

use crate::{layouts::DesktopShell, models::Provider, pages::*};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Routable)]
pub enum Route {
    #[layout(DesktopShell)]
    #[route("/")]
    Overview {},
    #[route("/projects")]
    Projects {},
    #[route("/projects/:id")]
    ProjectDetails { id: i64 },
    #[route("/conversations")]
    Conversations {},
    #[route("/conversations/:id")]
    ConversationDetails { id: i64 },
    #[route("/context-flow")]
    ContextFlow {},
    #[route("/memory")]
    Memory {},
    #[route("/skills")]
    Skills {},
    #[route("/analytics")]
    Analytics {},
    #[route("/integrations")]
    Integrations {},
    #[route("/integrations/:provider")]
    ProviderDetails { provider: Provider },
    #[route("/feedback")]
    Feedback {},
    #[route("/settings")]
    Settings {},
    #[route("/help")]
    Help {},
}

impl Route {
    pub const WORKSPACE: [Self; 7] = [
        Self::Overview {},
        Self::Memory {},
        Self::Projects {},
        Self::Skills {},
        Self::Conversations {},
        Self::Integrations {},
        Self::Analytics {},
    ];
    pub const SYSTEM: [Self; 3] = [Self::Feedback {}, Self::Settings {}, Self::Help {}];

    pub fn parent(self) -> Option<Self> {
        match self {
            Self::ProjectDetails { .. } => Some(Self::Projects {}),
            Self::ConversationDetails { .. } => Some(Self::Conversations {}),
            Self::ProviderDetails { .. } => Some(Self::Integrations {}),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Overview {} => "Home",
            Self::Memory {} => "Wiki",
            Self::Projects {} => "Contexts",
            Self::ProjectDetails { .. } => "Context details",
            Self::Skills {} => "Skills",
            Self::Conversations {} => "Chats",
            Self::ConversationDetails { .. } => "Chat details",
            Self::ContextFlow {} => "Context Flow",
            Self::Integrations {} => "Sources",
            Self::ProviderDetails { provider } => provider.label(),
            Self::Analytics {} => "Analytics",
            Self::Feedback {} => "Feedback",
            Self::Settings {} => "Settings",
            Self::Help {} => "Help",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Overview {} => "Resume your recent work across local AI sessions.",
            Self::Memory {} => "Search, create, and organize reusable workspace knowledge.",
            Self::Projects {} | Self::ProjectDetails { .. } => {
                "Organize source files, conversations, and decisions by context."
            }
            Self::Skills {} => "Manage the installed /synapse handoff skill and MCP server.",
            Self::Conversations {} | Self::ConversationDetails { .. } => {
                "Browse, search, bookmark, and export saved AI chats."
            }
            Self::ContextFlow {} => "Trace how context moves from sources into AI sessions.",
            Self::Integrations {} | Self::ProviderDetails { .. } => {
                "Manage detected AI tools, export imports, and provider connections."
            }
            Self::Analytics {} => "Real counts of conversations, messages, memories, and tokens.",
            Self::Feedback {} => "Save local feedback notes or export diagnostics.",
            Self::Settings {} => "Manage your appearance and keyboard shortcuts.",
            Self::Help {} => "CLI commands, /synapse handoff, and MCP setup guide.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_navigation_destinations_round_trip() {
        for route in Route::WORKSPACE.into_iter().chain(Route::SYSTEM).chain([
            Route::ProjectDetails { id: 14 },
            Route::ConversationDetails { id: 23 },
            Route::ProviderDetails {
                provider: Provider::ClaudeCode,
            },
        ]) {
            assert_eq!(route.to_string().parse::<Route>().unwrap(), route);
        }
    }
}
