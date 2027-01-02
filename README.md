# Synapse

**Local-first AI context workspace for macOS (Apple Silicon) and Windows.**

Synapse brings your AI conversations, projects, reusable wiki notes, and provider sources into a single fast desktop application backed by SQLite—so you can resume forgotten threads, organize context by directory, and hand off any conversation to Claude Code, Codex, Cursor, Antigravity, or any MCP-compatible client using `/synapse`, `$synapse`, or `synapse mcp`.

> **Supported Release Targets:** macOS Apple Silicon (`aarch64-apple-darwin`) and Windows x64 (`x86_64-pc-windows-msvc`). Intel macOS and Linux are intentionally excluded.

---

## Why Synapse

AI work gets scattered across desktop apps, CLIs, and editors. Synapse gives you one calm, private, local workspace:

- **Resume recent work instantly** — Editorial Home view with a recent-session carousel, copyable `$synapse` resume prompts, a 48-week real activity heatmap, and Recent Contexts.
- **Unified three-panel Chats workspace** — Search, filter by provider or bookmarks, read safely rendered Markdown with syntax-highlighted copyable code blocks, inspect session metadata/models/tokens/referenced files, assign projects, and export to Markdown or JSON.
- **Local Contexts (Projects)** — Grid/list views, search, active/archived filters, sorting, native folder picker, confirmation dialogs, linked conversations, and per-project memories.
- **Verified directory association** — Links conversations to projects strictly by canonical working-directory path boundaries or explicit user assignment (never merges unrelated projects by similar names).
- **Local Wiki & Analytics** — Searchable SQLite knowledge base (notes, decisions, facts, preferences) and real usage counts with zero telemetry.
- **Automatic `/synapse` skill & stdio MCP server** — Auto-installs `~/.agents/skills/synapse/SKILL.md` on startup and exposes a zero-dependency JSON-RPC 2.0 MCP server (`synapse mcp`) for any compatible AI client.
- **Built for 8GB Apple Silicon Macs** — Dedicated single-threaded SQLite worker, WAL mode, bounded async import concurrency, cursor pagination, and zero browser-cookie scraping.

---

## How It Works

### System Architecture

```mermaid
flowchart LR
    subgraph Desktop["Dioxus 0.7 Desktop UI"]
        Home["Home (Resume + Heatmap)"]
        Wiki["Wiki (Memories)"]
        Contexts["Contexts (Projects)"]
        Chats["Chats (3-Panel Reader)"]
        Sources["Sources (Adapters)"]
        Skills["Skills & MCP Config"]
        Analytics["Analytics"]
    end

    subgraph Core["Rust Core"]
        Reg["ProviderRegistry\n(src/integrations)"]
        Pipe["Bounded Async Pipeline\n(Semaphore + SHA-256)"]
        Worker["Dedicated DB Worker\n(synapse-db OS thread)"]
        CLI["Headless CLI\n(synapse list|projects|context)"]
        MCP["Stdio MCP Server\n(synapse mcp)"]
    end

    subgraph Storage["Local Storage"]
        DB[("workspace.sqlite3\nWAL + Foreign Keys")]
        Skill["~/.agents/skills/\nsynapse/SKILL.md"]
    end

    Sources --> Reg --> Pipe --> Worker
    Home & Wiki & Contexts & Chats & Analytics --> Worker
    Skills --> Skill
    Worker --> DB
    CLI --> DB
    MCP --> DB
```

### Context Handoff Flow (`/synapse`, `$synapse`, MCP)

```mermaid
sequenceDiagram
    participant User
    participant App as Synapse Desktop
    participant DB as SQLite (Local)
    participant Agent as AI Client (Claude Code / Codex / Cursor / Antigravity)

    App->>DB: Auto-detect installed tools & import authorized exports
    App->>App: Auto-install ~/.agents/skills/synapse/SKILL.md
    User->>Agent: /synapse <topic or id> (or MCP tool call)
    Agent->>DB: synapse context "<query>" OR MCP get_conversation
    DB-->>Agent: Normalized Markdown transcript + provenance + metadata
    Agent-->>User: Continues from the latest decision seamlessly
```

---

## Database Relationships (SQLite Schema v4)

