use std::io::{self, BufRead, Write};

use anyhow::Result;
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::{
    database::{self, default_database_path, run_migrations, ConversationRepo, ProjectRepo},
    models::{ConversationFilter, ProjectFilter, ProjectSort},
};

const PROTOCOL_VERSION: &str = "2024-11-05";

/// Runs the local read-only Synapse MCP server over stdio (JSON-RPC 2.0).
pub fn run_stdio() -> Result<()> {
    let path = default_database_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut conn = Connection::open(&path)?;
    run_migrations(&mut conn)?;

    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
            let err = json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": "Parse error" }
            });
            writeln!(stdout, "{err}")?;
            stdout.flush()?;
            continue;
        };
        if let Some(response) = handle_message(&conn, &msg) {
            writeln!(stdout, "{response}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

pub fn handle_message(conn: &Connection, msg: &Value) -> Option<Value> {
    let method = msg.get("method").and_then(Value::as_str)?;
    let id = msg.get("id").cloned();

    // Notifications have no `id` and expect no response.
    if method.starts_with("notifications/") || id.is_none() {
        return None;
    }
    let id = id.unwrap();
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "tools": {} },
            "serverInfo": {
                "name": "synapse",
                "version": env!("CARGO_PKG_VERSION")
            }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_definitions() })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            Ok(call_tool(conn, name, &args))
        }
        _ => Err((-32601, format!("Method not found: {method}"))),
    };

    Some(match result {
        Ok(value) => json!({ "jsonrpc": "2.0", "id": id, "result": value }),
        Err((code, message)) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message }
        }),
    })
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "list_conversations",
            "description": "List saved conversations from the local Synapse SQLite workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "search": { "type": "string", "description": "Optional literal search term" },
                    "provider": { "type": "string", "description": "Optional provider ID (chatgpt, codex, claude-code, claude, gemini, cursor)" },
                    "limit": { "type": "integer", "description": "Maximum conversations to return (1-50, default 20)" }
                }
            }
        },
        {
            "name": "get_conversation",
            "description": "Fetch full Markdown transcript and metadata for a saved Synapse conversation by numeric ID or search query.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "description": "Conversation ID" },
                    "query": { "type": "string", "description": "Search query if ID is not provided" }
                }
            }
        },
        {
            "name": "list_projects",
            "description": "List projects stored in the local Synapse workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "search": { "type": "string", "description": "Optional search query" },
                    "filter": { "type": "string", "enum": ["active", "archived", "all"] }
                }
            }
        },
        {
            "name": "get_project_context",
            "description": "Fetch project metadata, linked conversations, and saved memories for a Synapse project.",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "integer", "description": "Project ID" }
                }
            }
        }
    ])
}

fn tool_text(text: String, is_error: bool) -> Value {
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": is_error
    })
}

