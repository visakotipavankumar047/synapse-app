use std::{
    env,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedTool {
    pub id: &'static str,
    pub display_name: &'static str,
    pub installed: bool,
    pub location: Option<PathBuf>,
    pub detail: &'static str,
}

fn find_on_path(bin: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_app_bundle(app_name: &str) -> Option<PathBuf> {
    let sys = Path::new("/Applications").join(app_name);
    if sys.exists() {
        return Some(sys);
    }
    if let Some(home) = env::var_os("HOME") {
        let user = PathBuf::from(home).join("Applications").join(app_name);
        if user.exists() {
            return Some(user);
        }
    }
    None
}

/// Safely detects whether known AI desktop apps or CLIs are installed locally.
/// Never reads cookies, tokens, credentials, or private app databases.
pub fn detect_installed_tools() -> Vec<DetectedTool> {
    let specs: &[(&str, &str, Option<&str>, Option<&str>, &str)] = &[
        (
            "chatgpt",
            "ChatGPT",
            Some("ChatGPT.app"),
            None,
            "Cloud history via account export",
        ),
        (
            "claude",
            "Claude",
            Some("Claude.app"),
            None,
            "Cloud history via account export",
        ),
        (
            "claude-code",
            "Claude Code",
            None,
            Some("claude"),
            "Local project transcripts",
        ),
        (
            "codex",
            "Codex",
            Some("Codex.app"),
            Some("codex"),
            "Local and archived sessions",
        ),
        (
            "cursor",
            "Cursor",
            Some("Cursor.app"),
            Some("cursor"),
            "Local agent and Composer chats",
        ),
        (
            "gemini",
            "Gemini",
            None,
            Some("gemini"),
            "Local Gemini CLI sessions",
        ),
        (
            "antigravity",
            "Antigravity",
            Some("Antigravity.app"),
            Some("agy"),
            "Desktop app (supports /synapse skill)",
        ),
    ];

    specs
        .iter()
        .map(|&(id, display_name, app_name, cli_name, detail)| {
            let location = app_name
                .and_then(find_app_bundle)
                .or_else(|| cli_name.and_then(find_on_path));
            DetectedTool {
                id,
                display_name,
                installed: location.is_some(),
                location,
                detail,
            }
        })
        .collect()
}

/// Registers installed local AI apps/CLIs in SQLite on startup.
/// Only checks standard app/PATH presence; never reads cookies, tokens, or private databases.
pub fn sync_detected_providers(
    conn: &rusqlite::Connection,
    tools: &[DetectedTool],
) -> anyhow::Result<()> {
    let now = chrono::Utc::now();
    for tool in tools {
        let record = crate::models::ProviderRecord {
            id: tool.id.to_owned(),
            display_name: tool.display_name.to_owned(),
            kind: if tool.id == "claude-code" || tool.id == "codex" || tool.id == "gemini" {
                "cli".to_owned()
            } else {
                "desktop".to_owned()
            },
            enabled: tool.installed,
            created_at: now,
            updated_at: now,
        };
        crate::database::ProviderRepo::upsert(conn, &record)?;
        crate::database::ProviderRepo::set_connected(conn, tool.id, tool.installed)?;
    }
    Ok(())
}