All state lives locally in `~/Library/Application Support/Synapse/workspace.sqlite3` (macOS) or `%APPDATA%\Synapse\workspace.sqlite3` (Windows), managed with versioned SQL migrations (`migrations/001`–`004`), `WAL` journal mode, `foreign_keys = ON`, and `busy_timeout = 3000ms`.

```mermaid
erDiagram
    PROJECTS ||--o{ CONVERSATIONS : "links (ON DELETE SET NULL)"
    PROJECTS ||--o{ MEMORIES : "scopes (ON DELETE SET NULL)"
    CONVERSATIONS ||--o{ MESSAGES : "contains (CASCADE)"
    CONVERSATIONS ||--o{ TOKEN_USAGE : "records (CASCADE)"
    CONVERSATIONS ||--o{ MEMORIES : "references (SET NULL)"
    MESSAGES ||--o{ ATTACHMENTS : "attaches (CASCADE)"
    MESSAGES ||--o{ TOOL_CALLS : "invokes (CASCADE)"
    MESSAGES ||--o{ TOKEN_USAGE : "attributes (SET NULL)"
    PROVIDERS ||--o{ SYNC_STATE : "tracks cursor"
    PROVIDERS ||--o{ PROVIDER_CONNECTIONS : "status"

    PROJECTS {
        int id PK
        text name
        text description
        text root_path UK
        int archived
        int created_at
        int updated_at
    }
    CONVERSATIONS {
        int id PK
        int project_id FK
        text title
        text provider
        text source_session_id
        text source_provenance
        int bookmarked
        int recorded_tokens
        int updated_at
    }
    MESSAGES {
        text id PK
        int conversation_id FK
        text source_message_id
        int sequence_index
        text role
        text content
        int created_at
    }
    ATTACHMENTS {
        text id PK
        text message_id FK
        text kind
        text name
        text storage_path
        text content_sha256
    }
    TOOL_CALLS {
        text id PK
        text message_id FK
        text source_call_id
        text tool_name
        text arguments_json
        text result_json
        text status
    }
    TOKEN_USAGE {
        text id PK
        int conversation_id FK
        text message_id FK
        text model
        int input_tokens
        int output_tokens
        int cached_tokens
        int total_tokens
    }
    MEMORIES {
        text id PK
        int project_id FK
        int conversation_id FK
        text kind
        text title
        text content
        text tags_json
    }
    SYNC_STATE {
        text id PK
        text provider
        text source_key
        text cursor
        text status
    }
```

Partial unique indexes guarantee idempotent repeated imports:
- `(provider, source_session_id)` on `conversations`
- `(conversation_id, source_message_id)` on `messages`
- `(message_id, source_call_id)` on `tool_calls`
- `(root_path)` on `projects`

---

## Tech Stack

| Layer | Technology | Purpose |
| --- | --- | --- |
| **Language** | Rust (2021 edition) | Memory-safe, zero-GC desktop & CLI runtime |
| **Desktop UI** | Dioxus 0.7 (`desktop`, `router`) | Reactive RSX UI, routing, native `rfd` folder picker via WKWebView/WebView2 |
| **Styling** | Tailwind CSS + custom CSS tokens | Light/dark/system themes, container queries, reduced-motion support |
| **Icons & Type** | `lucide-dioxus`, Geist, JetBrains Mono | Crisp UI icons and bundled typography |
| **Database** | `rusqlite` (bundled SQLite 3) | Local-first persistence, WAL mode, versioned SQL migrations |
| **Async & Concurrency** | `tokio` + dedicated OS DB thread | Non-blocking UI, bounded semaphore import pipeline, safe single-connection SQLite ownership |
| **Serialization & Types** | `serde`, `serde_json`, `chrono`, `uuid` | Canonical conversation IR, JSON/JSONL parsing, UTC timestamps, UUID keys |
| **Error Handling & Logs** | `thiserror`, `anyhow`, `tracing` | Structured repository/adapter errors and diagnostics |
| **Integrity** | Pure-Rust SHA-256 (`src/integrations/hash.rs`) | Deterministic content hashing & deduplication with zero extra crates |
| **Protocol** | Local stdio JSON-RPC 2.0 (MCP `2024-11-05`) | Read-only context server for AI coding assistants |
| **macOS Integration** | `objc2`, `objc2-app-kit`, `objc2-foundation` | Native dock icon setup |
| **CI / Releases** | GitHub Actions (`.github/workflows/release.yml`) | Automated builds for `aarch64-apple-darwin` & `x86_64-pc-windows-msvc` |

