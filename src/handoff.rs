use std::io::{self, Read};

use anyhow::{bail, ensure, Context, Result};
use chrono::Utc;
use rusqlite::{Connection, OpenFlags};
use uuid::Uuid;

use crate::{
    database::{
        self, default_database_path, run_migrations, ConversationRepo, ImportRepo, ProjectRepo,
    },
    models::{
        ConversationFilter, ImportedConversation, ImportedMessage, MessageRole, ProjectFilter,
        ProjectSort, Provider,
    },
};

const CHECKPOINT_LIMIT: usize = 64 * 1024;
pub const SYNAPSE_SKILL_MD: &str = include_str!("../skills/synapse/SKILL.md");

/// Installs the embedded `/synapse` / `$synapse` skill into `skill_dir/synapse/SKILL.md`.
/// Safe and idempotent: writes only when missing or outdated.
pub fn install_skill_to(skill_dir: &std::path::Path) -> Result<bool> {
    let target_dir = skill_dir.join("synapse");
    let target = target_dir.join("SKILL.md");
    if let Ok(existing) = std::fs::read_to_string(&target) {
        if existing == SYNAPSE_SKILL_MD {
            return Ok(false);
        }
    }
    std::fs::create_dir_all(&target_dir)?;
    std::fs::write(&target, SYNAPSE_SKILL_MD)?;
    Ok(true)
}

/// Installs the `/synapse` skill into `~/.agents/skills/synapse/SKILL.md` when Synapse runs.
pub fn ensure_skill_installed() -> Result<bool> {
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else {
        return Ok(false);
    };
    install_skill_to(&home.join(".agents").join("skills"))
}

/// Runs headless CLI commands for `/synapse` and `$synapse` context handoff.
/// Returns `Ok(true)` if CLI arguments were handled and the app should exit.
pub fn maybe_run_cli() -> Result<bool> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return Ok(false);
    }

    #[cfg(feature = "desktop")]
    if args.as_slice() == ["--check-ui-assets"] {
        crate::app::check_ui_assets()?;
        println!("All Synapse UI assets are available.");
        return Ok(true);
    }

    if args[0] == "mcp" {
        crate::mcp::run_stdio()?;
        return Ok(true);
    }

    let checkpoint = match args[0].as_str() {
        "help" | "--help" | "-h" => {
            println!("{}", help_text());
            return Ok(true);
        }
        "save" => Some(read_checkpoint(&args[1..], io::stdin().lock())?),
        "list" | "projects" | "context" => None,
        other => bail!("Unknown command: {other}. Run synapse help."),
    };

    let path = default_database_path()?;
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE;
    if checkpoint.is_some() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    } else if !path.try_exists()? {
        bail!("No local Synapse database at {}. Save a checkpoint or import conversations in Synapse.", path.display());
    }

    let mut conn = Connection::open_with_flags(&path, flags)?;
    run_migrations(&mut conn)?;
    if let Some(checkpoint) = checkpoint {
        let working_dir = std::env::current_dir().ok();
        let id = save_checkpoint(
            &mut conn,
            checkpoint,
            working_dir.as_deref().and_then(|path| path.to_str()),
        )?;
        println!("Saved Synapse checkpoint #{id}.");
    } else {
        println!("{}", handle_command(&conn, &args)?);
    }
    Ok(true)
}

struct Checkpoint {
    provider: String,
    title: String,
    content: String,
}

fn read_checkpoint(args: &[String], input: impl Read) -> Result<Checkpoint> {
    let Some((provider, title)) = args.split_first() else {
        bail!("usage: synapse save <provider> <title> < checkpoint.md");
    };
    ensure!(
        provider == "antigravity" || provider.parse::<Provider>().is_ok(),
        "Unknown provider: {provider}. Use codex, antigravity, or claude-code for handoffs."
    );
    let title = title.join(" ").trim().to_owned();
    ensure!(
        !title.is_empty() && title.chars().count() <= 160 && !title.chars().any(char::is_control),
        "Use a single-line checkpoint title of 1–160 characters."
    );
    let mut content = String::new();
    input
        .take((CHECKPOINT_LIMIT + 1) as u64)
        .read_to_string(&mut content)
        .context("Could not read the checkpoint as UTF-8 Markdown")?;
    ensure!(
        content.len() <= CHECKPOINT_LIMIT,
        "Checkpoint exceeds 64 KiB."
    );
    ensure!(
        !content.trim().is_empty(),
        "Provide checkpoint Markdown on stdin."
    );
    Ok(Checkpoint {
        provider: provider.clone(),
        title,
        content,
    })
}

