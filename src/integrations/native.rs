use std::{
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};

use chrono::{DateTime, Utc};
use serde_json::{json, Value};

use crate::models::MessageRole;

use super::{
    adapter::{AdapterError, AdapterResult},
    canonical::{CanonicalConversation, CanonicalMessage, CanonicalTokenUsage},
};

pub(super) const CURSOR_DB_PREFIX: &str = "native:cursor:composer:";

pub(super) fn date(value: &Value) -> Option<DateTime<Utc>> {
    if let Some(text) = value.as_str() {
        return DateTime::parse_from_rfc3339(text)
            .ok()
            .map(|time| time.with_timezone(&Utc));
    }
    let number = value.as_f64().filter(|value| value.is_finite())?;
    let millis = if number.abs() < 100_000_000_000.0 {
        number * 1000.0
    } else {
        number
    };
    DateTime::from_timestamp_millis(millis.round() as i64)
}

pub(super) fn string(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .map(str::to_owned)
}

pub(super) fn content(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(content)
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(_) if value.get("thought").and_then(Value::as_bool) == Some(true) => {
            String::new()
        }
        Value::Object(_)
            if value["type"].as_str().is_some_and(|kind| {
                matches!(kind, "thinking" | "tool_use" | "tool_result" | "reasoning")
            }) =>
        {
            String::new()
        }
        Value::Object(_) => value["text"].as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

pub(super) fn role(value: &str) -> Option<MessageRole> {
    match value {
        "user" | "human" => Some(MessageRole::User),
        "assistant" | "model" | "gemini" => Some(MessageRole::Assistant),
        _ => None,
    }
}

pub(super) fn message(
    id: Option<String>,
    role: MessageRole,
    text: String,
    timestamp: DateTime<Utc>,
    model: Option<String>,
) -> CanonicalMessage {
    CanonicalMessage {
        source_message_id: id,
        sequence_index: 0,
        role,
        content: text,
        created_at: timestamp,
        model,
        token_usage: None,
        attachments: Vec::new(),
        tool_calls: Vec::new(),
        tool_results: Vec::new(),
        metadata: json!({}),
    }
}

pub(super) fn conversation(
    provider: &str,
    path: &Path,
    provenance: &str,
    id: String,
    fallback: DateTime<Utc>,
) -> CanonicalConversation {
    CanonicalConversation {
        provider: provider.to_owned(),
        source_session_id: id,
        title: String::new(),
        source_uri: url::Url::from_file_path(path)
            .ok()
            .map(|url| url.to_string()),
        source_provenance: provenance.to_owned(),
        working_directory: None,
        created_at: None,
        updated_at: fallback,
        model: None,
        token_usage: None,
        messages: Vec::new(),
        metadata: json!({}),
    }
}

pub(super) fn finish(mut session: CanonicalConversation) -> CanonicalConversation {
    if session.title.trim().is_empty() {
        session.title = session
            .messages
            .iter()
            .find(|message| message.role == MessageRole::User)
            .or_else(|| session.messages.first())
            .map(|message| {
                message
                    .content
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(90)
                    .collect()
            })
            .unwrap_or_else(|| "Untitled conversation".to_owned());
    }
    for (index, message) in session.messages.iter_mut().enumerate() {
        message.sequence_index = index as u32;
    }
    session
}

pub(super) fn parse_error(path: &Path, message: impl Into<String>) -> AdapterError {
    AdapterError::Parse {
        origin: path.display().to_string(),
        message: message.into(),
    }
}

fn records(path: &Path) -> AdapterResult<impl Iterator<Item = AdapterResult<Value>>> {
    let file = File::open(path)?;
    let reader: Box<dyn Read> = if path.extension().is_some_and(|ext| ext == "zst") {
        Box::new(zstd::stream::read::Decoder::new(file)?)
    } else {
        Box::new(file)
    };
    let lines = BufReader::new(reader)
        .lines()
        .enumerate()
        .filter_map(|(index, line)| match line {
            Ok(line) if line.trim().is_empty() => None,
            Ok(line) => Some(serde_json::from_str::<Value>(&line).map_err(|error| (index, error))),
            Err(error) => Some(Err((index, serde_json::Error::io(error)))),
        })
        .peekable();
    let path = path.to_owned();
    let mut lines = lines;
    Ok(std::iter::from_fn(move || {
        let line = lines.next()?;
        match line {
            Ok(value) => Some(Ok(value)),
            // A provider can still be appending its final line during a scan.
            Err((_, error)) if error.is_eof() && lines.peek().is_none() => None,
            Err((index, error)) => Some(Err(parse_error(
                &path,
                format!("line {}: {error}", index + 1),
            ))),
        }
    }))
}

fn push(session: &mut CanonicalConversation, message: CanonicalMessage) {
    if !message.content.trim().is_empty() {
        session.updated_at = session.updated_at.max(message.created_at);
        session.messages.push(message);
    }
}

fn codex(path: &Path, fallback: DateTime<Utc>) -> AdapterResult<Vec<CanonicalConversation>> {
    let mut session = conversation(
        "codex",
        path,
        "codex-local-rollout-v1",
        String::new(),
        fallback,
    );
    let mut mirrored = Vec::new();
    let mut responses = Vec::new();
    let mut model = None;
    for (index, line) in records(path)?.enumerate() {
        let line = line?;
        let payload = &line["payload"];
        let timestamp = date(&line["timestamp"]).unwrap_or(fallback);
        match line["type"].as_str() {
            Some("session_meta") if session.source_session_id.is_empty() => {
                session.source_session_id = string(&payload["id"])
                    .or_else(|| string(&payload["session_id"]))
                    .unwrap_or_default();
                session.created_at =
                    date(&payload["timestamp"]).or_else(|| date(&line["timestamp"]));
                session.working_directory = string(&payload["cwd"]);
            }
            Some("turn_context") => model = string(&payload["model"]).or(model),
            Some("event_msg") => {
                let actor = match payload["type"].as_str() {
                    Some("user_message") => Some(MessageRole::User),
                    Some("agent_message") => Some(MessageRole::Assistant),
                    _ => None,
                };
                if let Some(actor) = actor {
                    let text = content(&payload["message"]);
                    mirrored.push((
                        index,
                        message(
                            Some(format!("rollout:{index}")),
                            actor,
                            text,
                            timestamp,
                            model.clone(),
                        ),
                    ));
                }
                let usage = &payload["info"]["total_token_usage"];
                if let Some(total) = usage["total_tokens"].as_i64().filter(|total| *total >= 0) {
                    session.token_usage = Some(CanonicalTokenUsage {
                        model: model.clone(),
                        input_tokens: usage["input_tokens"].as_i64().unwrap_or(0),
                        output_tokens: usage["output_tokens"].as_i64().unwrap_or(0),
                        cached_tokens: usage["cached_input_tokens"].as_i64().unwrap_or(0),
                        total_tokens: total,
                    });
                }
            }
            Some("response_item") if payload["type"] == "message" => {
                if let Some(actor) = payload["role"].as_str().and_then(role) {
                    let text = content(&payload["content"]);
                    if !text.starts_with("<environment_context>")
                        && !text.starts_with("<user_instructions>")
                        && !text.starts_with("# AGENTS.md instructions")
                    {
                        responses.push((
                            index,
                            message(
                                Some(format!("rollout:{index}")),
                                actor,
                                text,
                                timestamp,
                                model.clone(),
                            ),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    if session.source_session_id.is_empty() {
        return Err(parse_error(path, "missing Codex session metadata"));
    }
    // A rollout can mirror the same turn in both event and response records.
    let use_user_events = mirrored
        .iter()
        .any(|(_, msg)| msg.role == MessageRole::User && !msg.content.is_empty());
    let use_assistant_responses = responses
        .iter()
        .any(|(_, msg)| msg.role == MessageRole::Assistant && !msg.content.is_empty());
    mirrored.retain(|(_, msg)| msg.role == MessageRole::User || !use_assistant_responses);
    responses.retain(|(_, msg)| msg.role == MessageRole::Assistant || !use_user_events);
    mirrored.extend(responses);
    mirrored.sort_unstable_by_key(|(index, _)| *index);
    for (_, msg) in mirrored {
        push(&mut session, msg);
    }
    session.model = model;
    Ok((!session.messages.is_empty())
        .then(|| finish(session))
        .into_iter()
        .collect())
}

fn local_transcript(
    provider: &str,
    path: &Path,
    fallback: DateTime<Utc>,
) -> AdapterResult<Vec<CanonicalConversation>> {
    let provenance = if provider == "claude-code" {
        "claude-code-local-jsonl-v1"
    } else {
        "cursor-agent-jsonl-v1"
    };
    let stem = path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let mut session = conversation(provider, path, provenance, stem.to_owned(), fallback);
    for (index, line) in records(path)?.enumerate() {
        let line = line?;
        if line["isMeta"] == true || line["isVisibleInTranscriptOnly"] == true {
            continue;
        }
        let record = &line["message"];
        let Some(actor) = record["role"]
            .as_str()
            .or_else(|| line["role"].as_str())
            .or_else(|| line["type"].as_str())
            .and_then(role)
        else {
            continue;
        };
        if provider == "claude-code" && !stem.starts_with("agent-") {
            if let Some(id) = string(&line["sessionId"]) {
                session.source_session_id = id;
            }
        }
        let timestamp = date(&line["timestamp"]).unwrap_or(fallback);
        let text = content(&record["content"]);
        if text.is_empty() {
            continue;
        }
        if let Some(timestamp) = date(&line["timestamp"]) {
            session.created_at = Some(
                session
                    .created_at
                    .map_or(timestamp, |earliest| earliest.min(timestamp)),
            );
        }
        if session.working_directory.is_none() {
            session.working_directory = string(&line["cwd"]);
        }
        let model = string(&record["model"]);
        if model.is_some() {
            session.model = model.clone();
        }
        let mut msg = message(
            string(&line["uuid"]).or_else(|| Some(format!("line:{index}"))),
            actor,
            text,
            timestamp,
            model,
        );
        if actor == MessageRole::Assistant {
            let usage = &record["usage"];
            if let (Some(input), Some(output)) = (
                usage["input_tokens"].as_i64(),
                usage["output_tokens"].as_i64(),
            ) {
                let cached = usage["cache_read_input_tokens"].as_i64().unwrap_or(0);
                let input = input
                    .saturating_add(usage["cache_creation_input_tokens"].as_i64().unwrap_or(0))
                    .saturating_add(cached);
                msg.token_usage = Some(CanonicalTokenUsage {
                    model: msg.model.clone(),
                    input_tokens: input,
                    output_tokens: output,
                    cached_tokens: cached,
                    total_tokens: input.saturating_add(output),
                });
            }
        }
        push(&mut session, msg);
    }
    Ok(
        (!session.source_session_id.is_empty() && !session.messages.is_empty())
            .then(|| finish(session))
            .into_iter()
            .collect(),
    )
}

fn gemini(path: &Path, fallback: DateTime<Utc>) -> AdapterResult<Vec<CanonicalConversation>> {
    let mut meta = json!({});
    let mut messages = Vec::<Value>::new();
    if path
        .extension()
        .is_some_and(|extension| extension == "jsonl")
    {
        for line in records(path)? {
            let line = line?;
            if let Some(changes) = line["$set"].as_object() {
                if let Some(checkpoint) = changes.get("messages").and_then(Value::as_array) {
                    messages.clone_from(checkpoint);
                }
                if let Some(fields) = meta.as_object_mut() {
                    for (key, value) in changes {
                        // Gemini can change the active run ID while resuming the same transcript.
                        if key != "sessionId" && key != "messages" {
                            fields.insert(key.clone(), value.clone());
                        }
                    }
                }
            } else if let Some(id) = line["$rewindTo"].as_str() {
                messages.truncate(
                    messages
                        .iter()
                        .position(|message| message["id"] == id)
                        .unwrap_or(0),
                );
            } else if let Some(patch) = line["$patch"].as_object() {
                let updates = patch
                    .get("updates")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_object)
                    .chain(std::iter::once(patch));
                for update in updates {
                    if let Some(id) = update.get("id").and_then(Value::as_str) {
                        if let Some(fields) = messages
                            .iter_mut()
                            .find(|message| message["id"] == id)
                            .and_then(Value::as_object_mut)
                        {
                            for (key, value) in update {
                                fields.insert(key.clone(), value.clone());
                            }
                        }
                    }
                }
                if let Some(removed) = patch.get("removeIds").and_then(Value::as_array) {
                    messages.retain(|message| !removed.contains(&message["id"]));
                }
                if let Some(order) = patch.get("orderIds").and_then(Value::as_array) {
                    let positions: std::collections::HashMap<_, _> = order
                        .iter()
                        .enumerate()
                        .filter_map(|(index, id)| Some((id.as_str()?, index + 1)))
                        .collect();
                    messages.sort_by_key(|message| {
                        message["id"]
                            .as_str()
                            .and_then(|id| positions.get(id).copied())
                            .unwrap_or(0)
                    });
                }
            } else if line["sessionId"].is_string() {
                meta = line;
            } else if line["id"].is_string() {
                messages.push(line);
            }
        }
    } else {
        meta = serde_json::from_reader(BufReader::new(File::open(path)?))?;
        messages = meta["messages"]
            .as_array_mut()
            .map(std::mem::take)
            .unwrap_or_default();
    }
    let id = string(&meta["sessionId"])
        .ok_or_else(|| parse_error(path, "missing Gemini CLI session ID"))?;
    let mut session = conversation(
        "gemini",
        path,
        "gemini-cli-local-v1",
        id,
        date(&meta["lastUpdated"]).unwrap_or(fallback),
    );
    session.created_at = date(&meta["startTime"]);
    session.title = string(&meta["sessionName"])
        .or_else(|| string(&meta["summary"]))
        .unwrap_or_default();
    for (index, item) in messages.into_iter().enumerate() {
        let Some(actor) = item["type"].as_str().and_then(role) else {
            continue;
        };
        let model = string(&item["model"]);
        if model.is_some() {
            session.model = model.clone();
        }
        let mut msg = message(
            string(&item["id"]).or_else(|| Some(format!("line:{index}"))),
            actor,
            content(&item["content"]),
            date(&item["timestamp"]).unwrap_or(fallback),
            model,
        );
        let usage = &item["tokens"];
        if let Some(total) = usage["total"].as_i64() {
            msg.token_usage = Some(CanonicalTokenUsage {
                model: msg.model.clone(),
                input_tokens: usage["input"].as_i64().unwrap_or(0),
                output_tokens: usage["output"].as_i64().unwrap_or(0),
                cached_tokens: usage["cached"].as_i64().unwrap_or(0),
                total_tokens: total,
            });
        }
        push(&mut session, msg);
    }
    Ok((!session.messages.is_empty())
        .then(|| finish(session))
        .into_iter()
        .collect())
}

fn cursor_db(path: &Path) -> AdapterResult<rusqlite::Connection> {
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|error| parse_error(path, error.to_string()))?;
    db.busy_timeout(std::time::Duration::from_secs(2))
        .map_err(|error| parse_error(path, error.to_string()))?;
    Ok(db)
}

pub(super) fn cursor_composers(path: &Path) -> AdapterResult<Vec<String>> {
    let db = cursor_db(path)?;
    let mut query = db.prepare("SELECT substr(key, 14) FROM cursorDiskKV WHERE key >= 'composerData:' AND key < 'composerData;' ORDER BY key")
        .map_err(|error| parse_error(path, error.to_string()))?;
    let rows = query
        .query_map([], |row| row.get(0))
        .map_err(|error| parse_error(path, error.to_string()))?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(|error| parse_error(path, error.to_string()))
}

fn cursor_value(db: &rusqlite::Connection, key: &str) -> rusqlite::Result<Option<Value>> {
    use rusqlite::OptionalExtension;
    let raw = db
        .query_row(
            "SELECT CAST(value AS BLOB) FROM cursorDiskKV WHERE key = ?1",
            [key],
            |row| row.get::<_, Vec<u8>>(0),
        )
        .optional()?;
    raw.map(|bytes| {
        serde_json::from_slice(&bytes).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                0,
                rusqlite::types::Type::Blob,
                Box::new(error),
            )
        })
    })
    .transpose()
}

fn cursor_composer(
    path: &Path,
    id: &str,
    fallback: DateTime<Utc>,
) -> AdapterResult<Vec<CanonicalConversation>> {
    let db = cursor_db(path)?;
    let header = cursor_value(&db, &format!("composerData:{id}"))
        .map_err(|error| parse_error(path, error.to_string()))?
        .ok_or_else(|| parse_error(path, "missing Cursor conversation metadata"))?;
    let mut session = conversation(
        "cursor",
        path,
        "cursor-composer-db-v1",
        id.to_owned(),
        date(&header["lastUpdatedAt"]).unwrap_or(fallback),
    );
    session.created_at = date(&header["createdAt"]);
    session.title = string(&header["name"]).unwrap_or_default();
    let mut items = Vec::<(String, Value)>::new();
    if let Some(headers) = header["fullConversationHeadersOnly"]
        .as_array()
        .filter(|headers| !headers.is_empty())
    {
        for item in headers {
            let Some(bubble) = item["bubbleId"].as_str() else {
                continue;
            };
            if let Some(value) = cursor_value(&db, &format!("bubbleId:{id}:{bubble}"))
                .map_err(|error| parse_error(path, error.to_string()))?
            {
                items.push((bubble.to_owned(), value));
            }
        }
    } else if let Some(embedded) = header["conversation"]
        .as_array()
        .filter(|items| !items.is_empty())
    {
        items.extend(embedded.iter().enumerate().map(|(index, item)| {
            (
                string(&item["bubbleId"]).unwrap_or_else(|| format!("bubble:{index}")),
                item.clone(),
            )
        }));
    } else {
        let prefix = format!("bubbleId:{id}:");
        let upper = format!("bubbleId:{id};");
        let mut query = db.prepare("SELECT key, CAST(value AS BLOB) FROM cursorDiskKV WHERE key >= ?1 AND key < ?2 ORDER BY key")
            .map_err(|error| parse_error(path, error.to_string()))?;
        let rows = query
            .query_map([&prefix, &upper], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
            })
            .map_err(|error| parse_error(path, error.to_string()))?;
        for row in rows {
            let (key, raw) = row.map_err(|error| parse_error(path, error.to_string()))?;
            items.push((
                key.strip_prefix(&prefix).unwrap_or(&key).to_owned(),
                serde_json::from_slice(&raw)?,
            ));
        }
        items.sort_by_key(|(_, item)| date(&item["createdAt"]));
    }
    for (id, value) in items {
        let actor = match value["type"].as_i64() {
            Some(1) => MessageRole::User,
            Some(2) => MessageRole::Assistant,
            _ => continue,
        };
        let text = if let Some(text) = string(&value["text"]) {
            text
        } else {
            let rich = value["richText"]
                .as_str()
                .and_then(|text| serde_json::from_str::<Value>(text).ok())
                .unwrap_or_else(|| value["richText"].clone());
            rich_text(&rich)
        };
        push(
            &mut session,
            message(
                Some(id),
                actor,
                text,
                date(&value["createdAt"]).unwrap_or(fallback),
                string(&value["model"]),
            ),
        );
    }
    if session.messages.is_empty() {
        return Err(parse_error(
            path,
            "Cursor Composer has no readable transcript",
        ));
    }
    Ok(vec![finish(session)])
}

fn rich_text(value: &Value) -> String {
    if let Some(text) = value["text"].as_str() {
        return text.to_owned();
    }
    if let Some(root) = value.get("root") {
        return rich_text(root);
    }
    value["children"]
        .as_array()
        .map(|children| {
            let delimiter = if value["type"] == "root" { "\n" } else { "" };
            children
                .iter()
                .map(rich_text)
                .collect::<Vec<_>>()
                .join(delimiter)
        })
        .unwrap_or_default()
}

pub(super) fn parse(
    provider: &str,
    path: &Path,
    source_id: &str,
    fallback: DateTime<Utc>,
) -> AdapterResult<Vec<CanonicalConversation>> {
    match provider {
        "codex" => codex(path, fallback),
        "claude-code" => local_transcript(provider, path, fallback),
        "gemini" => gemini(path, fallback),
        "cursor" => match source_id.strip_prefix(CURSOR_DB_PREFIX) {
            Some(id) => cursor_composer(path, id, fallback),
            None => local_transcript(provider, path, fallback),
        },
        _ => Err(AdapterError::UnsupportedFormat(provider.to_owned())),
    }
}