---

## Project Structure

```text
synapse/
├── migrations/
│   ├── 001_workspace.sql       # Initial projects, conversations, provider_connections
│   ├── 002_persistence.sql     # Messages, attachments, tool_calls, token_usage, memories, sync_state, settings
│   ├── 003_projects.sql        # root_path, archived, created_at on projects
│   └── 004_conversations.sql   # bookmarked flag & index on conversations
├── skills/synapse/SKILL.md     # Embedded /synapse & $synapse handoff skill
├── src/
│   ├── app.rs                  # Root shell, theme loading, startup skill & tool detection
│   ├── router.rs               # Routes matching Home, Wiki, Contexts, Skills, Chats, Sources, Analytics, Feedback, Settings, Help
│   ├── handoff.rs              # Headless CLI (list, projects, context, mcp) + skill auto-installer
│   ├── mcp/mod.rs              # Zero-dependency stdio MCP server
│   ├── error.rs                # Structured DbError types
│   ├── models/mod.rs           # Strongly typed domain & view models
│   ├── database/               # Migrations runner, dedicated DB worker, repositories, tests
│   ├── integrations/           # Adapter trait, registry, canonical IR, SHA-256, bounded pipeline, detector
│   ├── components/             # UI primitives, command palette, Markdown renderer, edit dialogs
│   ├── layouts/                # Sidebar, header, live sync indicator
│   └── pages/                  # Home, Wiki, Contexts, Skills, Chats, Sources, Analytics, Feedback, Settings, Help
└── .github/workflows/
    └── release.yml             # Release builds for macOS Apple Silicon & Windows x64
```

---

## Getting Started

### Run the Desktop App

Use Dioxus CLI 0.7.10, which matches the framework in `Cargo.lock`.

```sh
dx serve --platform desktop
```

### Build the Desktop Release

```sh
dx build --platform desktop --release --locked
```

Launch the resulting app from `target/dx/synapse/release`. Keep the generated assets with the executable. On macOS they belong in the app's `Contents/Resources/assets` directory. On Windows they belong in the `assets` directory beside `synapse.exe`. GitHub Actions checks these assets before packaging each release.

### Run Verification Checks
```sh
cargo fmt --check
cargo check
cargo clippy --all-targets
cargo test --lib
cargo test --bin synapse
```

---

## CLI & MCP Usage

When invoked with arguments, the same `synapse` binary runs in headless CLI/MCP mode against your local SQLite database:

```sh
synapse list                   # List recent saved conversations
synapse projects               # List active contexts/projects
synapse context <id|query>     # Output Markdown context for handoff
synapse mcp                    # Start local read-only MCP server over stdio
synapse help                   # Show usage
```

### Connect Synapse MCP to Claude Code, Codex, Cursor, Antigravity, or Nessie

```json
{
  "mcpServers": {
    "synapse": {
      "command": "/path/to/synapse",
      "args": ["mcp"]
    }
  }
}
```

Available read-only MCP tools:
- `list_conversations` — filter by `search`, `provider`, and `limit`
- `get_conversation` — fetch full Markdown transcript by `id` or `query`
- `list_projects` — filter by `search` and `filter` (`active` / `archived` / `all`)
- `get_project_context` — fetch project metadata, linked conversations, and saved memories

---

## Privacy & Security

- **100% local-first** — no cloud database, no telemetry, no automatic uploads.
- **No credential scraping** — Synapse never reads browser cookies, session tokens, or private application databases. Local tool detection checks only standard app bundles (`/Applications`, `~/Applications`) and `PATH` binaries.
- **Authorized-root containment** — Export discovery and parsing verify canonical path containment so symlinks or `..` cannot escape the folder you explicitly selected.
- **Safe Markdown rendering** — Messages render directly as Dioxus RSX elements (never `dangerous_inner_html`).

---

## Releasing (GitHub Actions)

Tagging a version builds and attaches release archives exclusively for **macOS Apple Silicon** (`synapse-macos-arm64.dmg`) and **Windows x64** (`synapse-windows-x64.zip`):

```sh
git tag v0.1.0
git push origin v0.1.0
```
