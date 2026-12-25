//! Model Context Protocol server (JSON-RPC 2.0). Shared by the Streamable HTTP
//! endpoint (`POST /mcp`) and the stdio transport (`mindcrab mcp`).
//!
//! Every tool goes through an [`AiView`]: notes marked `ai: false`, paths in
//! `.mcpignore` and folders outside the connection's scope are invisible —
//! they behave exactly like notes that don't exist.

use crate::app::{AResult, App, AppError};
use crate::features::{AiView, TaskFilter};
#[cfg(test)]
use crate::memory::MemoryStoreExt;
use crate::scope::Scope;
use crate::store::StoreExt;
use crab_collab::{CollabExt, DocsExt};
use crab_core::index::{SNIP_END, SNIP_START};
use crab_core::vault::Vault;
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::sync::LazyLock;

pub const SUPPORTED_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "MindCrab is the user's personal Markdown notebook and long-term memory. \
When past context could help, call memory_overview once (a small index), then with a topic, project or query for the facts; since=rev returns only changes. \
Search (search_notes) before writing so you update existing notes instead of creating duplicates. \
Read writing_guide once before writing or reorganising notes. CAPTURE\
Use edit_note, append_to_note or edit_section for targeted changes, write_note only for new notes or full rewrites (pass expected_hash). \
Tasks: list_tasks / add_task / complete_task. Smart tables: create_table / update_table; remarks: add_comment; careful edits: suggest_edit; \
designs and HTML pages: write_artifact; formatting_guide for charts, chips and embeds; query_notes for frontmatter. \
Link related notes with [[wikilinks]], group with #tags. Write in the user's language. \
Some notes are private and invisible to you — don't ask about them. \
Never store secrets (passwords, API keys, card or ID numbers). All changes are versioned and can be restored.";

const CAPTURE_ASKED: &str = "Use remember when the user asks you to keep something (set kind; key if the value may change). ";

const CAPTURE_AUTO: &str = "Save lasting facts with remember on your own: the user's rules, corrections, preferences, \
decisions, goals, key setup and unfinished work (set kind; key if the value may change). \
Not chit-chat, one-off questions or secrets; a guess only as kind inference. \
After a milestone, a decision, or when work stays unfinished, save one checkpoint (remember with checkpoint) — not after every chat. ";

/// Server instructions for a connection.
pub fn instructions(scope: &Scope) -> String {
    INSTRUCTIONS.replace(
        "CAPTURE",
        if scope.read_only {
            ""
        } else if scope.profile.captures() {
            CAPTURE_AUTO
        } else {
            CAPTURE_ASKED
        },
    )
}

pub struct Session {
    /// Name from the client's `initialize` (e.g. "claude-code").
    pub client: String,
    pub scope: Scope,
    /// True when the scope comes from a named connection (its name is used in history).
    pub named: bool,
}

impl Session {
    pub fn new(scope: Scope, named: bool) -> Self {
        Self {
            client: "mcp".into(),
            scope,
            named,
        }
    }

    pub fn source(&self) -> String {
        if self.named {
            format!("mcp:{}", self.scope.name)
        } else {
            format!("mcp:{}", self.client)
        }
    }
}

fn rpc_result(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn rpc_error(id: &Value, code: i64, msg: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg}})
}

/// Most messages accepted in one JSON-RPC batch.
pub const MAX_BATCH: usize = 32;

/// Handles one JSON-RPC message (or batch). Returns `None` for notifications.
pub fn handle(app: &App, session: &mut Session, msg: Value) -> Option<Value> {
    let Value::Array(items) = msg else {
        return handle_one(app, session, msg);
    };
    if items.is_empty() {
        return Some(rpc_error(
            &Value::Null,
            -32600,
            "invalid request: empty batch",
        ));
    }
    if items.len() > MAX_BATCH {
        return Some(rpc_error(
            &Value::Null,
            -32600,
            &format!("invalid request: batch too large (at most {MAX_BATCH} messages)"),
        ));
    }
    let out: Vec<Value> = items
        .into_iter()
        .filter_map(|m| match m {
            Value::Array(_) => Some(rpc_error(
                &Value::Null,
                -32600,
                "invalid request: nested batch",
            )),
            m => handle_one(app, session, m),
        })
        .collect();
    if out.is_empty() {
        None
    } else {
        Some(Value::Array(out))
    }
}

fn handle_one(app: &App, session: &mut Session, msg: Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(json!({}));
    let Some(id) = id else {
        return None; // notification or client response
    };
    let resp = match method {
        "initialize" => {
            if let Some(name) = params.pointer("/clientInfo/name").and_then(Value::as_str) {
                session.client = sanitize_client(name);
            }
            let requested = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("");
            let version = if SUPPORTED_VERSIONS.contains(&requested) {
                requested
            } else {
                SUPPORTED_VERSIONS[0]
            };
            rpc_result(
                &id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "mindcrab", "title": "MindCrab", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": instructions(&session.scope),
                }),
            )
        }
        "ping" => rpc_result(&id, json!({})),
        "tools/list" => rpc_result(&id, json!({"tools": tool_defs(session.scope.read_only)})),
        "resources/list" => rpc_result(&id, json!({"resources": []})),
        "resources/templates/list" => rpc_result(&id, json!({"resourceTemplates": []})),
        "prompts/list" => rpc_result(&id, json!({"prompts": []})),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            if !tool_defs(session.scope.read_only)
                .iter()
                .any(|t| t["name"] == name)
            {
                return Some(rpc_error(&id, -32602, &format!("unknown tool: {name}")));
            }
            let (text, is_error) = match call_tool(app, session, name, &args) {
                Ok(t) => (t, false),
                Err(e) => (format!("Error: {e}"), true),
            };
            rpc_result(
                &id,
                json!({"content": [{"type": "text", "text": text}], "isError": is_error}),
            )
        }
        _ => rpc_error(&id, -32601, &format!("method not found: {method}")),
    };
    Some(resp)
}

fn sanitize_client(name: &str) -> String {
    let s: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '))
        .take(40)
        .collect();
    let s = s.trim().replace(' ', "-").to_lowercase();
    if s.is_empty() { "client".into() } else { s }
}

// ---------------------------------------------------------------- tool definitions

fn schema(props: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}

fn tool(
    name: &str,
    title: &str,
    desc: &str,
    input: Value,
    read_only: bool,
    destructive: bool,
) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": desc,
        "inputSchema": input,
        "annotations": {
            "title": title,
            "readOnlyHint": read_only,
            "destructiveHint": destructive,
            "idempotentHint": read_only,
            "openWorldHint": false
        }
    })
}

static TOOLS_READ_WRITE: LazyLock<Vec<Value>> = LazyLock::new(|| build_tool_defs(false));
static TOOLS_READ_ONLY: LazyLock<Vec<Value>> = LazyLock::new(|| build_tool_defs(true));

/// Tool definitions, built once per kind of connection.
pub fn tool_defs(read_only: bool) -> &'static [Value] {
    if read_only {
        &TOOLS_READ_ONLY
    } else {
        &TOOLS_READ_WRITE
    }
}

fn build_tool_defs(read_only: bool) -> Vec<Value> {
    let path = json!({"type": "string", "description": "Note path relative to the vault, e.g. 'Projects/MindCrab.md' (.md optional). A note name or title also works."});
    let hash = json!({"type": "string", "description": "Optional. The hash from read_note; the write fails if the note changed since. Use 'new' to require that the note does not exist yet."});
    let date = json!({"type": "string", "description": "YYYY-MM-DD"});
    let mut tools = vec![
        tool(
            "memory_overview",
            "Memory overview",
            "Start here. No arguments: a tiny index. With topic, project and/or query: the most relevant remembered facts within budget (tokens) and limit. since: the rev of your last read of the same topic/project, returns only changes ({} if none). compact:false: the full overview (MEMORY.md, recent notes, tags, tasks).",
            schema(
                json!({
                    "topic": {"type": "string"},
                    "project": {"type": "string"},
                    "query": {"type": "string"},
                    "since": {"type": "string"},
                    "budget": {"type": "integer", "minimum": 50, "maximum": 4000},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 50},
                    "history": {"type": "boolean", "description": "Include replaced and expired facts"},
                    "id": {"type": "string", "description": "One fact with its source and history"},
                    "compact": {"type": "boolean", "default": true}
                }),
                &[],
            ),
            true,
            false,
        ),
        tool(
            "search_notes",
            "Search notes",
            "Searches all notes by words and — when semantic search is configured — by meaning (results marked ≈). Diacritics are ignored (seker finds şeker). Filters: tag:name, path:Folder, \"exact phrase\". Use this to recall what the user told you before.",
            schema(
                json!({
                    "query": {"type": "string", "description": "Search words and optional filters, e.g. 'docker caddy tag:server'"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 50, "default": 10},
                    "mode": {"type": "string", "enum": ["auto", "keyword", "semantic"], "default": "auto"}
                }),
                &["query"],
            ),
            true,
            false,
        ),
        tool(
            "read_note",
            "Read note",
            "Returns the full Markdown of a note with its hash (for safe edits), tags and the notes linking to it.",
            schema(json!({"path": path}), &["path"]),
            true,
            false,
        ),
        tool(
            "list_notes",
            "List notes",
            "Lists notes, optionally inside a folder, alphabetically or by most recently changed.",
            schema(
                json!({
                    "folder": {"type": "string", "description": "Optional folder, e.g. 'Memory'"},
                    "recent": {"type": "boolean", "default": false},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 500, "default": 100}
                }),
                &[],
            ),
            true,
            false,
        ),
        tool(
            "get_links",
            "Get links",
            "The knowledge graph around a note: backlinks (with context), outgoing links and unlinked mentions.",
            schema(json!({"path": path}), &["path"]),
            true,
            false,
        ),
        tool(
            "related_notes",
            "Related notes",
            "Notes closest in meaning to the given note (needs semantic search). Good for finding context the user never linked.",
            schema(
                json!({"path": path, "limit": {"type": "integer", "minimum": 1, "maximum": 30, "default": 8}}),
                &["path"],
            ),
            true,
            false,
        ),
        tool(
            "list_tags",
            "List tags",
            "All tags with note counts.",
            schema(json!({}), &[]),
            true,
            false,
        ),
        tool(
            "query_notes",
            "Query notes (bases)",
            "Structured query over note frontmatter, like a database: filter by folder/tag/conditions, pick columns, sort. Conditions look like 'rating >= 4', 'status != done', 'has author', 'tags contains book'. Built-in fields: title, path, folder, name, tags, modified.",
            schema(
                json!({
                    "from": {"type": "string", "description": "Folder"},
                    "tag": {"type": "string"},
                    "where": {"type": "array", "items": {"type": "string"}},
                    "columns": {"type": "array", "items": {"type": "string"}},
                    "sort": {"type": "string", "description": "Field, '-' prefix for descending, e.g. '-rating'"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 500, "default": 50}
                }),
                &[],
            ),
            true,
            false,
        ),
        tool(
            "list_tasks",
            "List tasks",
            "Checkbox tasks from all notes (Obsidian Tasks syntax: 📅 due, ⏳ scheduled, ✅ done). Sorted by due date.",
            schema(
                json!({
                    "status": {"type": "string", "enum": ["open", "done", "all"], "default": "open"},
                    "due_before": date,
                    "query": {"type": "string", "description": "Text filter"},
                    "folder": {"type": "string"}
                }),
                &[],
            ),
            true,
            false,
        ),
        tool(
            "note_history",
            "Note history",
            "Earlier versions of a note (who changed it and when). Pass revision_id to read that version's content.",
            schema(
                json!({"path": path, "revision_id": {"type": "integer"}}),
                &["path"],
            ),
            true,
            false,
        ),
        tool(
            "daily_note",
            "Journal note",
            "Reads the journal note for a day (default today), an ISO week or a month. With 'append', adds text to it (created if missing) — use for a log of what happened or was decided.",
            schema(
                json!({
                    "date": {"type": "string", "description": "YYYY-MM-DD, default today"},
                    "period": {"type": "string", "enum": ["day", "week", "month"], "default": "day"},
                    "append": {"type": "string", "description": "Optional Markdown to append (write access required)"}
                }),
                &[],
            ),
            read_only,
            false,
        ),
        tool(
            "memory_review",
            "Review memory",
            "Finds facts in the memory folder that repeat each other and facts older than six months, so you can merge or refresh them with edit_note (ask the user when unsure).",
            schema(json!({}), &[]),
            true,
            false,
        ),
    ];
    tools.extend([
        tool("read_table", "Read table",
            "Reads the smart tables of a note as JSON: columns with their types (select options, checkbox, date, rating…) and rows. Use the table id or position with update_table.",
            schema(json!({"path": path, "table": {"type": "string", "description": "Optional table id or 0-based position; default: all tables"}}), &["path"]), true, false),
        tool("list_comments", "List comments",
            "Lists the comment threads on a note (quoted text, comments, replies, who wrote them). The user may leave comments for you to act on.",
            schema(json!({"path": path, "include_resolved": {"type": "boolean", "default": false}}), &["path"]), true, false),
        tool("writing_guide", "Writing guide",
            "How to decide where content goes, how big a change to make, when to edit vs suggest vs comment, and which block fits (smart table, chart, callout, diagram, HTML artifact). Read once before writing or reorganising notes.",
            schema(json!({}), &[]), true, false),
        tool("formatting_guide", "Formatting guide",
            "Explains MindCrab's rich Markdown: smart tables with typed columns, charts, HTML designs/artifacts, embeds, callouts, toggles, date and @mention chips. Read before writing rich content.",
            schema(json!({}), &[]), true, false),
    ]);
    if read_only {
        return tools;
    }
    tools.extend([
        tool("remember", "Remember a fact",
            "Saves one durable fact (one sentence) in Memory/<topic>.md; reuse a topic from memory_overview. With key or supersedes it replaces the earlier fact (kept under History); saying a fact again confirms it. checkpoint {done,next,open,refs} keeps one short status per project. archive: id moves a fact under History (fact = reason). Some connections need the user's approval.",
            schema(json!({
                "fact": {"type": "string"},
                "topic": {"type": "string", "description": "Topic note name, e.g. 'Preferences', 'Servers', 'People'. Default: Inbox"},
                "tags": {"type": "array", "items": {"type": "string"}},
                "kind": {"type": "string", "enum": ["rule", "decision", "correction", "preference", "goal", "project", "wip", "fact", "checkpoint", "temp", "inference"]},
                "key": {"type": "string", "description": "e.g. 'operating_system'"},
                "project": {"type": "string"},
                "supersedes": {"type": "string", "description": "id of the fact it replaces"},
                "until": {"type": "string", "description": "YYYY-MM-DD"},
                "checkpoint": {"type": "object", "properties": {
                    "done": {"type": "string"}, "next": {"type": "string"},
                    "open": {"type": "array", "items": {"type": "string"}},
                    "refs": {"type": "array", "items": {"type": "string"}, "description": "Note paths"}
                }},
                "archive": {"type": "string", "description": "id of a fact to archive"},
                "person": {"type": "string", "description": "Name of someone in the user's life the fact is about (role, relation — no health or private details)"}
            }), &["fact"]), false, false),
        tool("write_note", "Write note",
            "Creates a note or replaces its whole content. Prefer edit_note/append_to_note for changes to existing notes. Folders are created automatically.",
            schema(json!({"path": path, "content": {"type": "string"}, "expected_hash": hash}), &["path", "content"]), false, true),
        tool("edit_note", "Edit note",
            "Replaces one exact occurrence of old_text with new_text. old_text must match exactly once. Empty new_text deletes.",
            schema(json!({"path": path, "old_text": {"type": "string"}, "new_text": {"type": "string"}, "expected_hash": hash}), &["path", "old_text", "new_text"]), false, true),
        tool("append_to_note", "Append to note",
            "Appends Markdown to the end of a note, or to the end of a heading's section. Creates the note (and the heading) if missing.",
            schema(json!({"path": path, "text": {"type": "string"}, "heading": {"type": "string"}}), &["path", "text"]), false, false),
        tool("add_task", "Add task",
            "Adds a checkbox task (with optional due date) to a note — by default under 'Tasks' in today's journal.",
            schema(json!({"text": {"type": "string"}, "due": date, "path": {"type": "string", "description": "Optional note to add it to"}}), &["text"]), false, false),
        tool("complete_task", "Complete / reopen task",
            "Toggles a task's checkbox. Identify it by path plus line (from list_tasks) or by a unique piece of its text.",
            schema(json!({"path": path, "line": {"type": "integer"}, "text": {"type": "string"}}), &["path"]), false, false),
        tool("move_note", "Move / rename note",
            "Renames or moves a note — or a whole folder — and updates every [[link]] that points to the moved notes.",
            schema(json!({"from": path, "to": {"type": "string"}}), &["from", "to"]), false, false),
        tool("delete_note", "Delete note",
            "Moves a note to the vault trash. Only do this when the user asks. It can be restored from history.",
            schema(json!({"path": path}), &["path"]), false, true),
        tool("restore_revision", "Restore revision",
            "Restores a note to an earlier version from note_history.",
            schema(json!({"revision_id": {"type": "integer"}}), &["revision_id"]), false, true),
        tool("edit_section", "Edit section",
            "Changes the part of a note under a heading without rewriting the note: append/prepend to the section's own text, replace it, insert new content after the whole section (subsections included) or delete the section.",
            schema(json!({
                "path": path,
                "heading": {"type": "string", "description": "Heading text, any level, case-insensitive (without #)"},
                "action": {"type": "string", "enum": ["append", "prepend", "replace", "insert_after", "delete"]},
                "text": {"type": "string", "description": "Markdown (not needed for delete)"},
                "expected_hash": hash
            }), &["path", "heading", "action"]), false, false),
        tool("create_table", "Create table",
            "Adds a smart table to a note (created if missing), at the end or under a heading. Column types: text, number, select (one colored option, e.g. a status), multi, checkbox, date (YYYY-MM-DD), rating (0-5), url, person.",
            schema(json!({
                "path": path,
                "id": {"type": "string", "description": "Short id to refer to the table later, e.g. 'videos'"},
                "columns": {"type": "array", "items": {"type": ["string", "object"]}, "description": "Names, or {name, type, options} — options for select/multi: ['Idea','Filming','Published']"},
                "rows": {"type": "array", "items": {"type": ["object", "array"]}, "description": "Rows as {column: value}"},
                "heading": {"type": "string", "description": "Optional heading to put it under"}
            }), &["path", "columns"]), false, false),
        tool("update_table", "Update table",
            "Changes a smart table with operations, applied in order: {op:'set', row, values:{col: value}} · {op:'add_row', values, at?} · {op:'delete_row', row} · {op:'move_row', row, to} · {op:'add_column', name, type?, options?} · {op:'set_column', name, rename?, type?, options?} · {op:'delete_column', name} · {op:'sort', by, desc?}. A row is a 0-based index, a first-column value or {column: value}. Unknown select values become new options.",
            schema(json!({
                "path": path,
                "table": {"type": "string", "description": "Table id or 0-based position (default: the first table)"},
                "ops": {"type": "array", "items": {"type": "object"}},
                "expected_hash": hash
            }), &["path", "ops"]), false, false),
        tool("add_comment", "Comment",
            "Leaves a comment on a note for the user — on specific words (quote) or the whole note — or replies to a thread (reply_to). Good for questions and review remarks that shouldn't change the text.",
            schema(json!({
                "path": path,
                "body": {"type": "string"},
                "quote": {"type": "string", "description": "Exact words of the note the comment is about"},
                "reply_to": {"type": "integer", "description": "Comment id to reply to (path is then ignored)"}
            }), &["body"]), false, false),
        tool("resolve_comment", "Resolve comment",
            "Marks a comment thread as resolved (or reopens it), e.g. after doing what it asked.",
            schema(json!({"id": {"type": "integer"}, "resolved": {"type": "boolean", "default": true}}), &["id"]), false, false),
        tool("suggest_edit", "Suggest edit",
            "Proposes a change instead of making it: the user sees old → new in the note and accepts or rejects it. Use when the user asked for suggestions or for edits to text they wrote carefully.",
            schema(json!({
                "path": path,
                "old_text": {"type": "string", "description": "Exact text to replace, unique in the note"},
                "new_text": {"type": "string"},
                "reason": {"type": "string", "description": "One short line on why"}
            }), &["path", "old_text", "new_text"]), false, false),
        tool("write_artifact", "Write HTML artifact",
            "Saves a self-contained HTML page (a design, mockup, mini app, chart page) into the vault. It is shown live, sandboxed, wherever a note embeds it with ![[name.html]]; pass embed_in to add that embed to a note.",
            schema(json!({
                "path": {"type": "string", "description": "e.g. 'Designs/Landing.html'"},
                "html": {"type": "string"},
                "embed_in": {"type": "string", "description": "Optional note to append the embed to"},
                "height": {"type": "integer", "description": "Optional embed height in px"}
            }), &["path", "html"]), false, false),
    ]);
    tools
}