fn save_checkpoint(
    conn: &mut Connection,
    checkpoint: Checkpoint,
    working_dir: Option<&str>,
) -> Result<i64> {
    let project_id = match working_dir {
        Some(dir) => ProjectRepo::matching_project_by_directory(conn, dir)?,
        None => None,
    };
    let now = Utc::now();
    let source_session_id = format!("synapse-handoff-{}", Uuid::new_v4());
    let conversation = ImportedConversation {
        project_id,
        provider: checkpoint.provider,
        source_session_id,
        title: checkpoint.title,
        source_uri: None,
        source_provenance: "synapse-handoff".to_owned(),
        imported_by: Some("synapse-cli".to_owned()),
        external_created_at: None,
        updated_at: now,
        imported_at: now,
        recorded_tokens: None,
        metadata: serde_json::json!({ "cwd": working_dir }),
        messages: vec![ImportedMessage {
            source_message_id: Some("checkpoint".to_owned()),
            sequence_index: 0,
            role: MessageRole::Assistant,
            content: checkpoint.content,
            created_at: now,
            metadata: serde_json::json!({}),
            attachments: Vec::new(),
            tool_calls: Vec::new(),
        }],
        token_usage: Vec::new(),
    };
    ImportRepo::bulk_import(conn, std::slice::from_ref(&conversation))?;
    Ok(conn.query_row(
        "SELECT id FROM conversations WHERE provider = ?1 AND source_session_id = ?2",
        [&conversation.provider, &conversation.source_session_id],
        |row| row.get(0),
    )?)
}

pub fn handle_command(conn: &Connection, args: &[String]) -> Result<String> {
    match args[0].as_str() {
        "list" => {
            let (items, _) =
                ConversationRepo::list_filtered(conn, &ConversationFilter::default(), None, 20)?;
            if items.is_empty() {
                return Ok("No conversations saved in Synapse yet.".to_owned());
            }
            let mut out = String::from("# Recent Synapse Conversations\n\n");
            for item in items {
                let c = item.conversation;
                let project = c.project.as_deref().unwrap_or("unassigned");
                out.push_str(&format!(
                    "- **#{}** {} (`{}`, project: {}, {} messages)\n",
                    c.id, c.title, c.provider, project, item.message_count
                ));
            }
            Ok(out)
        }
        "projects" => {
            let projects =
                ProjectRepo::list_summaries(conn, "", ProjectFilter::Active, ProjectSort::Recent)?;
            if projects.is_empty() {
                return Ok("No active projects saved in Synapse yet.".to_owned());
            }
            let mut out = String::from("# Synapse Projects\n\n");
            for s in projects {
                let dir = s.project.root_path.as_deref().unwrap_or("no directory");
                out.push_str(&format!(
                    "- **#{}** {} ({}, {} conversations, {} memories)\n",
                    s.project.id, s.project.name, dir, s.conversation_count, s.memory_count
                ));
            }
            Ok(out)
        }
        "context" => {
            let query = args[1..].join(" ").trim().to_owned();
            if query.is_empty() {
                anyhow::bail!("usage: synapse context <conversation-id-or-query>");
            }
            let id = if let Ok(id) = query.strip_prefix('#').unwrap_or(&query).parse::<i64>() {
                ensure!(id > 0, "Conversation IDs must be positive.");
                id
            } else {
                let (_, convs) = database::search_workspace(conn, &query)?;
                match convs.as_slice() {
                    [] => bail!("No conversation matching \"{query}\" found."),
                    [conversation] => conversation.id,
                    choices => {
                        let mut out = String::from(
                            "Multiple conversations match. Choose a Synapse ID to load.\n",
                        );
                        for choice in choices {
                            out.push_str(&format!(
                                "- #{} {} ({})\n",
                                choice.id, choice.title, choice.provider
                            ));
                        }
                        return Ok(out);
                    }
                }
            };
            ConversationRepo::export_markdown(conn, id)?
                .with_context(|| format!("Conversation #{id} not found."))
        }
        "help" | "--help" | "-h" => Ok(help_text().to_owned()),
        other => bail!("Unknown command: {other}. Run synapse help."),
    }
}

fn help_text() -> &'static str {
    "Synapse CLI (local context handoff for /synapse, $synapse, and MCP)

