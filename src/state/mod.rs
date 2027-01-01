use std::{future::Future, path::PathBuf, str::FromStr};

use dioxus::prelude::*;

#[derive(Clone, Copy)]
pub struct WorkspaceRevision(pub Signal<u64>);

use crate::integrations::{
    sync::{self, ConversationSyncReport},
    AdapterResult,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ConversationSyncStatus {
    #[default]
    Idle,
    Running,
    Finished(ConversationSyncReport),
    Failed,
}

impl ConversationSyncStatus {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Idle => "Ready to sync",
            Self::Running => "Syncing conversations…",
            Self::Finished(report) if report.failures > 0 => "Some sources need attention",
            Self::Finished(report) if report.checked == 0 => "No local histories found",
            Self::Finished(_) => "Conversations up to date",
            Self::Failed => "Conversation sync failed",
        }
    }
}

#[derive(Clone, Copy)]
pub struct ConversationSync {
    pub status: Signal<ConversationSyncStatus>,
    pub revision: Signal<u64>,
}

impl ConversationSync {
    pub fn refresh(self) {
        self.start(sync::sync_local());
    }

    pub fn import(self, provider: String, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.start(sync::sync_exports(provider, paths));
        }
    }

    fn start(
        mut self,
        operation: impl Future<Output = AdapterResult<ConversationSyncReport>> + 'static,
    ) {
        if matches!(*self.status.peek(), ConversationSyncStatus::Running) {
            return;
        }
        self.status.set(ConversationSyncStatus::Running);
        dioxus::core::spawn_forever(async move {
            match operation.await {
                Ok(report) => {
                    if report.processed > 0 {
                        *self.revision.write() += 1;
                    }
                    self.status.set(ConversationSyncStatus::Finished(report));
                }
                Err(error) => {
                    tracing::warn!(%error, "Conversation sync could not start");
                    self.status.set(ConversationSyncStatus::Failed);
                }
            }
        });
    }
}

pub fn apply_theme(mut preference: Signal<Option<Theme>>, theme: Theme) {
    preference.set(Some(theme));
    let change = document::eval(
        "const theme = await dioxus.recv(); localStorage.setItem('synapse.theme', theme);",
    );
    let _ = change.send(theme.value());
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn value(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn opposite(self, system_dark: bool) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::System if system_dark => Self::Light,
            Self::System | Self::Light => Self::Dark,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

impl FromStr for Theme {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|theme| theme.value() == value)
            .ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_switches_the_effective_appearance() {
        assert_eq!(Theme::System.opposite(true), Theme::Light);
        assert_eq!(Theme::System.opposite(false), Theme::Dark);
        assert_eq!(Theme::Light.opposite(true), Theme::Dark);
        assert_eq!(Theme::Dark.opposite(false), Theme::Light);
    }

    #[test]
    fn appearance_preferences_round_trip() {
        for theme in Theme::ALL {
            assert_eq!(theme.value().parse(), Ok(theme));
        }
        assert!("unknown".parse::<Theme>().is_err());
    }
}