fn call_tool(conn: &Connection, name: &str, args: &Value) -> Value {
    match name {
        "list_conversations" => {
            let search = args
                .get("search")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let provider = args
                .get("provider")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(ToOwned::to_owned);
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .map(|n| n.clamp(1, 50) as usize)
                .unwrap_or(20);
            let filter = ConversationFilter {
                search,
                provider,
                bookmarked_only: false,
            };
            match ConversationRepo::list_filtered(conn, &filter, None, limit) {
                Ok((items, _)) if items.is_empty() => tool_text(
                    "No matching conversations saved in Synapse.".to_owned(),
                    false,
                ),
                Ok((items, _)) => {
                    let mut out = String::new();
                    for item in items {
                        let c = item.conversation;
                        let proj = c.project.as_deref().unwrap_or("unassigned");
                        out.push_str(&format!(
                            "- #{} {} (provider: {}, project: {}, {} messages)\n",
                            c.id, c.title, c.provider, proj, item.message_count
                        ));
                    }
                    tool_text(out, false)
                }
                Err(err) => tool_text(format!("Database error: {err}"), true),
            }
        }
        "get_conversation" => {
            let target_id = args.get("id").and_then(Value::as_i64).or_else(|| {
                let query = args.get("query").and_then(Value::as_str)?;
                let (_, convs) = database::search_workspace(conn, query).ok()?;
                convs.first().map(|c| c.id)
            });
            let Some(id) = target_id else {
                return tool_text(
                    "Provide a valid conversation `id` or a matching `query`.".to_owned(),
                    true,
                );
            };
            match ConversationRepo::export_markdown(conn, id) {
                Ok(Some(md)) => tool_text(md, false),
                Ok(None) => tool_text(format!("Conversation #{id} was not found."), true),
                Err(err) => tool_text(format!("Database error: {err}"), true),
            }
        }
        "list_projects" => {
            let search = args.get("search").and_then(Value::as_str).unwrap_or("");
            let filter = args
                .get("filter")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<ProjectFilter>().ok())
                .unwrap_or(ProjectFilter::Active);
            match ProjectRepo::list_summaries(conn, search, filter, ProjectSort::Recent) {
                Ok(items) if items.is_empty() => {
                    tool_text("No matching projects found in Synapse.".to_owned(), false)
                }
                Ok(items) => {
                    let mut out = String::new();
                    for s in items {
                        let path = s.project.root_path.as_deref().unwrap_or("no directory");
                        out.push_str(&format!(
                            "- #{} {} ({}, {} conversations, {} memories)\n",
                            s.project.id,
                            s.project.name,
                            path,
                            s.conversation_count,
                            s.memory_count
                        ));
                    }
                    tool_text(out, false)
                }
                Err(err) => tool_text(format!("Database error: {err}"), true),
            }
        }
        "get_project_context" => {
            let Some(id) = args.get("id").and_then(Value::as_i64) else {
                return tool_text("Missing required integer argument `id`.".to_owned(), true);
            };
            match ProjectRepo::details(conn, id) {
                Ok(Some(details)) => {
                    let p = details.summary.project;
                    let mut out = format!("# {}\n\n", p.name);
                    if !p.description.is_empty() {
                        out.push_str(&format!("{}\n\n", p.description));
                    }
                    if let Some(ref path) = p.root_path {
                        out.push_str(&format!("- **Directory:** `{path}`\n"));
                    }
                    out.push_str("\n## Conversations\n");
                    if details.conversations.is_empty() {
                        out.push_str("None linked.\n");
                    } else {
                        for c in details.conversations {
                            out.push_str(&format!("- #{} {} ({})\n", c.id, c.title, c.provider));
                        }
                    }
                    out.push_str("\n## Memories\n");
                    if details.memories.is_empty() {
                        out.push_str("None saved.\n");
                    } else {
                        for m in details.memories {
                            out.push_str(&format!(
                                "- **{}** ({}): {}\n",
                                m.title,
                                m.kind.as_str(),
                                m.content
                            ));
                        }
                    }
                    tool_text(out, false)
                }
                Ok(None) => tool_text(format!("Project #{id} was not found."), true),
                Err(err) => tool_text(format!("Database error: {err}"), true),
            }
        }
        _ => tool_text(format!("Unknown tool: {name}"), true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        database::{ImportRepo, MemoryRepo},
        models::{ImportedConversation, ImportedMessage, MemoryKind, MemoryRecord, MessageRole},
    };
    use chrono::Utc;
    use uuid::Uuid;

    #[test]
    fn mcp_handshake_lists_tools_and_queries_real_sqlite_data() -> Result<()> {
        let mut conn = Connection::open_in_memory()?;
        run_migrations(&mut conn)?;
        let now = Utc::now();

        let project = ProjectRepo::create_with_path(
            &conn,
            "synapse-core",
            "Local workspace",
            Some("/tmp/synapse-core"),
            now,
        )?;
        MemoryRepo::upsert(
            &conn,
            &MemoryRecord {
                id: Uuid::new_v4(),
                project_id: Some(project.id),
                conversation_id: None,
                kind: MemoryKind::Decision,
                title: "Use stdio MCP".to_owned(),
                content: "Zero external dependencies".to_owned(),
                tags: vec!["mcp".to_owned()],
                created_at: now,
                updated_at: now,
            },
        )?;
        ImportRepo::bulk_import(
            &mut conn,
            &[ImportedConversation {
                project_id: Some(project.id),
                provider: "codex".to_owned(),
                source_session_id: "mcp-sess-1".to_owned(),
                title: "MCP Server Setup".to_owned(),
                source_uri: None,
                source_provenance: "test-fixture".to_owned(),
                imported_by: Some("test".to_owned()),
                external_created_at: Some(now),
                updated_at: now,
                imported_at: now,
                recorded_tokens: None,
                metadata: json!({}),
                messages: vec![ImportedMessage {
                    source_message_id: Some("m1".to_owned()),
                    sequence_index: 0,
                    role: MessageRole::User,
                    content: "Expose read-only tools".to_owned(),
                    created_at: now,
                    metadata: json!({}),
                    attachments: Vec::new(),
                    tool_calls: Vec::new(),
                }],
                token_usage: Vec::new(),
            }],
        )?;

        let init = handle_message(
            &conn,
            &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }),
        )
        .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "synapse");

        assert!(handle_message(
            &conn,
            &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
        )
        .is_none());

        let tools = handle_message(
            &conn,
            &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        )
        .unwrap();
        assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 4);

        let convs = handle_message(
            &conn,
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "list_conversations", "arguments": { "search": "Setup" } }
            }),
        )
        .unwrap();
        assert!(convs["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("MCP Server Setup"));

        let ctx = handle_message(
            &conn,
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": { "name": "get_project_context", "arguments": { "id": project.id } }
            }),
        )
        .unwrap();
        let text = ctx["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("Use stdio MCP"));
        assert!(text.contains("MCP Server Setup"));

        let unknown = handle_message(
            &conn,
            &json!({ "jsonrpc": "2.0", "id": 5, "method": "does/not/exist" }),
        )
        .unwrap();
        assert_eq!(unknown["error"]["code"], -32601);
        Ok(())
    }
}