USAGE:
  synapse                      Launch Synapse Desktop UI
  synapse mcp                  Run local read-only MCP server over stdio
  synapse list                 List recent conversations
  synapse projects             List active projects
  synapse context <id|query>   Print Markdown context for handoff
  synapse save <provider> <title> < checkpoint.md
                               Save a Markdown checkpoint and print its ID
  synapse help                 Show this help message"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ImportedConversation, ImportedMessage, MessageRole};
    use chrono::Utc;

    #[test]
    fn cli_lists_projects_conversations_and_exports_context() -> Result<()> {
        let mut conn = Connection::open_in_memory()?;
        run_migrations(&mut conn)?;
        let now = Utc::now();

        ProjectRepo::create(&conn, "synapse-app", "Desktop workspace", now)?;
        crate::database::ImportRepo::bulk_import(
            &mut conn,
            &[ImportedConversation {
                project_id: Some(1),
                provider: "codex".to_owned(),
                source_session_id: "cli-01".to_owned(),
                title: "CLI Handoff Session".to_owned(),
                source_uri: None,
                source_provenance: "test-fixture".to_owned(),
                imported_by: Some("test".to_owned()),
                external_created_at: Some(now),
                updated_at: now,
                imported_at: now,
                recorded_tokens: None,
                metadata: serde_json::json!({}),
                messages: vec![ImportedMessage {
                    source_message_id: Some("m1".to_owned()),
                    sequence_index: 0,
                    role: MessageRole::User,
                    content: "Resume deployment check".to_owned(),
                    created_at: now,
                    metadata: serde_json::json!({}),
                    attachments: Vec::new(),
                    tool_calls: Vec::new(),
                }],
                token_usage: Vec::new(),
            }],
        )?;

        let list = handle_command(&conn, &["list".to_owned()])?;
        assert!(list.contains("CLI Handoff Session"));

        let projects = handle_command(&conn, &["projects".to_owned()])?;
        assert!(projects.contains("synapse-app"));

        let ctx = handle_command(&conn, &["context".to_owned(), "Handoff".to_owned()])?;
        assert!(ctx.contains("CLI Handoff Session"));
        assert!(ctx.contains("Resume deployment check"));

        let help = handle_command(&conn, &["help".to_owned()])?;
        assert!(help.contains("synapse context"));
        Ok(())
    }

    #[test]
    fn checkpoints_preserve_provider_and_require_an_id_for_ambiguous_titles() -> Result<()> {
        let mut conn = Connection::open_in_memory()?;
        run_migrations(&mut conn)?;
        let title = "Sync verification".to_owned();
        let first = read_checkpoint(
            &["antigravity".to_owned(), title.clone()],
            &b"Next step: run fixture A."[..],
        )?;
        let id = save_checkpoint(&mut conn, first, None)?;
        let second = read_checkpoint(
            &["claude-code".to_owned(), title.clone()],
            &b"Next step: run fixture B."[..],
        )?;
        let other_id = save_checkpoint(&mut conn, second, None)?;
        assert_ne!(id, other_id);

        let choices = handle_command(&conn, &["context".to_owned(), title])?;
        assert!(choices.contains(&format!("#{id} Sync verification (antigravity)")));
        assert!(choices.contains(&format!("#{other_id} Sync verification (claude-code)")));
        assert!(!choices.contains("Next step"));

        let transfer = handle_command(&conn, &["context".to_owned(), format!("#{id}")])?;
        assert!(transfer.contains("**Provider:** antigravity"));
        assert!(transfer.contains("run fixture A"));
        assert!(!transfer.contains("run fixture B"));
        Ok(())
    }

    #[test]
    fn save_rejects_invalid_checkpoints() {
        let args = ["codex".to_owned(), "Fixture".to_owned()];
        assert!(read_checkpoint(&args, &b"   \n"[..]).is_err());
        assert!(read_checkpoint(&args, vec![b'x'; CHECKPOINT_LIMIT + 1].as_slice()).is_err());
        assert!(read_checkpoint(&args[..1], &b"Content"[..]).is_err());
    }

    #[test]
    fn skill_installer_writes_once_and_is_idempotent() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("synapse-skill-test-{}", Uuid::new_v4()));
        assert!(install_skill_to(&dir)?);
        let written = std::fs::read_to_string(dir.join("synapse").join("SKILL.md"))?;
        assert_eq!(written, SYNAPSE_SKILL_MD);
        // Second call sees identical content and skips writing.
        assert!(!install_skill_to(&dir)?);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