// ---------------------------------------------------------------- helpers

fn s<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
}

fn req<'a>(args: &'a Value, key: &str) -> Result<&'a str, AppError> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::BadRequest(format!("missing argument: {key}")))
}

fn clean_snippet(sn: &str) -> String {
    sn.replace([SNIP_START, SNIP_END], "**").replace('\n', " ")
}

fn fmt_time(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

fn hidden(p: &str) -> AppError {
    AppError::NotFound(format!(
        "no note matches '{p}' — use search_notes to find it"
    ))
}

/// Resolves a note the AI may read (hidden notes look like missing ones).
fn readable(app: &App, v: &AiView, name: &str) -> AResult<String> {
    let p = app.find_note(name).map_err(|_| hidden(name))?;
    if v.can_open(&p) {
        Ok(p)
    } else {
        Err(hidden(name))
    }
}

fn bad_path(e: anyhow::Error) -> AppError {
    AppError::BadRequest(e.to_string())
}

/// Checks that the AI may create/change `path` (which may not exist yet).
fn writable(app: &App, v: &AiView, path: &str) -> AResult<String> {
    let p = match app.find_note(path) {
        Ok(p) => p,
        Err(_) => {
            // The write looks the cleaned path up again, which may find a note the raw
            // one did not (`./A/b` → `X/A/b.md`): check the note it will really reach.
            let clean = Vault::clean_note(path).map_err(bad_path)?;
            app.find_note(&clean).unwrap_or(clean)
        }
    };
    check_writable(v, &p, path)?;
    Ok(p)
}

/// Like [`writable`] for a path that is used as given, without a lookup by
/// name — normalised exactly as the write itself will do it (`Vault::clean_note`).
fn writable_exact(v: &AiView, path: &str) -> AResult<String> {
    let p = Vault::clean_note(path).map_err(bad_path)?;
    check_writable(v, &p, path)?;
    Ok(p)
}

/// `p` is a clean note path; `asked` is what the AI passed.
fn check_writable(v: &AiView, p: &str, asked: &str) -> AResult<()> {
    if v.can_change(p) {
        return Ok(());
    }
    // The answer must not tell whether a note out of reach exists, or where it is.
    if v.scope.read_only || !v.scope.folder_allowed(p) {
        return Err(AppError::BadRequest(format!(
            "this connection may not change '{asked}' (read-only or outside its folders: {})",
            if v.scope.folders.is_empty() {
                "whole vault".to_string()
            } else {
                v.scope.folders.join(", ")
            }
        )));
    }
    Err(hidden(asked))
}

/// A revision the AI may see: its note is visible to this connection and
/// neither it nor a later version of the note is private (this also covers
/// private notes that were deleted). Anything else looks missing.
fn visible_revision(app: &App, v: &AiView, id: i64) -> AResult<(String, String)> {
    let missing = || AppError::NotFound(format!("revision {id} not found"));
    let (p, content) = app.idx().ai_revision(id)?.ok_or_else(missing)?;
    if !v.can_read(&p) {
        return Err(missing());
    }
    Ok((p, content))
}

fn task_line(t: &crate::store::TaskRow) -> String {
    let mut s = format!("- [{}] ", if t.done { "x" } else { " " });
    if let Some(start) = &t.time {
        s.push_str(start);
        if let Some(e) = &t.end {
            let _ = write!(s, " - {e}");
        }
        s.push(' ');
    }
    s.push_str(&t.text);
    if let Some(d) = &t.due {
        let _ = write!(s, " 📅 {d}");
    }
    if let Some(d) = &t.scheduled {
        let _ = write!(s, " ⏳ {d}");
    }
    if t.priority > 0 {
        s.push_str(if t.priority >= 2 { " ⏫" } else { " 🔼" });
    }
    let _ = write!(s, " — {}:{}", t.path, t.line);
    s
}

// ---------------------------------------------------------------- tools

pub fn call_tool(app: &App, session: &Session, name: &str, a: &Value) -> Result<String, AppError> {
    let src = session.source();
    let v = app.ai_view(session.scope.clone())?;
    let mut out = String::new();
    match name {
        "memory_overview" => {
            let f = crate::memory::Fetch {
                topic: s(a, "topic").map(String::from),
                project: s(a, "project").map(String::from),
                query: s(a, "query").map(String::from),
                since: s(a, "since").map(String::from),
                budget: a
                    .get("budget")
                    .and_then(Value::as_u64)
                    .map(|b| b as usize)
                    .unwrap_or(app.settings.memory_budget)
                    .clamp(50, 4000),
                limit: a
                    .get("limit")
                    .and_then(Value::as_u64)
                    .map(|l| l as usize)
                    .unwrap_or(app.settings.memory_limit)
                    .clamp(1, 50),
                history: a.get("history").and_then(Value::as_bool).unwrap_or(false),
                id: s(a, "id").map(String::from),
            };
            if f.topic.is_some() || f.project.is_some() || f.query.is_some() || f.id.is_some() {
                return app.memory_fetch(&v, &f);
            }
            if a.get("compact").and_then(Value::as_bool).unwrap_or(true) {
                return app.memory_index(&v, f.since.as_deref());
            }
            match app
                .read_note("MEMORY.md")
                .ok()
                .filter(|_| v.can_open("MEMORY.md"))
            {
                Some(n) => {
                    let _ = writeln!(
                        out,
                        "# MEMORY.md (hash {})\n\n{}\n",
                        n.hash,
                        n.content.trim()
                    );
                }
                None => out.push_str(
                    "(No MEMORY.md yet. You may create one as an index for future sessions.)\n\n",
                ),
            }
            let es = app.embed_status();
            let sem = if es["enabled"] == true {
                "on (search finds notes by meaning too)"
            } else {
                "off (keyword search only)"
            };
            let all = app.idx().list(None, true, 1_000_000)?;
            let visible: Vec<_> = all.into_iter().filter(|m| v.can_read(&m.path)).collect();
            let _ = writeln!(
                out,
                "## Vault\n{} notes visible to you. Today is {}. Semantic search: {sem}.",
                visible.len(),
                chrono::Local::now().format("%Y-%m-%d (%A)")
            );
            if v.scope.read_only {
                out.push_str("This connection is read-only.\n");
            }
            if !v.scope.folders.is_empty() {
                let _ = writeln!(
                    out,
                    "This connection can only see: {}.",
                    v.scope.folders.join(", ")
                );
            }
            let pending = app.idx().pending_count()?;
            if session.scope.review && pending > 0 {
                let _ = writeln!(
                    out,
                    "{pending} remembered fact(s) are waiting for the user's approval."
                );
            }
            let mem_prefix = format!("{}/", app.settings.memory_dir);
            let topics: Vec<_> = visible
                .iter()
                .filter(|m| m.path.starts_with(&mem_prefix))
                .collect();
            if !topics.is_empty() {
                out.push_str("\n## Memory topics\n");
                for m in topics {
                    let _ = writeln!(out, "- {} ({})", m.path, m.title);
                }
            }
            out.push_str("\n## Recently changed\n");
            for m in visible.iter().take(12) {
                let _ = writeln!(out, "- {} — {} ({})", m.path, m.title, fmt_time(m.mtime));
            }
            let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
            for m in &visible {
                for t in &m.tags {
                    *counts.entry(t.as_str()).or_default() += 1;
                }
            }
            let mut tags: Vec<_> = counts.into_iter().collect();
            tags.sort_by_key(|x| std::cmp::Reverse(x.1));
            if !tags.is_empty() {
                out.push_str("\n## Top tags\n");
                out.push_str(
                    &tags
                        .iter()
                        .take(30)
                        .map(|(t, c)| format!("#{t} ({c})"))
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                out.push('\n');
            }
            let soon = (chrono::Local::now() + chrono::Duration::days(7))
                .format("%Y-%m-%d")
                .to_string();
            let due = app.tasks(
                &TaskFilter {
                    due_before: Some(soon),
                    ..Default::default()
                },
                Some(&v),
            )?;
            if !due.is_empty() {
                out.push_str("\n## Open tasks due within a week\n");
                for t in due.iter().take(15) {
                    let _ = writeln!(out, "{}", task_line(t));
                }
            }
        }
        "search_notes" => {
            let q = req(a, "query")?;
            let limit = a
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(10)
                .clamp(1, 50) as usize;
            let res = app.search(q, limit * 3 + 10, s(a, "mode").unwrap_or("auto"))?;
            if let Some(w) = &res.warning {
                let _ = writeln!(out, "(note: {w}; showing keyword results)");
            }
            let hits: Vec<_> = res
                .hits
                .into_iter()
                .filter(|h| v.can_read(&h.path))
                .take(limit)
                .collect();
            if hits.is_empty() {
                return Ok(format!(
                    "No notes match '{q}'. Try fewer or different words."
                ));
            }
            for h in hits {
                let tags = if h.tags.is_empty() {
                    String::new()
                } else {
                    format!(" [#{}]", h.tags.join(" #"))
                };
                let mark = if h.semantic { " ≈" } else { "" };
                let _ = writeln!(out, "- **{}**{mark} — {}{tags}", h.path, h.title);
                if !h.snippet.is_empty() {
                    let _ = writeln!(out, "  {}", clean_snippet(&h.snippet));
                }
            }
        }
        "read_note" => {
            let path = readable(app, &v, req(a, "path")?)?;
            let n = app.read_note(&path)?;
            let back: Vec<String> = app
                .idx()
                .backlinks(&path)?
                .into_iter()
                .map(|b| b.path)
                .filter(|p| v.can_read(p))
                .collect();
            let _ = writeln!(
                out,
                "path: {}\nhash: {}\nmodified: {}",
                n.path,
                n.hash,
                fmt_time(n.mtime)
            );
            if !n.tags.is_empty() {
                let _ = writeln!(out, "tags: #{}", n.tags.join(" #"));
            }
            if !back.is_empty() {
                let _ = writeln!(out, "linked from: {}", back.join(", "));
            }
            if !v.can_write(&path) {
                out.push_str("access: read-only\n");
            }
            let _ = write!(out, "-----\n{}", n.content);
        }
        "list_notes" => {
            let recent = a.get("recent").and_then(Value::as_bool).unwrap_or(false);
            let limit = a
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(100)
                .clamp(1, 500) as usize;
            // Fetch a little more than asked (hidden notes are skipped) and grow
            // the window only while hidden notes keep it from filling up.
            let mut fetch = limit + 32;
            let notes: Vec<_> = loop {
                let rows = app.idx().list(s(a, "folder"), recent, fetch)?;
                let complete = rows.len() < fetch;
                let visible: Vec<_> = rows
                    .into_iter()
                    .filter(|m| v.can_read(&m.path))
                    .take(limit)
                    .collect();
                if complete || visible.len() >= limit {
                    break visible;
                }
                fetch = fetch.saturating_mul(4);
            };
            if notes.is_empty() {
                return Ok("No notes found.".into());
            }
            for m in notes {
                let _ = writeln!(out, "- {} — {} ({})", m.path, m.title, fmt_time(m.mtime));
            }
        }
        "get_links" => {
            let path = readable(app, &v, req(a, "path")?)?;
            let idx = app.idx();
            let _ = writeln!(out, "# Links for {path}\n\n## Backlinks");
            let back: Vec<_> = idx
                .backlinks(&path)?
                .into_iter()
                .filter(|b| v.can_read(&b.path))
                .collect();
            if back.is_empty() {
                out.push_str("(none)\n");
            }
            for b in back {
                let _ = writeln!(out, "- {} — {}", b.path, b.context);
            }
            out.push_str("\n## Outgoing\n");
            for l in idx.outgoing(&path)? {
                match l.path.filter(|p| v.can_read(p)) {
                    Some(p) => {
                        let _ = writeln!(out, "- [[{}]] → {p}", l.target);
                    }
                    None => {
                        let _ = writeln!(out, "- [[{}]] → (missing note)", l.target);
                    }
                }
            }
            let un: Vec<_> = idx
                .unlinked_mentions(&path, 20)?
                .into_iter()
                .filter(|h| v.can_read(&h.path))
                .take(10)
                .collect();
            if !un.is_empty() {
                out.push_str("\n## Unlinked mentions\n");
                for h in un {
                    let _ = writeln!(out, "- {} — {}", h.path, clean_snippet(&h.snippet));
                }
            }
        }
        "related_notes" => {
            let path = readable(app, &v, req(a, "path")?)?;
            if !app.semantic_enabled() {
                return Ok(
                    "Semantic search is not configured on this server. Use get_links instead."
                        .into(),
                );
            }
            let limit = a
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(8)
                .clamp(1, 30) as usize;
            let rel: Vec<_> = app
                .related(&path, limit * 2)?
                .into_iter()
                .filter(|r| v.can_read(&r.path))
                .take(limit)
                .collect();
            if rel.is_empty() {
                return Ok(format!("No related notes yet for {path}."));
            }
            for r in rel {
                let _ = writeln!(
                    out,
                    "- **{}** — {} (similarity {:.2})\n  {}",
                    r.path, r.title, r.score, r.snippet
                );
            }
        }
        "list_tags" => {
            let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
            for m in app
                .idx()
                .list(None, false, 1_000_000)?
                .into_iter()
                .filter(|m| v.can_read(&m.path))
            {
                for t in m.tags {
                    *counts.entry(t).or_default() += 1;
                }
            }
            if counts.is_empty() {
                return Ok("No tags yet.".into());
            }
            let mut tags: Vec<_> = counts.into_iter().collect();
            tags.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
            for (t, c) in tags {
                let _ = writeln!(out, "#{t} ({c})");
            }
        }
        "query_notes" => {
            let list = |k: &str| -> Vec<String> {
                a.get(k)
                    .and_then(Value::as_array)
                    .map(|x| {
                        x.iter()
                            .filter_map(|y| y.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let spec = crab_formats::bases::Spec {
                from: s(a, "from").map(String::from),
                tag: s(a, "tag").map(String::from),
                filters: list("where"),
                columns: list("columns"),
                sort: s(a, "sort").map(String::from),
                limit: Some(
                    a.get("limit")
                        .and_then(Value::as_u64)
                        .unwrap_or(50)
                        .clamp(1, 500) as usize,
                ),
                view: None,
            };
            let r = app.base_query(&spec, Some(&v))?;
            if r.rows.is_empty() {
                return Ok("No notes match.".into());
            }
            let cell = |x: &Value| match x {
                Value::Null => String::new(),
                Value::String(s) => s.replace('|', "\\|"),
                Value::Array(a) => a
                    .iter()
                    .map(|y| {
                        y.as_str()
                            .map(String::from)
                            .unwrap_or_else(|| y.to_string())
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
                o => o.to_string(),
            };
            let _ = writeln!(out, "| path | {} |", r.columns.join(" | "));
            let _ = writeln!(out, "|---|{}", "---|".repeat(r.columns.len()));
            for row in &r.rows {
                let _ = writeln!(
                    out,
                    "| {} | {} |",
                    row.path,
                    row.values.iter().map(cell).collect::<Vec<_>>().join(" | ")
                );
            }
            if r.total > r.rows.len() {
                let _ = writeln!(out, "\n({} of {} shown)", r.rows.len(), r.total);
            }
        }
        "list_tasks" => {
            let status = s(a, "status").unwrap_or("open");
            let f = TaskFilter {
                include_done: status != "open",
                due_before: s(a, "due_before").map(String::from),
                query: s(a, "query").map(String::from),
                path: s(a, "folder").map(String::from),
                ..Default::default()
            };
            let tasks: Vec<_> = app
                .tasks(&f, Some(&v))?
                .into_iter()
                .filter(|t| status != "done" || t.done)
                .take(200)
                .collect();
            if tasks.is_empty() {
                return Ok("No tasks found.".into());
            }
            for t in tasks {
                let _ = writeln!(out, "{}", task_line(&t));
            }
        }
        "note_history" => {
            if let Some(id) = a.get("revision_id").and_then(Value::as_i64) {
                let (p, content) = visible_revision(app, &v, id)?;
                let _ = write!(out, "revision {id} of {p}\n-----\n{content}");
            } else {
                let raw = req(a, "path")?;
                let path = app
                    .find_note(raw)
                    .or_else(|_| Vault::clean_note(raw).map_err(bad_path))?;
                if !v.can_open(&path) {
                    return Err(hidden(raw));
                }
                // Private versions (and what came before them) are left out.
                let revs = app.idx().ai_revisions(&path, 50)?;
                if revs.is_empty() {
                    return Ok(format!("No earlier versions of {path}."));
                }
                let _ = writeln!(
                    out,
                    "Earlier versions of {path} (newest first). Each is the content *before* the change by 'replaced by':"
                );
                for r in &revs {
                    let _ = writeln!(
                        out,
                        "- revision_id {} — {} — replaced by {} — {} bytes",
                        r.id,
                        fmt_time(r.created_at),
                        r.source,
                        r.size
                    );
                }
            }
        }
        "daily_note" => {
            let period = s(a, "period").unwrap_or("day");
            let path = app.period_path(period, s(a, "date"))?;
            match s(a, "append").filter(|t| !t.trim().is_empty()) {
                Some(text) => {
                    if session.scope.read_only {
                        return Err(AppError::BadRequest("this connection is read-only".into()));
                    }
                    writable_exact(&v, &path)?;
                    let path = app.ensure_period(period, s(a, "date"), &src)?;
                    let time = chrono::Local::now().format("%H:%M");
                    let text = if text.trim_start().starts_with(['-', '#', '>', '*']) {
                        text.to_string()
                    } else {
                        format!("- {time} {}", text.trim())
                    };
                    let r = app.append(&path, &text, None, &src)?;
                    let _ = writeln!(out, "Appended to {} (hash {}).", r.path, r.hash);
                }
                None => {
                    if !v.can_open(&path) {
                        return Err(hidden(&path));
                    }
                    match app.read_note(&path) {
                        Ok(n) => {
                            let _ = write!(
                                out,
                                "path: {}\nhash: {}\n-----\n{}",
                                n.path, n.hash, n.content
                            );
                        }
                        Err(_) => out = format!("No journal note for {path} yet."),
                    }
                }
            }
        }
        "memory_review" => {
            let r = app.memory_review(Some(&v))?;
            let _ = writeln!(out, "{} facts in the memory folder.", r["facts"]);
            let fact = |f: &Value| {
                let id = f["id"].as_str().unwrap_or("");
                format!(
                    "^{id} {}:{} «{}»",
                    f["path"].as_str().unwrap_or(""),
                    f["line"],
                    f["text"].as_str().unwrap_or("")
                )
            };
            let dups = r["duplicates"].as_array().cloned().unwrap_or_default();
            if dups.is_empty() {
                out.push_str("No repeated facts found.\n");
            } else {
                out.push_str("\n## Possible repeats (keep the newer/more precise one; archive the other with remember{archive:id})\n");
                for d in dups.iter().take(25) {
                    let _ = writeln!(
                        out,
                        "- {}\n  {} (similarity {:.2})",
                        fact(&d["a"]),
                        fact(&d["b"]),
                        d["score"].as_f64().unwrap_or(0.0)
                    );
                }
            }
            let stale = r["stale"].as_array().cloned().unwrap_or_default();
            if !stale.is_empty() {
                out.push_str("\n## May be out of date (ask the user; remember the same fact again to confirm it, or archive it)\n");
                for f in stale.iter().take(25) {
                    let _ = writeln!(
                        out,
                        "- ^{} {} «{}» ({})",
                        f["id"].as_str().unwrap_or(""),
                        f["kind"].as_str().unwrap_or(""),
                        f["text"].as_str().unwrap_or(""),
                        f["reason"].as_str().unwrap_or("")
                    );
                }
            }
        }
        "remember" => {
            let tags: Vec<String> = a
                .get("tags")
                .and_then(Value::as_array)
                .map(|x| {
                    x.iter()
                        .filter_map(|t| t.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let input = crate::memory::MemInput {
                fact: req(a, "fact")?.to_string(),
                topic: s(a, "topic").map(String::from),
                tags,
                kind: s(a, "kind").map(String::from),
                key: s(a, "key").map(String::from),
                project: s(a, "project").map(String::from),
                supersedes: s(a, "supersedes").map(String::from),
                until: s(a, "until").map(String::from),
                checkpoint: a
                    .get("checkpoint")
                    .and_then(crate::memory::Checkpoint::from_json),
                archive: s(a, "archive")
                    .filter(|x| !x.trim().is_empty())
                    .map(String::from),
                person: s(a, "person").map(String::from),
                source: src.clone(),
            };
            // Check the note `remember` will really write to (its topic clean-up
            // turns `/` into `-` and drops leading dots). Archiving checks the
            // note of the fact it archives.
            if input.archive.is_none() {
                writable_exact(&v, &app.memory_target_path(&input))?;
            }
            let o = app.remember_record(&input, Some(&v), session.scope.profile, false)?;
            out.push_str(&o.to_json());
        }
        "write_note" => {
            let p = writable(app, &v, req(a, "path")?)?;
            let r = app.write_note(&p, req(a, "content")?, s(a, "expected_hash"), &src)?;
            let _ = write!(
                out,
                "{} {} (hash {}).",
                if r.created { "Created" } else { "Updated" },
                r.path,
                r.hash
            );
        }
        "edit_note" => {
            let p = writable(app, &v, req(a, "path")?)?;
            let r = app.edit_note(
                &p,
                req(a, "old_text")?,
                a.get("new_text").and_then(Value::as_str).unwrap_or(""),
                s(a, "expected_hash"),
                &src,
            )?;
            let _ = write!(out, "Edited {} (hash {}).", r.path, r.hash);
        }
        "append_to_note" => {
            let p = writable(app, &v, req(a, "path")?)?;
            let r = app.append(&p, req(a, "text")?, s(a, "heading"), &src)?;
            let _ = write!(
                out,
                "{} {} (hash {}).",
                if r.created { "Created" } else { "Appended to" },
                r.path,
                r.hash
            );
        }
        "add_task" => {
            let target = match s(a, "path") {
                Some(p) => Some(writable(app, &v, p)?),
                None => {
                    writable_exact(&v, &app.daily_path(None)?)?;
                    None
                }
            };
            let r = app.add_task(req(a, "text")?, s(a, "due"), target.as_deref(), &src)?;
            let _ = write!(out, "Added task to {}.", r.path);
        }
        "complete_task" => {
            let p = writable(app, &v, req(a, "path")?)?;
            let all = app.tasks(
                &TaskFilter {
                    include_done: true,
                    ..Default::default()
                },
                Some(&v),
            )?;
            let mine: Vec<_> = all.into_iter().filter(|t| t.path == p).collect();
            let t = match (a.get("line").and_then(Value::as_u64), s(a, "text")) {
                (Some(l), _) => mine.into_iter().find(|t| t.line as u64 == l),
                (None, Some(q)) => {
                    let q = q.to_lowercase();
                    let m: Vec<_> = mine
                        .into_iter()
                        .filter(|t| t.text.to_lowercase().contains(&q))
                        .collect();
                    if m.len() > 1 {
                        return Err(AppError::BadRequest(format!(
                            "{} tasks match '{q}'; pass line instead",
                            m.len()
                        )));
                    }
                    m.into_iter().next()
                }
                _ => return Err(AppError::BadRequest("pass line or text".into())),
            }
            .ok_or_else(|| AppError::NotFound("no such task in that note".into()))?;
            app.toggle_task(&p, t.line as usize, &t.raw, &src)?;
            let _ = write!(
                out,
                "{} task «{}» in {p}.",
                if t.done { "Reopened" } else { "Completed" },
                t.text
            );
        }
        "move_note" => {
            let from_raw = req(a, "from")?;
            let to_raw = req(a, "to")?;
            let folder = Vault::clean(from_raw)
                .ok()
                .filter(|f| app.vault.abs(f).is_dir());
            if let Some(f) = folder {
                if !v.can_open(&format!("{f}/x.md")) {
                    return Err(hidden(from_raw));
                }
                // Check the destination as rename_folder will normalise it.
                let to = Vault::clean(to_raw).map_err(bad_path)?;
                let prefix = format!("{f}/");
                // Notes and every other file (PDFs, HTML) that would move along.
                let mut inside: Vec<String> = {
                    let idx = app.idx();
                    let notes = idx.list(Some(&f), false, 1_000_000)?;
                    let files = idx.all_file_paths()?;
                    notes.into_iter().map(|m| m.path).chain(files).collect()
                };
                inside.retain(|p| p.starts_with(&prefix));
                // Every moved note must be writable where it is and where it lands.
                let lands_ok = |p: &str| {
                    p.strip_prefix(&prefix)
                        .is_none_or(|rest| v.can_write(&format!("{to}/{rest}")))
                };
                if !v.can_change(&format!("{prefix}x.md"))
                    || !v.can_change(&format!("{to}/x.md"))
                    || inside.iter().any(|p| !v.can_change(p) || !lands_ok(p))
                {
                    return Err(AppError::BadRequest(
                        "this connection may not move that folder".into(),
                    ));
                }
                // Links in notes this connection can't see are kept working too, but how
                // many there are is not its business.
                let (to, moved, _) = app.rename_folder(&f, &to, &src)?;
                let _ = write!(
                    out,
                    "Moved folder {f} → {to} ({moved} files); links to them were updated."
                );
            } else {
                let from = writable(app, &v, from_raw)?;
                if !app.vault.exists(&from) {
                    return Err(hidden(from_raw));
                }
                // rename_note uses the destination as given (no lookup by name),
                // so check exactly that path.
                let to = writable_exact(&v, to_raw)?;
                let (to, _) = app.rename_note(&from, &to, &src)?;
                let _ = write!(out, "Moved {from} → {to}; links to it were updated.");
            }
        }
        "delete_note" => {
            let p = writable(app, &v, req(a, "path")?)?;
            if !app.vault.exists(&p) {
                return Err(hidden(&p));
            }
            app.delete_note(&p, &src)?;
            let _ = write!(
                out,
                "Moved {p} to trash. It can be restored with note_history / restore_revision."
            );
        }
        "restore_revision" => {
            let id = a
                .get("revision_id")
                .and_then(Value::as_i64)
                .ok_or_else(|| AppError::BadRequest("missing argument: revision_id".into()))?;
            let (p, _) = visible_revision(app, &v, id)?;
            // The revision is written back to its own path; no lookup by name.
            writable_exact(&v, &p)?;
            let r = app.restore_revision(id, &src)?;
            let _ = write!(
                out,
                "Restored {} from revision {id} (hash {}).",
                r.path, r.hash
            );
        }
        "read_table" => {
            let p = readable(app, &v, req(a, "path")?)?;
            let (p, hash, all) = app.tables(&p)?;
            if all.is_empty() {
                let _ = write!(out, "{p} has no table (hash {hash}).");
            } else {
                let pick: Vec<&crab_core::tables::Table> = match s(a, "table") {
                    Some(w) => {
                        vec![crab_core::tables::pick(&all, Some(w)).map_err(AppError::BadRequest)?]
                    }
                    None => all.iter().collect(),
                };
                let j: Vec<Value> = pick.iter().map(|t| t.to_json()).collect();
                let _ = write!(
                    out,
                    "{p} (hash {hash})\n{}",
                    serde_json::to_string_pretty(&j).unwrap_or_default()
                );
            }
        }
        "list_comments" => {
            let p = readable(app, &v, req(a, "path")?)?;
            let all = app.list_comments(&p, a["include_resolved"].as_bool().unwrap_or(false))?;
            if all.is_empty() {
                let _ = write!(out, "No open comments on {p}.");
            }
            for c in all.iter().filter(|c| c.parent.is_none()) {
                let _ = writeln!(
                    out,
                    "## Thread {}{} — {} · {}",
                    c.id,
                    if c.resolved.is_some() {
                        " (resolved)"
                    } else {
                        ""
                    },
                    c.author,
                    fmt_time(c.ts)
                );
                if !c.quote.is_empty() {
                    let _ = writeln!(out, "> {}", c.quote.replace('\n', "\n> "));
                }
                let _ = writeln!(out, "{}", c.body);
                for r in all.iter().filter(|r| r.parent == Some(c.id)) {
                    let _ = writeln!(
                        out,
                        "  ↳ #{} {} · {}: {}",
                        r.id,
                        r.author,
                        fmt_time(r.ts),
                        r.body
                    );
                }
                out.push('\n');
            }
        }
        "formatting_guide" => out.push_str(crab_formats::FORMATTING_GUIDE),
        "writing_guide" => out.push_str(crab_formats::WRITING_GUIDE),
        "edit_section" => {
            let p = writable(app, &v, req(a, "path")?)?;
            let w = app.edit_section(
                &p,
                req(a, "heading")?,
                req(a, "action")?,
                s(a, "text").unwrap_or(""),
                s(a, "expected_hash"),
                &src,
            )?;
            let _ = write!(out, "Updated {} (hash {}).", w.path, w.hash);
        }
        "create_table" => {
            let p = writable(app, &v, req(a, "path")?)?;
            let w = app.create_table(
                &p,
                s(a, "id"),
                &a["columns"],
                &a["rows"],
                s(a, "heading"),
                &src,
            )?;
            let _ = write!(out, "Added the table to {} (hash {}).", w.path, w.hash);
        }
        "update_table" => {
            let p = writable(app, &v, req(a, "path")?)?;
            let ops = a["ops"].as_array().cloned().unwrap_or_default();
            let (w, t) = app.update_table(&p, s(a, "table"), &ops, s(a, "expected_hash"), &src)?;
            let _ = write!(
                out,
                "Updated the table in {} (hash {}).\n{}",
                w.path,
                w.hash,
                serde_json::to_string(&t.to_json()).unwrap_or_default()
            );
        }
        "add_comment" => {
            let c = match a["reply_to"].as_i64() {
                Some(id) => {
                    let root = app
                        .idx()
                        .comment(id)?
                        .ok_or_else(|| AppError::NotFound(format!("comment {id} not found")))?;
                    if !v.can_read(&root.path) {
                        return Err(AppError::NotFound(format!("comment {id} not found")));
                    }
                    check_writable(&v, &root.path, &root.path)?;
                    app.add_comment("", Some(id), "", "", "", req(a, "body")?, &src)?
                }
                None => {
                    let p = writable(app, &v, req(a, "path")?)?;
                    app.add_comment(
                        &p,
                        None,
                        s(a, "quote").unwrap_or(""),
                        "",
                        "",
                        req(a, "body")?,
                        &src,
                    )?
                }
            };
            let _ = write!(out, "Comment {} added to {}.", c.id, c.path);
        }
        "resolve_comment" => {
            let id = a["id"]
                .as_i64()
                .ok_or_else(|| AppError::BadRequest("missing argument: id".into()))?;
            let c = app
                .idx()
                .comment(id)?
                .filter(|c| v.can_read(&c.path))
                .ok_or_else(|| AppError::NotFound(format!("comment {id} not found")))?;
            check_writable(&v, &c.path, &c.path)?;
            let on = a["resolved"].as_bool().unwrap_or(true);
            app.resolve_comment(id, on, &src)?;
            let _ = write!(
                out,
                "Thread {} {}.",
                c.parent.unwrap_or(c.id),
                if on { "resolved" } else { "reopened" }
            );
        }
        "suggest_edit" => {
            let p = writable(app, &v, req(a, "path")?)?;
            let sg = app.suggest(
                &p,
                req(a, "old_text")?,
                a["new_text"].as_str().unwrap_or(""),
                s(a, "reason").unwrap_or(""),
                &src,
            )?;
            let _ = write!(
                out,
                "Suggestion {} is waiting for the user's decision in {}.",
                sg.id, sg.path
            );
        }
        "write_artifact" => {
            let asked = req(a, "path")?;
            let mut hp = asked.trim().to_string();
            if !hp.to_lowercase().ends_with(".html") && !hp.to_lowercase().ends_with(".htm") {
                hp.push_str(".html");
            }
            let hp = Vault::clean(&hp).map_err(bad_path)?;
            check_writable(&v, &hp, asked)?;
            let p = app.write_artifact(&hp, req(a, "html")?, &src)?;
            let _ = write!(out, "Saved {p}.");
            if let Some(note) = s(a, "embed_in") {
                let np = writable(app, &v, note)?;
                let size = a["height"]
                    .as_i64()
                    .map(|h| format!("|{}", h.clamp(80, 4000)))
                    .unwrap_or_default();
                let w = app.append(&np, &format!("![[{p}{size}]]"), None, &src)?;
                let _ = write!(out, " Embedded in {} (hash {}).", w.path, w.hash);
            } else {
                let _ = write!(out, " Embed it in a note with ![[{p}]].");
            }
        }
        other => return Err(AppError::BadRequest(format!("unknown tool: {other}"))),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Settings;
    use crate::scope::Profile;

    /// Clients connected to v0.4 keep working: every tool they know still
    /// exists, with the same name, input schema and hints. New tools may be added.
    #[test]
    fn v04_tools_unchanged() {
        let old: Vec<Value> =
            serde_json::from_str(include_str!("../../../tests/fixtures/mcp_tools_v0.4.json"))
                .unwrap();
        let now = tool_defs(false);
        assert_eq!(old.len(), 21);
        for t in &old {
            let cur = now
                .iter()
                .find(|c| c["name"] == t["name"])
                .unwrap_or_else(|| panic!("tool {} removed", t["name"]));
            // New optional inputs may be added; every old one keeps its schema and
            // nothing new becomes required.
            let (old_s, new_s) = (&t["inputSchema"], &cur["inputSchema"]);
            assert_eq!(
                new_s["required"], old_s["required"],
                "{} required",
                t["name"]
            );
            assert_eq!(new_s["additionalProperties"], old_s["additionalProperties"]);
            for (k, v) in old_s["properties"].as_object().unwrap() {
                assert_eq!(&new_s["properties"][k], v, "{} input {k}", t["name"]);
            }
            assert_eq!(cur["annotations"], t["annotations"], "{} hints", t["name"]);
        }
    }

    fn setup(read_only: bool) -> (tempfile::TempDir, App, Session) {
        let d = tempfile::tempdir().unwrap();
        let app = App::open(d.path(), None, Settings::default()).unwrap();
        app.write_note("MEMORY.md", "# Memory\n", None, "seed")
            .unwrap();
        app.write_note(
            "Memory/Inbox.md",
            "---\ntags: [memory]\n---\n# Inbox\n",
            None,
            "seed",
        )
        .unwrap();
        (
            d,
            app,
            Session::new(Scope::full("default", read_only, false), false),
        )
    }

    fn call(app: &App, s: &mut Session, name: &str, args: Value) -> (String, bool) {
        let r = handle(app, s, json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}})).unwrap();
        let res = &r["result"];
        (
            res["content"][0]["text"].as_str().unwrap().to_string(),
            res["isError"].as_bool().unwrap(),
        )
    }

    #[test]
    fn docs_tools() {
        let (_d, app, mut s) = setup(false);
        let (t, e) = call(
            &app,
            &mut s,
            "create_table",
            json!({"path":"Shorts","id":"videos","columns":[{"name":"Video"},{"name":"Durum","type":"select","options":["Fikir","Yayında"]},{"name":"Bitti","type":"checkbox"}],"rows":[{"Video":"SCP-173","Durum":"Fikir"}],"heading":"Videolar"}),
        );
        assert!(!e, "{t}");
        let (t, e) = call(
            &app,
            &mut s,
            "update_table",
            json!({"path":"Shorts","table":"videos","ops":[{"op":"set","row":"SCP-173","values":{"Durum":"Yayında","Bitti":true}},{"op":"add_row","values":{"Video":"SCP-096"}}]}),
        );
        assert!(!e, "{t}");
        let (t, _) = call(&app, &mut s, "read_table", json!({"path":"Shorts"}));
        assert!(
            t.contains("\"Bitti\": true") && t.contains("SCP-096"),
            "{t}"
        );
        let (t, e) = call(
            &app,
            &mut s,
            "edit_section",
            json!({"path":"Shorts","heading":"Videolar","action":"prepend","text":"Liste:"}),
        );
        assert!(!e, "{t}");
        let (t, e) = call(
            &app,
            &mut s,
            "add_comment",
            json!({"path":"Shorts","quote":"Liste:","body":"Bu başlık iyi mi?"}),
        );
        assert!(!e, "{t}");
        let (t, _) = call(&app, &mut s, "list_comments", json!({"path":"Shorts"}));
        assert!(
            t.contains("> Liste:") && t.contains("Bu başlık iyi mi?"),
            "{t}"
        );
        let (t, e) = call(
            &app,
            &mut s,
            "suggest_edit",
            json!({"path":"Shorts","old_text":"Liste:","new_text":"Videolar listesi:","reason":"daha açık"}),
        );
        assert!(!e, "{t}");
        assert_eq!(app.list_suggestions(None, true).unwrap().len(), 1);
        let (t, e) = call(
            &app,
            &mut s,
            "write_artifact",
            json!({"path":"Designs/Kart","html":"<h1>Kart</h1>","embed_in":"Shorts","height":500}),
        );
        assert!(!e, "{t}");
        assert!(
            app.vault
                .read("Shorts.md")
                .unwrap()
                .contains("![[Designs/Kart.html|500]]")
        );
        let (t, _) = call(&app, &mut s, "formatting_guide", json!({}));
        assert!(t.contains("```chart"));
        let (t, _) = call(&app, &mut s, "writing_guide", json!({}));
        assert!(t.contains("suggest_edit") && t.contains("update_table"));
        // Hidden notes stay hidden from the new tools too.
        app.write_note(
            "Gizli.md",
            "---\nai: false\n---\n| a |\n|---|\n| 1 |\n",
            None,
            "web",
        )
        .unwrap();
        let (t, e) = call(&app, &mut s, "read_table", json!({"path":"Gizli"}));
        assert!(e && t.contains("no note matches"), "{t}");
        let (_, e) = call(
            &app,
            &mut s,
            "add_comment",
            json!({"path":"Gizli","body":"x"}),
        );
        assert!(e);
        // Read-only connections get the read tools only.
        let (_d2, app2, mut ro) = setup(true);
        let r = handle(&app2, &mut ro, json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"create_table","arguments":{"path":"X","columns":["a"]}}})).unwrap();
        assert_eq!(r["error"]["code"], -32602);
        let names: Vec<&str> = tool_defs(true)
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(
            names.contains(&"read_table")
                && names.contains(&"writing_guide")
                && !names.contains(&"update_table")
        );
    }

    #[test]
    fn initialize_and_list() {
        let (_d, app, mut s) = setup(false);
        let r = handle(&app, &mut s, json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"Claude Code"}}})).unwrap();
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(s.client, "claude-code");
        assert_eq!(s.source(), "mcp:claude-code");
        assert!(
            handle(
                &app,
                &mut s,
                json!({"jsonrpc":"2.0","method":"notifications/initialized"})
            )
            .is_none()
        );
        let r = handle(
            &app,
            &mut s,
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        )
        .unwrap();
        assert_eq!(r["result"]["tools"].as_array().unwrap().len(), 32);
        let r = handle(
            &app,
            &mut s,
            json!({"jsonrpc":"2.0","id":3,"method":"nope"}),
        )
        .unwrap();
        assert_eq!(r["error"]["code"], -32601);
    }

    fn limited(folders: &[&str]) -> Session {
        let mut sc = Scope::full("dar", false, false);
        sc.folders = folders.iter().map(|f| f.to_string()).collect();
        Session::new(sc, true)
    }

    #[test]
    fn blank_archive_does_not_skip_the_folder_check() {
        let (_d, app, _) = setup(false);
        let mut s = limited(&["Sosyal"]);
        for extra in [json!({"topic": "Sızan"}), json!({"person": "Ali"})] {
            let mut a = json!({"fact": "x y z", "archive": " "});
            a.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            let (t, e) = call(&app, &mut s, "remember", a);
            assert!(e, "{t}");
        }
        assert!(!app.vault.exists("Memory/Sızan.md"));
        assert!(!app.vault.exists("Memory/People/Ali.md"));
        // The write itself refuses too, and never makes a dotfile.
        let mut full = Session::new(Scope::full("tam", false, false), true);
        let (t, e) = call(
            &app,
            &mut full,
            "remember",
            json!({"fact": "x y z", "topic": ".."}),
        );
        assert!(e, "{t}");
        assert!(!app.vault.root().join("Memory/.md").exists());
    }

    #[test]
    fn a_lookalike_journal_does_not_open_the_real_one() {
        let (_d, app, _) = setup(false);
        let mut s = limited(&["Work"]);
        let daily = app.daily_path(None).unwrap();
        app.write_note(&format!("Work/{daily}"), "# x\n", None, "seed")
            .unwrap();
        let (t, e) = call(&app, &mut s, "daily_note", json!({"append": "sızıntı"}));
        assert!(e, "{t}");
        let (t, e) = call(&app, &mut s, "add_task", json!({"text": "sızıntı"}));
        assert!(e, "{t}");
        assert!(!app.vault.exists(&daily));
    }

    #[test]
    fn writes_reach_only_the_note_that_was_checked() {
        let (_d, app, _) = setup(false);
        app.write_note("Gizli/A/b.md", "sır\n", None, "seed")
            .unwrap();
        let mut s = limited(&["A"]);
        let (t, _) = call(
            &app,
            &mut s,
            "append_to_note",
            json!({"path": "A/./b", "text": "dokundum"}),
        );
        assert_eq!(app.vault.read("Gizli/A/b.md").unwrap(), "sır\n", "{t}");
    }

    #[test]
    fn refusals_do_not_tell_what_exists() {
        let (_d, app, _) = setup(false);
        app.write_note("Özel/var.md", "x", None, "seed").unwrap();
        app.write_note("Başka/var2.md", "x", None, "seed").unwrap();
        app.set_ai_ignore("Özel/\n").unwrap();
        let mut full = Session::new(Scope::full("tam", false, false), true);
        let mut dar = limited(&["Work"]);
        for (wide, a, b) in [
            (true, "Özel/var.md", "Özel/yok.md"),
            (false, "Başka/var2.md", "Başka/yok2.md"),
            (false, "var2", "yok2"),
        ] {
            let s = if wide { &mut full } else { &mut dar };
            let mut ask = |p: &str| {
                let (t, e) = call(&app, s, "append_to_note", json!({"path": p, "text": "t"}));
                assert!(e, "{t}");
                t.replace(p, "P")
            };
            assert_eq!(ask(a), ask(b));
        }
    }

    #[cfg(unix)]
    #[test]
    fn fresh_flags_and_symlinks_are_respected() {
        let (_d, app, mut s) = setup(false);
        app.write_note("Gizli/n.md", "sır", None, "seed").unwrap();
        app.write_note("Yeni.md", "açık", None, "seed").unwrap();
        app.set_ai_ignore("Gizli/\n").unwrap();
        std::os::unix::fs::symlink(
            app.vault.root().join("Gizli"),
            app.vault.root().join("Açık"),
        )
        .unwrap();
        // Marked private on disk; the index has not seen it.
        std::fs::write(app.vault.root().join("Yeni.md"), "---\nai: false\n---\nsır").unwrap();
        for p in ["Açık/n.md", "Yeni.md"] {
            let (t, e) = call(&app, &mut s, "read_note", json!({"path": p}));
            assert!(e && !t.contains("sır"), "{t}");
            let (t, e) = call(
                &app,
                &mut s,
                "write_note",
                json!({"path": p, "content": "ezildi"}),
            );
            assert!(e, "{t}");
        }
        assert_eq!(app.vault.read("Gizli/n.md").unwrap(), "sır");
    }

    #[test]
    fn folder_moves_check_every_file() {
        let (_d, app, mut s) = setup(false);
        app.write_note("K/a.md", "x", None, "seed").unwrap();
        app.vault.write("K/gizli.pdf", b"pdf").unwrap();
        app.full_sync().unwrap();
        app.set_ai_ignore("*.pdf\n").unwrap();
        let (t, e) = call(&app, &mut s, "move_note", json!({"from": "K", "to": "L"}));
        assert!(e, "{t}");
        assert!(app.vault.exists("K/gizli.pdf"));
    }

    #[test]
    fn memory_roundtrip() {
        let (_d, app, mut s) = setup(false);
        s.client = "gemini-cli".into();
        let (t, e) = call(&app, &mut s, "memory_overview", json!({}));
        assert!(
            !e && t.contains("\"guide\":\"MEMORY.md\"") && t.contains("\"Inbox\""),
            "{t}"
        );
        let (t, e) = call(&app, &mut s, "memory_overview", json!({"compact": false}));
        assert!(
            !e && t.contains("MEMORY.md") && t.contains("Memory/Inbox.md"),
            "{t}"
        );
        let (t, e) = call(
            &app,
            &mut s,
            "remember",
            json!({"fact":"Sunucusu Oracle Cloud'da","topic":"Sunucular","tags":["infra"]}),
        );
        assert!(!e, "{t}");
        let (t, _) = call(&app, &mut s, "search_notes", json!({"query":"oracle"}));
        assert!(t.contains("Memory/Sunucular.md"), "{t}");
        let (t, e) = call(
            &app,
            &mut s,
            "edit_note",
            json!({"path":"Sunucular","old_text":"Oracle","new_text":"OCI"}),
        );
        assert!(!e, "{t}");
        let (t, _) = call(
            &app,
            &mut s,
            "note_history",
            json!({"path":"Memory/Sunucular.md"}),
        );
        assert!(t.contains("replaced by mcp:gemini-cli"), "{t}");
        let (t, e) = call(
            &app,
            &mut s,
            "daily_note",
            json!({"append":"MindCrab kuruldu"}),
        );
        assert!(!e, "{t}");
        let (t, _) = call(&app, &mut s, "daily_note", json!({}));
        assert!(t.contains("MindCrab kuruldu"), "{t}");
        let (t, e) = call(
            &app,
            &mut s,
            "daily_note",
            json!({"period":"week","append":"hafta"}),
        );
        assert!(!e && t.contains("-W"), "{t}");
        let (t, e) = call(
            &app,
            &mut s,
            "write_note",
            json!({"path":"x","content":"y","expected_hash":"bogus"}),
        );
        assert!(e && t.contains("changed by someone else"), "{t}");
    }

    #[test]
    fn hidden_notes_are_invisible() {
        let (_d, app, mut s) = setup(false);
        app.write_note("Sağlık/Tahlil.md", "kan değerleri gizli", None, "web")
            .unwrap();
        app.write_note(
            "Günlük.md",
            "---\nai: false\n---\nözel düşünceler [[Açık]]",
            None,
            "web",
        )
        .unwrap();
        app.write_note("Açık.md", "herkese açık", None, "web")
            .unwrap();
        app.set_ai_ignore("Sağlık/\n").unwrap();
        for (tool, args) in [
            ("read_note", json!({"path":"Sağlık/Tahlil.md"})),
            ("read_note", json!({"path":"Günlük"})),
            ("write_note", json!({"path":"Günlük.md","content":"x"})),
            ("delete_note", json!({"path":"Sağlık/Tahlil.md"})),
            ("note_history", json!({"path":"Günlük.md"})),
        ] {
            let (t, e) = call(&app, &mut s, tool, args.clone());
            assert!(e && t.contains("no note matches"), "{tool} {args}: {t}");
        }
        let (t, _) = call(&app, &mut s, "search_notes", json!({"query":"gizli"}));
        assert!(!t.contains("Tahlil"), "{t}");
        let (t, _) = call(&app, &mut s, "search_notes", json!({"query":"özel"}));
        assert!(!t.contains("Günlük"), "{t}");
        let (t, _) = call(&app, &mut s, "get_links", json!({"path":"Açık"}));
        assert!(!t.contains("Günlük"), "{t}");
        let (t, _) = call(&app, &mut s, "list_notes", json!({}));
        assert!(!t.contains("Sağlık") && !t.contains("Günlük"), "{t}");
        let (t, e) = call(
            &app,
            &mut s,
            "write_note",
            json!({"path":"Sağlık/Yeni.md","content":"x"}),
        );
        assert!(e, "{t}");
    }

    #[test]
    fn a_device_connection_files_hidden_notes_in_its_folder_only() {
        let (_d, app, mut ai) = setup(false);
        app.set_ai_ignore("Özel/\n").unwrap();
        let make = |folders: &[String]| {
            app.create_connection("saat", false, true, Profile::Manual, folders)
        };
        assert!(make(&[]).is_err(), "never for the whole vault");
        let (_, token) = make(&["Ölçüm".into()]).unwrap();
        let scope = app.idx().connection_scope(&token).unwrap().unwrap();
        let mut device = Session::new(scope, true);
        let note = json!({"path":"Ölçüm/2026.md","content":"---\nai: false\n---\nölçülen"});
        for _ in 0..2 {
            let (t, e) = call(&app, &mut device, "write_note", note.clone());
            assert!(!e, "{t}");
        }
        let read = json!({"path":"Ölçüm/2026.md"});
        let (t, e) = call(&app, &mut device, "read_note", read.clone());
        assert!(!e && t.contains("ölçülen"), "{t}");
        let elsewhere = json!({"path":"Özel/x.md","content":"x"});
        assert!(call(&app, &mut device, "write_note", elsewhere).1);
        assert!(call(&app, &mut ai, "read_note", read).1);
        let (t, _) = call(&app, &mut ai, "search_notes", json!({"query":"ölçülen"}));
        assert!(!t.contains("2026"), "{t}");
    }

    #[test]
    fn scoped_connection() {
        let (_d, app, _) = setup(false);
        app.write_note("Projeler/MindCrab.md", "# MindCrab", None, "web")
            .unwrap();
        let scope = Scope {
            name: "gemini".into(),
            read_only: false,
            hidden: false,
            review: true,
            auto_capture: false,
            profile: Profile::Review,
            folders: vec!["Projeler".into(), "Memory".into()],
        };
        let mut s = Session::new(scope, true);
        let (t, _) = call(&app, &mut s, "list_notes", json!({}));
        assert!(
            t.contains("Projeler/MindCrab.md") && !t.contains("Welcome"),
            "{t}"
        );
        let (t, e) = call(&app, &mut s, "read_note", json!({"path":"Welcome"}));
        assert!(e, "{t}");
        let (t, e) = call(
            &app,
            &mut s,
            "write_note",
            json!({"path":"Başka.md","content":"x"}),
        );
        assert!(e && t.contains("may not change"), "{t}");
        let (t, e) = call(
            &app,
            &mut s,
            "append_to_note",
            json!({"path":"Projeler/MindCrab.md","text":"ek"}),
        );
        assert!(!e, "{t}");
        let (t, _) = call(&app, &mut s, "remember", json!({"fact":"Kediyi sever"}));
        assert_eq!(t, r#"{"ok":true,"queued":true}"#);
        assert_eq!(app.pending_facts().unwrap()[0].source, "mcp:gemini");
        let hist = app.activity(true, None, 5).unwrap();
        assert_eq!(hist[0].source, "mcp:gemini");
    }

    #[test]
    fn tasks_and_queries() {
        let (_d, app, mut s) = setup(false);
        let (t, e) = call(
            &app,
            &mut s,
            "add_task",
            json!({"text":"Faturayı öde","due":"2026-12-01"}),
        );
        assert!(!e, "{t}");
        let (t, _) = call(&app, &mut s, "list_tasks", json!({}));
        assert!(t.contains("Faturayı öde 📅 2026-12-01"), "{t}");
        let path = t
            .split(" — ")
            .nth(1)
            .unwrap()
            .split(':')
            .next()
            .unwrap()
            .to_string();
        let (t, e) = call(
            &app,
            &mut s,
            "complete_task",
            json!({"path": path, "text":"fatura"}),
        );
        assert!(!e && t.contains("Completed"), "{t}");
        let (t, _) = call(&app, &mut s, "list_tasks", json!({"status":"done"}));
        assert!(t.contains("[x]"), "{t}");
        app.write_note(
            "Kitap/1984.md",
            "---\nyazar: Orwell\npuan: 5\n---\n",
            None,
            "web",
        )
        .unwrap();
        let (t, _) = call(
            &app,
            &mut s,
            "query_notes",
            json!({"from":"Kitap","where":["puan >= 4"],"columns":["title","yazar"]}),
        );
        assert!(t.contains("| Kitap/1984.md | 1984 | Orwell |"), "{t}");
        let (t, _) = call(&app, &mut s, "memory_review", json!({}));
        assert!(t.contains("facts in the memory folder"), "{t}");
    }

    #[test]
    fn move_note_stays_in_scope() {
        let (_d, app, _) = setup(false);
        app.write_note("Projeler/A.md", "a", None, "web").unwrap();
        app.write_note("Projeler/Hedef.md", "h", None, "web")
            .unwrap();
        let scope = Scope {
            name: "g".into(),
            read_only: false,
            hidden: false,
            review: false,
            auto_capture: false,
            profile: Profile::Manual,
            folders: vec!["Projeler".into()],
        };
        let mut s = Session::new(scope, true);
        // "Hedef" resolves to Projeler/Hedef.md by name, but the move itself
        // would use Hedef.md at the vault root.
        for to in ["Hedef", "Kök.md", "Başka\\A.md", " /Başka/A "] {
            let (t, e) = call(
                &app,
                &mut s,
                "move_note",
                json!({"from":"Projeler/A.md","to":to}),
            );
            assert!(e && t.contains("may not change"), "{to}: {t}");
        }
        assert!(app.vault.exists("Projeler/A.md"));
        assert!(!app.vault.exists("Hedef.md") && !app.vault.exists("Başka/A.md"));
        let (t, e) = call(
            &app,
            &mut s,
            "move_note",
            json!({"from":"A","to":"Projeler\\Alt\\B"}),
        );
        assert!(!e, "{t}");
        assert!(app.vault.exists("Projeler/Alt/B.md"));
    }

    #[test]
    fn folder_move_checks_normalised_target() {
        let (_d, app, mut s) = setup(false);
        app.write_note("Taşı/n.md", "x", None, "web").unwrap();
        app.write_note("Gizli/var.md", "y", None, "web").unwrap();
        app.set_ai_ignore("Gizli/\n").unwrap();
        for to in ["Gizli\\alt", "Gizli/alt", "/Gizli/alt/", " gizli\\alt "] {
            let (t, e) = call(&app, &mut s, "move_note", json!({"from":"Taşı","to":to}));
            assert!(e && t.contains("may not move"), "{to}: {t}");
        }
        assert!(app.vault.exists("Taşı/n.md"));
        assert!(!app.vault.abs("Gizli/alt").exists());
        // A hidden folder looks missing as a source.
        let (t, e) = call(
            &app,
            &mut s,
            "move_note",
            json!({"from":"Gizli","to":"Açık"}),
        );
        assert!(e && t.contains("no note matches"), "{t}");
        assert!(app.vault.exists("Gizli/var.md"));
        let (t, e) = call(
            &app,
            &mut s,
            "move_note",
            json!({"from":"Taşı","to":"Yeni\\Yer"}),
        );
        assert!(!e, "{t}");
        assert!(app.vault.exists("Yeni/Yer/n.md"));
    }

    #[test]
    fn private_history_stays_hidden() {
        let (_d, app, mut s) = setup(false);
        // Made private, then deleted.
        app.write_note("Sır.md", "ilk sürüm: hassas", None, "t")
            .unwrap();
        app.write_note("Sır.md", "---\nai: false\n---\nhassas", None, "t")
            .unwrap();
        app.delete_note("Sır.md", "web").unwrap();
        // Private once (flag with an inline comment), public again now.
        app.write_note(
            "Dönen.md",
            "---\nai: \"false # gizli\"\n---\neski sır",
            None,
            "t",
        )
        .unwrap();
        app.write_note("Dönen.md", "artık açık", None, "t").unwrap();
        // Deleted, in a folder that is ignored now.
        app.write_note("Özel/n.md", "özel", None, "t").unwrap();
        app.delete_note("Özel/n.md", "web").unwrap();
        app.set_ai_ignore("Özel/\n").unwrap();

        let ids: Vec<i64> = ["Sır.md", "Dönen.md", "Özel/n.md"]
            .iter()
            .flat_map(|p| app.idx().revisions(p).unwrap())
            .map(|r| r.id)
            .collect();
        assert_eq!(ids.len(), 4);
        for id in &ids {
            for tool in ["note_history", "restore_revision"] {
                let (t, e) = call(&app, &mut s, tool, json!({"revision_id": id}));
                assert!(e && t.contains("not found"), "{tool} {id}: {t}");
            }
        }
        assert!(!app.vault.exists("Sır.md") && !app.vault.exists("Özel/n.md"));
        assert_eq!(app.read_note("Dönen.md").unwrap().content, "artık açık");
        for p in ["Sır.md", "Sır", "Dönen.md"] {
            let (t, e) = call(&app, &mut s, "note_history", json!({"path": p}));
            assert!(!e && t.contains("No earlier versions"), "{p}: {t}");
        }
        let (t, e) = call(&app, &mut s, "note_history", json!({"path":"Özel/n.md"}));
        assert!(e && t.contains("no note matches"), "{t}");

        // An ordinary deleted note can still be found and brought back.
        app.write_note("Silinen.md", "geri gelecek", None, "t")
            .unwrap();
        let (t, e) = call(&app, &mut s, "delete_note", json!({"path":"Silinen.md"}));
        assert!(!e, "{t}");
        let (t, e) = call(&app, &mut s, "note_history", json!({"path":"Silinen.md"}));
        assert!(!e && t.contains("revision_id"), "{t}");
        let id = app.idx().revisions("Silinen.md").unwrap()[0].id;
        let (t, e) = call(&app, &mut s, "note_history", json!({"revision_id": id}));
        assert!(!e && t.contains("geri gelecek"), "{t}");
        let (t, e) = call(&app, &mut s, "restore_revision", json!({"revision_id": id}));
        assert!(!e, "{t}");
        assert_eq!(app.read_note("Silinen.md").unwrap().content, "geri gelecek");
    }

    #[test]
    fn remember_checks_the_real_topic_note() {
        let (_d, app, mut s) = setup(false);
        app.set_ai_ignore("Memory/Gizli-*\n").unwrap();
        // `/` becomes `-`, so this would land in the ignored Memory/Gizli-Konu.md.
        let (t, e) = call(
            &app,
            &mut s,
            "remember",
            json!({"fact":"x","topic":"Gizli/Konu"}),
        );
        assert!(e, "{t}");
        assert!(!app.vault.exists("Memory/Gizli-Konu.md"));
        let (t, e) = call(
            &app,
            &mut s,
            "remember",
            json!({"fact":"y","topic":"..Açık"}),
        );
        assert!(!e && t.starts_with(r#"{"id":"m"#), "{t}");
        assert!(
            app.vault
                .read("Memory/Açık.md")
                .unwrap()
                .contains("- y — _")
        );
        let (t, e) = call(&app, &mut s, "remember", json!({"fact":"z","topic":"   "}));
        assert!(!e, "{t}");
        assert!(
            app.vault
                .read("Memory/Inbox.md")
                .unwrap()
                .contains("- z — _")
        );
    }

    #[test]
    fn batch_limits() {
        let (_d, app, mut s) = setup(false);
        let ping = |id: usize| json!({"jsonrpc":"2.0","id":id,"method":"ping"});
        let r = handle(
            &app,
            &mut s,
            Value::Array((0..MAX_BATCH).map(ping).collect()),
        )
        .unwrap();
        assert_eq!(r.as_array().unwrap().len(), MAX_BATCH);
        let r = handle(
            &app,
            &mut s,
            Value::Array((0..=MAX_BATCH).map(ping).collect()),
        )
        .unwrap();
        assert_eq!(r["error"]["code"], -32600);
        assert!(r["id"].is_null());
        let r = handle(&app, &mut s, json!([])).unwrap();
        assert_eq!(r["error"]["code"], -32600);
        let r = handle(&app, &mut s, json!([[ping(1)], ping(2)])).unwrap();
        assert_eq!(r[0]["error"]["code"], -32600);
        assert_eq!(r[1]["id"], 2);
        assert!(
            handle(
                &app,
                &mut s,
                json!([{"jsonrpc":"2.0","method":"notifications/initialized"}])
            )
            .is_none()
        );
    }

    #[test]
    fn list_notes_pages_past_hidden_notes() {
        let (_d, app, mut s) = setup(false);
        for i in 0..80 {
            app.write_note(&format!("A/{i:02}.md"), "gizli", None, "t")
                .unwrap();
        }
        app.write_note("B/x.md", "x", None, "t").unwrap();
        app.write_note("B/y.md", "y", None, "t").unwrap();
        app.set_ai_ignore("A/\n").unwrap();
        let (t, e) = call(&app, &mut s, "list_notes", json!({"limit": 2}));
        assert!(!e, "{t}");
        assert_eq!(t.lines().count(), 2, "{t}");
        assert!(!t.contains("A/"), "{t}");
        let (t, _) = call(&app, &mut s, "list_notes", json!({"folder":"B","limit": 5}));
        assert!(t.contains("B/x.md") && t.contains("B/y.md"), "{t}");
    }

    #[test]
    fn read_only_hides_writes() {
        let (_d, app, mut s) = setup(true);
        let r = handle(
            &app,
            &mut s,
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        )
        .unwrap();
        let names: Vec<_> = r["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        assert!(!names.contains(&"write_note".to_string()));
        let r = handle(&app, &mut s, json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"write_note","arguments":{"path":"a","content":"b"}}})).unwrap();
        assert_eq!(r["error"]["code"], -32602);
        let (_, e) = call(&app, &mut s, "daily_note", json!({"append":"x"}));
        assert!(e);
    }

    // ------------------------------------------------------------ memory records

    fn rem(app: &App, s: &mut Session, args: Value) -> Value {
        let (t, e) = call(app, s, "remember", args);
        assert!(!e, "{t}");
        serde_json::from_str(&t).unwrap()
    }

    fn ov(app: &App, s: &mut Session, args: Value) -> String {
        let (t, e) = call(app, s, "memory_overview", args);
        assert!(!e, "{t}");
        t
    }

    fn rev_of(t: &str) -> String {
        if let Ok(v) = serde_json::from_str::<Value>(t) {
            return v["rev"].as_str().unwrap().to_string();
        }
        t.lines()
            .next()
            .unwrap()
            .strip_prefix("rev ")
            .unwrap()
            .split(' ')
            .next()
            .unwrap()
            .to_string()
    }

    #[test]
    fn remember_returns_compact_json_and_prevents_duplicates() {
        let (_d, app, mut s) = setup(false);
        let r = rem(
            &app,
            &mut s,
            json!({"topic":"mindcrab","fact":"Backend geliştirmeleri Rust ile yapılacak.","kind":"decision"}),
        );
        assert_eq!(r["ok"], true);
        let id = r["id"].as_str().unwrap().to_string();
        let (t, _) = call(
            &app,
            &mut s,
            "remember",
            json!({"topic":"başka","fact":"backend gelistirmeleri RUST ile yapilacak"}),
        );
        assert_eq!(t, format!(r#"{{"dup":true,"id":"{id}","ok":true}}"#));
        let c = app.vault.read("Memory/mindcrab.md").unwrap();
        assert_eq!(c.matches("Rust ile").count(), 1, "{c}");
        assert!(c.contains("· decision_ ^m"), "{c}");
        assert!(!app.vault.exists("Memory/başka.md"));
    }

    #[test]
    fn superseding_keeps_history() {
        let (_d, app, mut s) = setup(false);
        let a = rem(
            &app,
            &mut s,
            json!({"topic":"Linux","fact":"Ubuntu kullanıyor","kind":"preference","key":"operating system"}),
        );
        let b = rem(
            &app,
            &mut s,
            json!({"topic":"Linux","fact":"Arch Linux kullanıyor","kind":"preference","key":"operating_system"}),
        );
        assert_eq!(b["replaced"], a["id"]);
        let c = app.vault.read("Memory/Linux.md").unwrap();
        let (active, hist) = c.split_once("## History").expect(&c);
        assert!(
            active.contains("Arch Linux") && !active.contains("Ubuntu"),
            "{c}"
        );
        assert!(
            hist.contains("Ubuntu")
                && hist.contains(&format!("superseded by ^{}", b["id"].as_str().unwrap())),
            "{c}"
        );
        let t = ov(&app, &mut s, json!({"topic":"Linux"}));
        assert!(t.contains("Arch") && !t.contains("Ubuntu"), "{t}");
        let t = ov(&app, &mut s, json!({"topic":"Linux","history":true}));
        assert!(t.contains("Ubuntu") && t.contains("(superseded)"), "{t}");
        // An explicit id replaces too; an unknown one is an error, not a silent add.
        let c2 = rem(
            &app,
            &mut s,
            json!({"topic":"Linux","fact":"CachyOS kullanıyor","kind":"preference","supersedes":b["id"]}),
        );
        assert_eq!(c2["replaced"], b["id"]);
        let (t, e) = call(
            &app,
            &mut s,
            "remember",
            json!({"topic":"Linux","fact":"x y z","supersedes":"m000000"}),
        );
        assert!(e && t.contains("no active memory"), "{t}");
        // Records under History are not offered for review cleanup.
        let r = app.memory_review(None).unwrap();
        assert_eq!(r["facts"], 1, "{r}");
    }

    #[test]
    fn index_is_small_and_delta_reads_only_changes() {
        let (_d, app, mut s) = setup(false);
        let t = ov(&app, &mut s, json!({}));
        assert!(crate::memory::est_tokens(&t) <= 100, "{t}");
        let first = rem(
            &app,
            &mut s,
            json!({"project":"mindcrab","fact":"Rust ile yazılıyor","kind":"decision"}),
        );
        let t = ov(&app, &mut s, json!({"project":"mindcrab"}));
        assert!(t.contains("Rust ile"), "{t}");
        let rev = rev_of(&t);
        // Nothing changed.
        assert_eq!(
            ov(&app, &mut s, json!({"project":"mindcrab","since":rev})),
            "{}"
        );
        // Something new: only that comes back.
        let second = rem(
            &app,
            &mut s,
            json!({"project":"mindcrab","fact":"SQLite indeks kullanılıyor"}),
        );
        let t = ov(&app, &mut s, json!({"project":"mindcrab","since":rev}));
        assert!(t.contains("SQLite") && !t.contains("Rust ile"), "{t}");
        assert!(
            t.contains(&format!("+^{}", second["id"].as_str().unwrap())),
            "{t}"
        );
        let rev2 = rev_of(&t);
        assert_eq!(
            ov(&app, &mut s, json!({"project":"mindcrab","since":rev2})),
            "{}"
        );
        // A line removed by hand shows up as removed.
        let c = app.vault.read("Memory/mindcrab.md").unwrap();
        let kept: Vec<&str> = c.lines().filter(|l| !l.contains("Rust ile")).collect();
        app.write_note("Memory/mindcrab.md", &kept.join("\n"), None, "web")
            .unwrap();
        let t = ov(&app, &mut s, json!({"project":"mindcrab","since":rev2}));
        assert_eq!(
            t.lines().nth(1),
            Some(format!("-^{} removed", first["id"].as_str().unwrap()).as_str()),
            "{t}"
        );
        // A cursor taken for another project, a garbled one, or one from the future: full read.
        for bad in [rev2.clone(), "abc".into(), "999999-0000".into()] {
            let t = ov(&app, &mut s, json!({"project":"other","since":bad}));
            assert_ne!(t, "{}");
        }
        // The index answers {} when nothing visible changed since its rev.
        let t = ov(&app, &mut s, json!({}));
        assert_eq!(ov(&app, &mut s, json!({"since": rev_of(&t)})), "{}");
    }

    #[test]
    fn retrieval_respects_budget_and_limit() {
        let (_d, app, mut s) = setup(false);
        for i in 0..40 {
            app.remember(
                &format!("Sunucu {i} için uzun bir açıklama satırı, Docker ve Caddy ayarlarıyla birlikte not edildi"),
                Some("Sunucular"),
                &[],
                "mcp:t",
            )
            .unwrap();
        }
        let t = ov(&app, &mut s, json!({"topic":"Sunucular"}));
        assert_eq!(t.lines().filter(|l| l.starts_with('^')).count(), 5, "{t}");
        assert!(crate::memory::est_tokens(&t) <= 400, "{t}");
        let t = ov(
            &app,
            &mut s,
            json!({"topic":"Sunucular","budget":100,"limit":50}),
        );
        assert!(
            crate::memory::est_tokens(&t) <= 110,
            "{} {t}",
            crate::memory::est_tokens(&t)
        );
        assert!(t.contains("more"), "{t}");
        let t = ov(
            &app,
            &mut s,
            json!({"topic":"Sunucular","budget":4000,"limit":50}),
        );
        assert_eq!(t.lines().filter(|l| l.starts_with('^')).count(), 40);
    }

    #[test]
    fn project_isolation_and_ranking() {
        let (_d, app, mut s) = setup(false);
        rem(
            &app,
            &mut s,
            json!({"project":"mindcrab","fact":"MCP araç sayısı artırılmayacak","kind":"rule"}),
        );
        rem(
            &app,
            &mut s,
            json!({"project":"islandcrab","fact":"Android tarafı Kotlin değil Rust","kind":"decision"}),
        );
        rem(
            &app,
            &mut s,
            json!({"topic":"Tercihler","fact":"Cevaplar kısa olsun","kind":"preference"}),
        );
        rem(
            &app,
            &mut s,
            json!({"topic":"Tercihler","fact":"Kahveyi şekersiz içer","kind":"fact"}),
        );
        let t = ov(&app, &mut s, json!({"project":"mindcrab"}));
        assert!(t.contains("MCP araç"), "{t}");
        assert!(!t.contains("Kotlin"), "another project leaked: {t}");
        // The user's standing preference comes along, an unrelated fact does not.
        assert!(t.contains("kısa olsun") && !t.contains("Kahve"), "{t}");
        // Project records rank above global ones.
        let lines: Vec<&str> = t.lines().filter(|l| l.starts_with('^')).collect();
        assert!(lines[0].contains("MCP araç"), "{t}");
        // A query keeps only related records, across languages and suffixes.
        let t = ov(&app, &mut s, json!({"query":"kahveyi nasıl içiyor"}));
        assert!(t.contains("şekersiz") && !t.contains("MCP"), "{t}");
        let t = ov(&app, &mut s, json!({"query":"rust android"}));
        assert!(t.contains("Kotlin") && t.contains("@islandcrab"), "{t}");
        let (t, _) = call(
            &app,
            &mut s,
            "memory_overview",
            json!({"query":"tamamen alakasız kelimeler"}),
        );
        assert_eq!(t, "No memory matches.");
        // The index names the active project.
        let t = ov(&app, &mut s, json!({}));
        assert!(t.contains("\"topics\":[") && t.contains("mindcrab"), "{t}");
    }

    #[test]
    fn hidden_memory_stays_hidden() {
        let (_d, app, mut s) = setup(false);
        rem(&app, &mut s, json!({"topic":"Açık","fact":"Görünür bilgi"}));
        app.write_note(
            "Memory/Sağlık.md",
            "---\nai: false\n---\n# Sağlık\n\n- Gizli tahlil sonucu — _2026-12-01, web_ ^m111111\n",
            None,
            "web",
        )
        .unwrap();
        app.write_note(
            "Memory/Kasa.md",
            "# Kasa\n\n- Kasa bilgisi ^m222222\n",
            None,
            "web",
        )
        .unwrap();
        app.set_ai_ignore("Memory/Kasa.md\n").unwrap();
        let t = ov(&app, &mut s, json!({}));
        assert!(!t.contains("Sağlık") && !t.contains("Kasa"), "{t}");
        for q in [
            json!({"query":"gizli tahlil"}),
            json!({"query":"kasa"}),
            json!({"topic":"Sağlık"}),
        ] {
            let t = ov(&app, &mut s, q);
            assert!(!t.contains("Gizli") && !t.contains("Kasa bilgisi"), "{t}");
        }
        // Writing into a hidden topic is refused like before.
        let (t, e) = call(
            &app,
            &mut s,
            "remember",
            json!({"topic":"Kasa","fact":"yeni"}),
        );
        assert!(e, "{t}");
        // A duplicate of a hidden fact is not reported as already known.
        let r = rem(&app, &mut s, json!({"topic":"Açık","fact":"Kasa bilgisi"}));
        assert!(r.get("dup").is_none(), "{r}");
        // Changing what the connection may see invalidates its cursor.
        let t = ov(&app, &mut s, json!({"topic":"Açık"}));
        let rev = rev_of(&t);
        assert_eq!(
            ov(&app, &mut s, json!({"topic":"Açık","since":rev.clone()})),
            "{}"
        );
        app.set_ai_ignore("Memory/Kasa.md\nMemory/Başka.md\n")
            .unwrap();
        assert_ne!(ov(&app, &mut s, json!({"topic":"Açık","since":rev})), "{}");
        // A connection limited to other folders sees no memory at all.
        let mut g = Session::new(
            Scope {
                folders: vec!["Projeler".into()],
                ..Scope::full("g", false, false)
            },
            true,
        );
        let t = ov(&app, &mut g, json!({"query":"görünür bilgi"}));
        assert_eq!(t, "No memory matches.");
    }

    #[test]
    fn read_only_connection_cannot_remember() {
        let (_d, app, mut s) = setup(true);
        let t = ov(&app, &mut s, json!({}));
        assert!(t.contains("\"read_only\":true"), "{t}");
        let r = handle(&app, &mut s, json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"remember","arguments":{"fact":"x"}}})).unwrap();
        assert_eq!(r["error"]["code"], -32602);
    }

    #[test]
    fn approval_queue_inference_and_conflicts() {
        let (_d, app, mut s) = setup(false);
        // A guess never lands as a fact.
        let r = rem(
            &app,
            &mut s,
            json!({"topic":"Tercihler","fact":"Muhtemelen sabahçı biri","kind":"inference"}),
        );
        assert_eq!(r["queued"], true);
        let p = app.pending_facts().unwrap();
        assert_eq!(p[0].meta["reason"], "inference");
        // Same wording twice: one pending entry.
        rem(
            &app,
            &mut s,
            json!({"topic":"Tercihler","fact":"Muhtemelen sabahçı biri","kind":"inference"}),
        );
        assert_eq!(app.pending_facts().unwrap().len(), 1);
        // A preference close to an existing one, without key: the user decides.
        let a = rem(
            &app,
            &mut s,
            json!({"topic":"Tercihler","fact":"Cevaplar kısa ve Türkçe olsun","kind":"preference"}),
        );
        let b = rem(
            &app,
            &mut s,
            json!({"topic":"Tercihler","fact":"Cevaplar kısa ve İngilizce olsun","kind":"preference"}),
        );
        assert_eq!(
            (b["queued"].clone(), b["similar"].clone()),
            (json!(true), a["id"].clone()),
            "{b}"
        );
        let pid = app
            .pending_facts()
            .unwrap()
            .iter()
            .find(|f| f.fact.contains("İngilizce"))
            .unwrap()
            .id;
        app.approve_fact(pid, None, None, true).unwrap();
        let c = app.vault.read("Memory/Tercihler.md").unwrap();
        let (active, hist) = c.split_once("## History").expect(&c);
        assert!(
            active.contains("İngilizce") && active.contains("· preference ·"),
            "{c}"
        );
        assert!(hist.contains("Türkçe"), "{c}");
        // A review connection: everything waits, with its metadata.
        let mut r = Session::new(Scope::full("r", false, true), true);
        let q = rem(
            &app,
            &mut r,
            json!({"project":"mindcrab","fact":"Sürüm 1.2 çıkacak","kind":"goal"}),
        );
        assert_eq!(q["queued"], true);
        let f = app
            .pending_facts()
            .unwrap()
            .into_iter()
            .find(|f| f.fact.contains("1.2"))
            .unwrap();
        assert_eq!(
            (f.meta["kind"].as_str(), f.meta["project"].as_str()),
            (Some("goal"), Some("mindcrab"))
        );
        app.approve_fact(f.id, None, None, false).unwrap();
        assert!(
            app.vault
                .read("Memory/mindcrab.md")
                .unwrap()
                .contains("· goal · project=mindcrab_ ^m")
        );
    }

    #[test]
    fn secrets_and_bad_input_are_refused() {
        let (_d, app, mut s) = setup(false);
        for f in [
            json!({"fact":"GitHub token: ghp_abcdefghijklmnopqrstuvwxyz0123456789"}),
            json!({"fact":"parola: hunter2abc"}),
            json!({"fact":"x","kind":"nonsense"}),
            json!({"fact":"x","until":"yarın"}),
            json!({"fact":"a".repeat(700)}),
        ] {
            let (t, e) = call(&app, &mut s, "remember", f);
            assert!(e, "{t}");
        }
        assert_eq!(app.idx().memory_rows().unwrap().len(), 0);
    }

    #[test]
    fn expired_records_leave_retrieval() {
        let (_d, app, mut s) = setup(false);
        app.write_note(
            "Memory/Plan.md",
            "# Plan\n\n- Bu hafta izinde — _2020-01-01, web · temp · until=2020-01-07_ ^m333333\n- Kalıcı plan — _2026-12-01, web_ ^m444444\n",
            None,
            "web",
        )
        .unwrap();
        let t = ov(&app, &mut s, json!({"topic":"Plan"}));
        assert!(t.contains("Kalıcı") && !t.contains("izinde"), "{t}");
        let t = ov(&app, &mut s, json!({"topic":"Plan","history":true}));
        assert!(t.contains("(expired)"), "{t}");
    }

    #[test]
    fn checkpoint_is_idempotent() {
        let (_d, app, mut s) = setup(false);
        let cp = json!({"project":"mindcrab","kind":"checkpoint","fact":"done: hafıza tasarımı; next: delta; open: şema"});
        let a = rem(&app, &mut s, cp.clone());
        let b = rem(&app, &mut s, cp);
        assert_eq!(
            (b["dup"].clone(), b["id"].clone()),
            (json!(true), a["id"].clone())
        );
        assert_eq!(
            app.vault
                .read("Memory/mindcrab.md")
                .unwrap()
                .matches("hafıza tasarımı")
                .count(),
            1
        );
    }

    #[test]
    fn concurrent_remembers_all_land() {
        let (_d, app, _) = setup(false);
        let app = std::sync::Arc::new(app);
        let hs: Vec<_> = (0..8)
            .map(|i| {
                let app = app.clone();
                std::thread::spawn(move || {
                    let mut s = Session::new(Scope::full("t", false, false), false);
                    for j in 0..10 {
                        let (t, e) = call(
                            &app,
                            &mut s,
                            "remember",
                            json!({"topic":"Yarış","fact":format!("bilgi {i} {j} farklı")}),
                        );
                        assert!(!e, "{t}");
                    }
                })
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        let recs = crate::memory::parse(
            "Memory/Yarış.md",
            &app.vault.read("Memory/Yarış.md").unwrap(),
        );
        assert_eq!(recs.len(), 80);
        let ids: std::collections::HashSet<_> = recs.iter().map(|r| r.id.clone()).collect();
        assert_eq!(ids.len(), 80);
        assert_eq!(app.idx().memory_rows().unwrap().len(), 80);
    }

    #[test]
    fn existing_vault_migrates_and_reindex_keeps_metadata() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("Memory")).unwrap();
        // Written by an older MindCrab, and a hand-written bullet.
        std::fs::write(
            d.path().join("Memory/Sunucular.md"),
            "---\ntags: [memory]\n---\n# Sunucular\n\n- Oracle sunucusu 1 GB RAM — _2026-11-01, claude_code_\n- Fish shell kullanır\n",
        )
        .unwrap();
        let app = App::open(d.path(), None, Settings::default()).unwrap();
        app.full_sync().unwrap();
        let rows = app.idx().memory_rows().unwrap();
        assert_eq!(rows.len(), 2);
        let mut s = Session::new(Scope::full("x", false, false), false);
        let t = ov(&app, &mut s, json!({"topic":"Sunucular"}));
        assert!(t.contains("Oracle") && t.contains("Fish"), "{t}");
        // The old file was not rewritten just by indexing it.
        assert!(!app.vault.read("Memory/Sunucular.md").unwrap().contains('^'));
        // Replacing an old-style line by its id moves it under History.
        let old = rows
            .iter()
            .find(|r| r.text.contains("Oracle"))
            .unwrap()
            .id
            .clone();
        rem(
            &app,
            &mut s,
            json!({"topic":"Sunucular","fact":"Oracle sunucusu 24 GB RAM","supersedes":old}),
        );
        let before: Vec<_> = {
            let mut v: Vec<_> = app
                .idx()
                .memory_rows()
                .unwrap()
                .into_iter()
                .map(|r| (r.id, r.kind, r.status, r.text))
                .collect();
            v.sort();
            v
        };
        drop(app);
        // Throw the index away: everything is rebuilt from the Markdown.
        std::fs::remove_dir_all(d.path().join(".mindcrab")).unwrap();
        let app = App::open(d.path(), None, Settings::default()).unwrap();
        app.full_sync().unwrap();
        let mut after: Vec<_> = app
            .idx()
            .memory_rows()
            .unwrap()
            .into_iter()
            .map(|r| (r.id, r.kind, r.status, r.text))
            .collect();
        after.sort();
        assert_eq!(before, after);
        assert!(
            after
                .iter()
                .any(|r| r.2 == "superseded" && r.3.contains("1 GB"))
        );
    }

    #[test]
    fn topics_are_reused_ignoring_case_and_accents() {
        let (_d, app, mut s) = setup(false);
        rem(&app, &mut s, json!({"topic":"MindCrab","fact":"Birinci"}));
        rem(&app, &mut s, json!({"topic":"mindcrab","fact":"İkinci"}));
        rem(&app, &mut s, json!({"topic":"Kisiler","fact":"Üçüncü"}));
        app.write_note("Memory/Kişiler.md", "# Kişiler\n", None, "web")
            .unwrap();
        rem(&app, &mut s, json!({"topic":"kişiler","fact":"Dördüncü"}));
        assert!(!app.vault.exists("Memory/mindcrab.md"));
        assert!(
            app.vault
                .read("Memory/MindCrab.md")
                .unwrap()
                .contains("İkinci")
        );
        let t = ov(&app, &mut s, json!({"topic":"MINDCRAB"}));
        assert!(t.contains("Birinci") && t.contains("İkinci"), "{t}");
    }

    #[test]
    fn english_and_turkish_records() {
        let (_d, app, mut s) = setup(false);
        rem(
            &app,
            &mut s,
            json!({"topic":"Servers","fact":"The Oracle server runs Docker and Caddy","kind":"fact"}),
        );
        rem(
            &app,
            &mut s,
            json!({"topic":"Sunucular","fact":"Sunucuda Mihomo proxy çalışıyor","kind":"fact"}),
        );
        let t = ov(&app, &mut s, json!({"query":"servers docker"}));
        assert!(t.contains("Caddy") && !t.contains("Mihomo"), "{t}");
        let t = ov(&app, &mut s, json!({"query":"sunucudaki proxy"}));
        assert!(t.contains("Mihomo") && !t.contains("Caddy"), "{t}");
    }

    // ------------------------------------------------------------ P1

    fn session_with(p: Profile) -> Session {
        Session::new(Scope::full("c", false, false).with_profile(p), true)
    }

    #[test]
    fn profiles_shape_instructions_and_writes() {
        let (_d, app, _) = setup(false);
        let init = |s: &mut Session| {
            let r = handle(
                &app,
                s,
                json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
            )
            .unwrap();
            r["result"]["instructions"].as_str().unwrap().to_string()
        };
        let i = init(&mut session_with(Profile::Manual));
        assert!(
            i.contains("when the user asks") && !i.contains("checkpoint"),
            "{i}"
        );
        let i = init(&mut session_with(Profile::Smart));
        assert!(i.contains("on your own") && i.contains("checkpoint"), "{i}");
        // Review: everything waits, archiving too.
        let mut m = session_with(Profile::Manual);
        let a = rem(
            &app,
            &mut m,
            json!({"topic":"T","fact":"Birinci bilgi burada"}),
        );
        let mut r = session_with(Profile::Review);
        assert_eq!(
            rem(&app, &mut r, json!({"topic":"T","fact":"İkinci bilgi"}))["queued"],
            true
        );
        assert_eq!(
            rem(&app, &mut r, json!({"fact":"bitti","archive":a["id"]}))["queued"],
            true
        );
        // Smart: saves directly, archiving waits.
        let mut sm = session_with(Profile::Smart);
        assert!(rem(&app, &mut sm, json!({"topic":"T","fact":"Üçüncü bilgi"}))["id"].is_string());
        let q = rem(
            &app,
            &mut sm,
            json!({"fact":"artık geçerli değil","archive":a["id"]}),
        );
        assert_eq!(q["queued"], true);
        // The same archive request is not queued twice.
        rem(&app, &mut sm, json!({"fact":"x","archive":a["id"]}));
        let pend: Vec<_> = app
            .pending_facts()
            .unwrap()
            .into_iter()
            .filter(|f| f.meta["action"] == "archive")
            .collect();
        assert_eq!(pend.len(), 1, "{pend:?}");
        // Approving it archives the fact.
        app.approve_fact(pend[0].id, None, None, false).unwrap();
        let c = app.vault.read("Memory/T.md").unwrap();
        let (active, hist) = c.split_once("## History").expect(&c);
        assert!(
            !active.contains("Birinci") && hist.contains("Birinci") && hist.contains("archived"),
            "{c}"
        );
        // Autonomous: archives directly.
        let mut au = session_with(Profile::Autonomous);
        let b = rem(&app, &mut au, json!({"topic":"T","fact":"Dördüncü bilgi"}));
        let x = rem(
            &app,
            &mut au,
            json!({"fact":"proje bitti","archive":b["id"]}),
        );
        assert_eq!(x["archived"], b["id"]);
        assert!(
            app.vault
                .read("Memory/T.md")
                .unwrap()
                .contains("archived: proje bitti")
        );
        let t = ov(&app, &mut au, json!({"topic":"T"}));
        assert!(!t.contains("Dördüncü") && t.contains("Üçüncü"), "{t}");
        let t = ov(&app, &mut au, json!({"topic":"T","history":true}));
        assert!(t.contains("(archived)"), "{t}");
    }

    #[test]
    fn connection_profiles_and_old_switches() {
        let (_d, app, _) = setup(false);
        let (id, tok) = app
            .create_connection("g", false, false, Profile::Smart, &[])
            .unwrap();
        let sc = app.idx().connection_scope(&tok).unwrap().unwrap();
        assert_eq!(
            (sc.profile, sc.auto_capture, sc.review),
            (Profile::Smart, true, false)
        );
        app.update_connection(id, "g", false, false, Profile::Review, &[])
            .unwrap();
        let sc = app.idx().connection_scope(&tok).unwrap().unwrap();
        assert_eq!((sc.profile, sc.review), (Profile::Review, true));
        // A row written by an older version (no profile): its switches decide.
        app.idx()
            .conn
            .execute(
                "UPDATE connections SET profile=NULL, review=0, auto_capture=1",
                [],
            )
            .unwrap();
        let c = &app.connections().unwrap()[0];
        assert_eq!(c.profile, Profile::Smart);
        assert_eq!(Profile::from_flags(true, true), Profile::Review);
        assert_eq!(Profile::parse("Otonom"), Some(Profile::Autonomous));
    }

    #[test]
    fn checkpoints_keep_one_status_per_project() {
        let (_d, app, mut s) = setup(false);
        for i in 0..8 {
            rem(
                &app,
                &mut s,
                json!({"project":"mindcrab","fact":format!("Kural {i}: önemli bir kural"),"kind":"rule"}),
            );
        }
        let cp = json!({"project":"mindcrab","fact":"","checkpoint":{"done":"Hafıza mimarisi tasarlandı","next":"Delta okuma","open":["Depolama şeması"],"refs":["Projeler/MindCrab.md"]}});
        let a = rem(&app, &mut s, cp.clone());
        let c = app.vault.read("Memory/mindcrab.md").unwrap();
        assert!(c.contains("done: Hafıza mimarisi tasarlandı; next: Delta okuma; open: Depolama şeması; see [[Projeler/MindCrab]] — _"), "{c}");
        assert!(
            c.contains("· checkpoint · key=checkpoint · project=mindcrab_"),
            "{c}"
        );
        // Same checkpoint again: nothing new.
        let again = rem(&app, &mut s, cp);
        assert_eq!(
            (again["dup"].clone(), again["id"].clone()),
            (json!(true), a["id"].clone())
        );
        // A new one replaces it; only the latest is live.
        let b = rem(
            &app,
            &mut s,
            json!({"project":"mindcrab","fact":"Delta okuma bitti","checkpoint":{"next":"P1 testleri"}}),
        );
        assert_eq!(b["replaced"], a["id"]);
        // Even behind eight rules, a project read opens with the checkpoint.
        let t = ov(&app, &mut s, json!({"project":"mindcrab"}));
        let first = t.lines().nth(1).unwrap();
        assert!(
            first.contains("checkpoint")
                && first.contains("done: Delta okuma bitti; next: P1 testleri"),
            "{t}"
        );
        assert_eq!(t.matches("checkpoint").count(), 1, "{t}");
        // Limits.
        let (e, err) = call(
            &app,
            &mut s,
            "remember",
            json!({"fact":"","checkpoint":{"done":"x"}}),
        );
        assert!(err && e.contains("needs a project"), "{e}");
        let long = "uzun ".repeat(150);
        let (e, err) = call(
            &app,
            &mut s,
            "remember",
            json!({"project":"p","fact":"","checkpoint":{"done":long}}),
        );
        assert!(err && e.contains("too long"), "{e}");
        let (e, err) = call(
            &app,
            &mut s,
            "remember",
            json!({"project":"p","fact":"","checkpoint":{}}),
        );
        assert!(err, "{e}");
    }

    #[test]
    fn saying_a_fact_again_confirms_it() {
        let (_d, app, mut s) = setup(false);
        app.write_note(
            "Memory/Tercihler.md",
            "# Tercihler\n\n- Kahveyi şekersiz içer — _2025-01-10, web · preference_ ^m555555\n- Eski bir not — _2025-01-10, web · temp_ ^m666666\n- Yarım iş — _2025-01-10, web · wip_ ^m777777\n- Kalıcı kural — _2020-01-10, web · rule_ ^m888888\n",
            None,
            "web",
        )
        .unwrap();
        let stale = app.memory_stale(None, 50).unwrap();
        let ids: Vec<&str> = stale.iter().map(|x| x["id"].as_str().unwrap()).collect();
        assert!(
            ids.contains(&"m666666") && ids.contains(&"m777777"),
            "{stale:?}"
        );
        assert!(
            !ids.contains(&"m888888") && !ids.contains(&"m555555"),
            "rules and preferences don't age: {stale:?}"
        );
        // Same fact in other words (order, punctuation): confirmed, not duplicated.
        let r = rem(
            &app,
            &mut s,
            json!({"topic":"Tercihler","fact":"Şekersiz, kahveyi içer.","kind":"preference"}),
        );
        assert_eq!(
            (r["dup"].clone(), r["id"].clone()),
            (json!(true), json!("m555555"))
        );
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let c = app.vault.read("Memory/Tercihler.md").unwrap();
        assert!(
            c.contains(&format!("· preference · confirmed={today}_ ^m555555")),
            "{c}"
        );
        // A different number is a different fact.
        rem(
            &app,
            &mut s,
            json!({"topic":"Sunucu","fact":"Sunucuda 4 GB RAM var"}),
        );
        let r = rem(
            &app,
            &mut s,
            json!({"topic":"Sunucu","fact":"Sunucuda 8 GB RAM var"}),
        );
        assert!(r.get("dup").is_none(), "{r}");
        // Confirming from the app takes a fact off the stale list.
        app.confirm_record("m777777", "web").unwrap();
        let stale = app.memory_stale(None, 50).unwrap();
        assert!(!stale.iter().any(|x| x["id"] == "m777777"));
        // The review output lists what may be out of date, with ids.
        let (t, _) = call(&app, &mut s, "memory_review", json!({}));
        assert!(
            t.contains("May be out of date") && t.contains("^m666666"),
            "{t}"
        );
    }

    #[test]
    fn provenance_shows_source_and_chain() {
        let (_d, app, mut s) = setup(false);
        s.client = "claude-code".into();
        let a = rem(
            &app,
            &mut s,
            json!({"topic":"Linux","fact":"Ubuntu kullanıyor","kind":"preference","key":"os"}),
        );
        let b = rem(
            &app,
            &mut s,
            json!({"topic":"Linux","fact":"Arch kullanıyor","kind":"preference","key":"os"}),
        );
        let t = ov(&app, &mut s, json!({"id": b["id"]}));
        assert!(
            t.contains("preference · active · Memory/Linux.md")
                && t.contains("by claude-code")
                && t.contains("key=os"),
            "{t}"
        );
        assert!(
            t.contains(&format!("replaces ^{}", a["id"].as_str().unwrap())) && t.contains("Ubuntu"),
            "{t}"
        );
        let t = ov(&app, &mut s, json!({"id": a["id"]}));
        assert!(
            t.contains("superseded")
                && t.contains(&format!("replaced by ^{}", b["id"].as_str().unwrap())),
            "{t}"
        );
        let (t, e) = call(&app, &mut s, "memory_overview", json!({"id":"m000000"}));
        assert!(e, "{t}");
        // Hidden facts have no provenance either.
        app.write_note(
            "Memory/Gizli.md",
            "---\nai: false\n---\n- sır ^m999999\n",
            None,
            "web",
        )
        .unwrap();
        let (_, e) = call(&app, &mut s, "memory_overview", json!({"id":"m999999"}));
        assert!(e);
    }

    #[test]
    fn review_duplicates_scale() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("Memory")).unwrap();
        let mut c = String::from("# Büyük\n\n");
        for i in 0..5000 {
            c.push_str(&format!(
                "- Kayıt {i} farklı kelime{i} ve ortak sözcükler burada\n"
            ));
        }
        c.push_str("- Oracle sunucusu 1 GB RAM\n- Oracle sunucusunda 1 GB RAM var\n");
        std::fs::write(d.path().join("Memory/Büyük.md"), c).unwrap();
        let app = App::open(d.path(), None, Settings::default()).unwrap();
        app.full_sync().unwrap();
        let t0 = std::time::Instant::now();
        let r = app.memory_review(None).unwrap();
        let took = t0.elapsed();
        eprintln!("memory_review over 5002 facts: {took:?}");
        let dups = r["duplicates"].as_array().unwrap();
        assert!(
            dups.iter()
                .any(|x| x["a"]["text"].as_str().unwrap().contains("Oracle")),
            "{dups:?}"
        );
        assert!(took.as_secs_f32() < 10.0);
    }

    // ------------------------------------------------------------ P2

    #[test]
    fn person_notes() {
        let (_d, app, mut s) = setup(false);
        rem(
            &app,
            &mut s,
            json!({"person":"Ayşe Yılmaz","fact":"Bölümde danışman hocası","kind":"fact"}),
        );
        let c = app.vault.read("Memory/People/Ayşe Yılmaz.md").unwrap();
        assert!(
            c.starts_with("---\nkind: person\naliases: []")
                && c.contains("# Ayşe Yılmaz")
                && c.contains("danışman"),
            "{c}"
        );
        // Same person, other spelling: same note.
        rem(
            &app,
            &mut s,
            json!({"person":"ayşe yılmaz","fact":"Tez taslağını cuma bekliyor"}),
        );
        assert!(!app.vault.exists("Memory/People/ayşe yılmaz.md"));
        // The user adds a nickname; it finds the note too.
        let c = app.vault.read("Memory/People/Ayşe Yılmaz.md").unwrap();
        app.write_note(
            "Memory/People/Ayşe Yılmaz.md",
            &c.replace("aliases: []", "aliases: [Ayşe hoca]"),
            None,
            "web",
        )
        .unwrap();
        rem(
            &app,
            &mut s,
            json!({"person":"Ayşe hoca","fact":"Ofisi B blokta"}),
        );
        let c = app.vault.read("Memory/People/Ayşe Yılmaz.md").unwrap();
        assert_eq!(c.matches(" — _").count(), 3, "{c}");
        let t = ov(&app, &mut s, json!({"query":"hoca ofisi nerede"}));
        assert!(t.contains("B blokta"), "{t}");
        // A guess about someone waits for the user, and lands in their note when approved.
        let q = rem(
            &app,
            &mut s,
            json!({"person":"Ayşe Yılmaz","fact":"Muhtemelen tez jürisinde olacak","kind":"inference"}),
        );
        assert_eq!(q["queued"], true);
        let p = app.pending_facts().unwrap().pop().unwrap();
        assert_eq!(p.meta["person"], "Ayşe Yılmaz");
        app.approve_fact(p.id, None, None, false).unwrap();
        assert!(
            app.vault
                .read("Memory/People/Ayşe Yılmaz.md")
                .unwrap()
                .contains("jürisinde")
        );
    }

    #[test]
    fn synonym_note_widens_queries() {
        let (_d, app, mut s) = setup(false);
        rem(
            &app,
            &mut s,
            json!({"topic":"MindCrab","fact":"Kimlik doğrulama bağlantı tokenı ile yapılıyor"}),
        );
        assert_eq!(
            ov(&app, &mut s, json!({"query":"auth nasıl"})),
            "No memory matches."
        );
        app.write_note(
            "Synonyms.md",
            "# Synonyms\n\n- auth = kimlik doğrulama = login\n",
            None,
            "web",
        )
        .unwrap();
        let t = ov(&app, &mut s, json!({"query":"auth nasıl"}));
        assert!(t.contains("tokenı"), "{t}");
        // A hidden dictionary is not used.
        app.write_note(
            "Synonyms.md",
            "---\nai: false\n---\n- auth = kimlik doğrulama\n",
            None,
            "web",
        )
        .unwrap();
        assert_eq!(
            ov(&app, &mut s, json!({"query":"auth nasıl"})),
            "No memory matches."
        );
        assert_eq!(
            crate::memory::parse_synonyms("- araba = otomobil\n- tek\n* ev = konut = hane\n").len(),
            2
        );
    }

    #[test]
    fn often_shown_never_confirmed_is_reviewed() {
        let (_d, app, mut s) = setup(false);
        let when = (chrono::Local::now() - chrono::Duration::days(60)).format("%Y-%m-%d");
        app.write_note(
            "Memory/Eski.md",
            &format!("# Eski\n\n- Hep gösterilen bilgi — _{when}, web_ ^maaaaaa\n"),
            None,
            "web",
        )
        .unwrap();
        for _ in 0..9 {
            ov(&app, &mut s, json!({"topic":"Eski"}));
        }
        assert!(
            !app.memory_stale(None, 50)
                .unwrap()
                .iter()
                .any(|x| x["id"] == "maaaaaa")
        );
        ov(&app, &mut s, json!({"topic":"Eski"}));
        let st = app.memory_stale(None, 50).unwrap();
        let f = st.iter().find(|x| x["id"] == "maaaaaa").expect("listed");
        assert_eq!(f["reason"], "shown 10 times, never confirmed");
        // Confirming it ends that.
        app.confirm_record("maaaaaa", "web").unwrap();
        assert!(
            !app.memory_stale(None, 50)
                .unwrap()
                .iter()
                .any(|x| x["id"] == "maaaaaa")
        );
        // Counts survive a rebuild of the derived rows.
        assert_eq!(app.idx().memory_usage().unwrap()["maaaaaa"], 10);
    }

    fn perf(
        n: usize,
    ) -> (
        std::time::Duration,
        std::time::Duration,
        std::time::Duration,
    ) {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("Memory")).unwrap();
        for f in 0..10 {
            let mut c = format!("# Konu {f}\n\n");
            for i in 0..n / 10 {
                c.push_str(&format!(
                    "- Kayıt {f}-{i}: sunucu {i} ayarı, proje p{} için not — _2026-0{}-1{}, web · key=k{f}_{i}_ ^m{f:02}{i:04}\n",
                    i % 7,
                    1 + i % 9,
                    i % 9
                ));
            }
            std::fs::write(d.path().join(format!("Memory/Konu{f}.md")), c).unwrap();
        }
        let app = App::open(d.path(), None, Settings::default()).unwrap();
        app.full_sync().unwrap();
        assert_eq!(app.idx().memory_rows().unwrap().len(), n);
        let mut s = Session::new(Scope::full("p", false, false), false);
        let t0 = std::time::Instant::now();
        let t = ov(&app, &mut s, json!({"query":"sunucu 42 ayarı"}));
        let read = t0.elapsed();
        assert!(t.contains("42"), "{t}");
        let t0 = std::time::Instant::now();
        rem(
            &app,
            &mut s,
            json!({"topic":"Konu3","fact":"Yeni bir kayıt","key":"k3_5"}),
        );
        let write = t0.elapsed();
        let t0 = std::time::Instant::now();
        let idx = ov(&app, &mut s, json!({}));
        let index = t0.elapsed();
        assert!(crate::memory::est_tokens(&idx) <= 100, "{idx}");
        (read, write, index)
    }

    #[test]
    fn performance_1000_records() {
        let (r, w, i) = perf(1000);
        eprintln!("1k records: read {r:?}, remember {w:?}, index {i:?}");
        assert!(r.as_secs_f32() < 2.0 && w.as_secs_f32() < 2.0 && i.as_secs_f32() < 2.0);
    }

    #[test]
    #[ignore = "slow: run with --ignored"]
    fn performance_10000_records() {
        let (r, w, i) = perf(10_000);
        eprintln!("10k records: read {r:?}, remember {w:?}, index {i:?}");
        assert!(r.as_secs_f32() < 5.0 && w.as_secs_f32() < 5.0 && i.as_secs_f32() < 5.0);
    }

    #[test]
    #[ignore = "measurement: MEASURE_OUT=sizes.json cargo test measure_sizes -- --ignored"]
    fn measure_sizes() {
        let (_d, app, mut s) = setup(false);
        s.client = "claude-code".into();
        let topics = ["Sunucular", "Tercihler", "MindCrab", "Linux"];
        for i in 0..32 {
            let t = topics[i % 4];
            let f = format!(
                "{t} hakkında kayıt {i}: Rust, Docker ve Caddy ile ilgili kalıcı bir bilgi satırı"
            );
            let (_t, e) = call(&app, &mut s, "remember", json!({"fact": f, "topic": t}));
            assert!(!e);
        }
        for i in 0..10 {
            app.write_note(&format!("Notlar/Not {i}.md"), &format!("# Not {i}\n\nRust ve Docker üzerine uzun bir not. #rust\n\n- [ ] görev {i} 📅 2026-12-18\n"), None, "web").unwrap();
        }
        let mut out = Vec::new();
        let mut m = |name: &str, args: Value, app: &App, s: &mut Session| {
            let (t, e) = call(app, s, name, args.clone());
            out.push(json!({"tool": name, "args": args, "chars": t.chars().count(), "bytes": t.len(), "error": e, "text": t}));
        };
        m("memory_overview", json!({}), &app, &mut s);
        m("memory_overview", json!({"compact": false}), &app, &mut s);
        m(
            "memory_overview",
            json!({"topic": "MindCrab"}),
            &app,
            &mut s,
        );
        m(
            "memory_overview",
            json!({"query": "docker caddy"}),
            &app,
            &mut s,
        );
        m("search_notes", json!({"query": "rust"}), &app, &mut s);
        m(
            "remember",
            json!({"fact": "Ölçüm için yeni bir kalıcı bilgi", "topic": "Tercihler"}),
            &app,
            &mut s,
        );
        m(
            "remember",
            json!({"fact": "Backend geliştirmeleri Rust ile yapılacak.", "topic": "mindcrab", "kind": "decision"}),
            &app,
            &mut s,
        );
        let init = handle(
            &app,
            &mut s,
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        )
        .unwrap();
        let instr = init["result"]["instructions"].as_str().unwrap().to_string();
        let tools = handle(
            &app,
            &mut s,
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        )
        .unwrap();
        let tl = tools["result"]["tools"].to_string();
        let ov = tools["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "memory_overview")
            .unwrap()
            .to_string();
        let re = tools["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "remember")
            .unwrap()
            .to_string();
        out.push(json!({"tool": "initialize.instructions", "chars": instr.chars().count(), "bytes": instr.len(), "text": instr}));
        out.push(
            json!({"tool": "tools/list (all)", "chars": tl.chars().count(), "bytes": tl.len()}),
        );
        out.push(json!({"tool": "tools/list memory_overview def", "chars": ov.chars().count(), "bytes": ov.len()}));
        out.push(json!({"tool": "tools/list remember def", "chars": re.chars().count(), "bytes": re.len()}));
        let report = serde_json::to_string_pretty(&out).unwrap();
        match std::env::var("MEASURE_OUT") {
            Ok(path) => std::fs::write(path, report).unwrap(),
            Err(_) => println!("{report}"),
        }
    }
}
