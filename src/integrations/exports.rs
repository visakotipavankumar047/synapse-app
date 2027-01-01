use std::{collections::HashSet, fs::File, io::BufReader, path::Path};

use chrono::{DateTime, Utc};
use serde_json::Value;

use super::{
    adapter::AdapterResult,
    canonical::CanonicalConversation,
    native::{content, conversation, date, finish, message, parse_error, role, string},
};

pub(super) fn provider_json(
    provider: &str,
    value: &Value,
    path: &Path,
    fallback: DateTime<Utc>,
) -> AdapterResult<Option<Vec<CanonicalConversation>>> {
    let Some(items) = value.as_array() else {
        return Ok(None);
    };
    let key = match provider {
        "chatgpt" => "mapping",
        "claude" => "chat_messages",
        _ => return Ok(None),
    };
    if !items.is_empty() && !items.iter().any(|item| item.get(key).is_some()) {
        return Ok(None);
    }
    let mut sessions = Vec::with_capacity(items.len());
    for item in items {
        let session = match provider {
            "chatgpt" => chatgpt(item, path, fallback)?,
            _ => claude(item, path, fallback)?,
        };
        sessions.push(session);
    }
    Ok(Some(sessions))
}

pub(super) fn archive(
    provider: &str,
    path: &Path,
    fallback: DateTime<Utc>,
) -> AdapterResult<Vec<CanonicalConversation>> {
    let mut archive = zip::ZipArchive::new(BufReader::new(File::open(path)?))
        .map_err(|error| parse_error(path, error.to_string()))?;
    let mut found = false;
    let mut sessions = Vec::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|error| parse_error(path, error.to_string()))?;
        let Some(name) = entry.enclosed_name().and_then(|item| {
            item.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        }) else {
            continue;
        };
        let Some(stem) = name.strip_suffix(".json") else {
            continue;
        };
        if !entry.is_file()
            || (stem != "conversations"
                && !stem.strip_prefix("conversations-").is_some_and(|suffix| {
                    suffix.chars().all(|character| character.is_ascii_digit())
                }))
        {
            continue;
        }
        // Parse only conversation entries, without extracting or opening other files.
        let value: Value = serde_json::from_reader(BufReader::new(entry))?;
        let Some(mut batch) = provider_json(provider, &value, path, fallback)? else {
            return Err(parse_error(path, "unrecognized conversation export"));
        };
        found = true;
        sessions.append(&mut batch);
    }
    if found {
        Ok(sessions)
    } else {
        Err(parse_error(path, "archive contains no conversations JSON"))
    }
}

fn chatgpt(
    item: &Value,
    path: &Path,
    fallback: DateTime<Utc>,
) -> AdapterResult<CanonicalConversation> {
    let id = string(&item["conversation_id"])
        .or_else(|| string(&item["id"]))
        .ok_or_else(|| parse_error(path, "ChatGPT conversation is missing its ID"))?;
    let created = date(&item["create_time"]);
    let mut session = conversation(
        "chatgpt",
        path,
        "chatgpt-account-export-v1",
        id,
        date(&item["update_time"]).or(created).unwrap_or(fallback),
    );
    session.created_at = created;
    session.title = string(&item["title"]).unwrap_or_default();
    let mapping = item["mapping"]
        .as_object()
        .ok_or_else(|| parse_error(path, "ChatGPT conversation is missing its message mapping"))?;

    let mut ordered = Vec::new();
    let mut visited = HashSet::new();
    let mut node = item["current_node"].as_str();
    while let Some(id) = node {
        if !visited.insert(id) {
            break;
        }
        let Some(entry) = mapping.get(id) else {
            break;
        };
        ordered.push((id, entry));
        node = entry["parent"].as_str();
    }
    if ordered.is_empty() {
        ordered.extend(mapping.iter().map(|(id, entry)| (id.as_str(), entry)));
        ordered.sort_by_key(|(id, entry)| (date(&entry["message"]["create_time"]), *id));
    } else {
        ordered.reverse();
    }

    for (id, entry) in ordered {
        let entry = &entry["message"];
        if entry["metadata"]["is_visually_hidden_from_conversation"] == true {
            continue;
        }
        let Some(actor) = entry["author"]["role"].as_str().and_then(role) else {
            continue;
        };
        let text = content(&entry["content"]["parts"]);
        if text.is_empty() {
            continue;
        }
        session.messages.push(message(
            string(&entry["id"]).or_else(|| Some(id.to_owned())),
            actor,
            text,
            date(&entry["create_time"]).unwrap_or(session.updated_at),
            string(&entry["metadata"]["model_slug"]),
        ));
    }
    Ok(finish(session))
}

fn claude(
    item: &Value,
    path: &Path,
    fallback: DateTime<Utc>,
) -> AdapterResult<CanonicalConversation> {
    let id = string(&item["uuid"])
        .ok_or_else(|| parse_error(path, "Claude conversation is missing its UUID"))?;
    let created = date(&item["created_at"]);
    let mut session = conversation(
        "claude",
        path,
        "claude-account-export-v1",
        id,
        date(&item["updated_at"]).or(created).unwrap_or(fallback),
    );
    session.created_at = created;
    session.title = string(&item["name"]).unwrap_or_default();
    let messages = item["chat_messages"]
        .as_array()
        .ok_or_else(|| parse_error(path, "Claude conversation is missing its message list"))?;
    for (index, item) in messages.iter().enumerate() {
        let Some(actor) = item["sender"].as_str().and_then(role) else {
            continue;
        };
        let blocks = content(&item["content"]);
        let text = if blocks.is_empty() {
            content(&item["text"])
        } else {
            blocks
        };
        if text.is_empty() {
            continue;
        }
        session.messages.push(message(
            string(&item["uuid"]).or_else(|| Some(format!("message:{index}"))),
            actor,
            text,
            date(&item["created_at"]).unwrap_or(session.updated_at),
            None,
        ));
    }
    Ok(finish(session))
}
