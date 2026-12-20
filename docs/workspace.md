# MindCrab Workspace Architecture

MindCrab is split into **5 small shared libraries** (`crates/*`) and **5 independent sub-applications** (`apps/*`). All five applications read and write the exact same Markdown vault folder (`CRAB_VAULT`, alias `MINDCRAB_VAULT`) and can be run alone or side by side.

## Crates

| Crate | Purpose |
| --- | --- |
| `crates/crab-core` | Vault filesystem safety, Markdown parser, FTS5 SQLite index (`IndexHook`), Markdown renderer, file watcher, core `App` service |
| `crates/crab-formats` | Frontmatter database query engine (`bases`), formatting/writing guides, re-exports `crab_core::tables` |
| `crates/crab-tasks` | Obsidian Tasks syntax parser & line editor shared by DayCrab and IntCrab |
| `crates/crab-collab` | Comment threads, suggested edits, share links, section editing, HTML artifacts (`CollabHook` / `DocsExt`) |
| `crates/crab-http` | Shared Axum auth, constant-time token comparison, rate limiter, ETag middleware, SSE events, embedded asset server (`web-shared/`), app switcher |

## Applications

| App | Default Port | SQLite DB (under `<vault>/.mindcrab/`) | Responsibility |
| --- | --- | --- | --- |
| `apps/mindcrab` | `3436` | `index.db` (core tables) | Pure note-taking: notes, folders, wikilinks, backlinks, tags, FTS5 search, graph, templates, history |
| `apps/intcrab` | `3437` | `index.db` (shared revisions + `IntHook`) | AI memory, MCP server (`/mcp` & stdio), review queue, activity feed + undo, connections, `.mcpignore`, lifecycle hooks, semantic search |
| `apps/daycrab` | `3438` | `daycrab.db` | Calendar, tasks (Obsidian Tasks syntax), daily/weekly/monthly journal notes |
| `apps/canvascrab` | `3439` | `canvascrab.db` | Infinite JSON Canvas (`.canvas`) board |
| `apps/docscrab` | `3440` | `docscrab.db` | Comments, suggested edits, smart tables, bases queries, HTML artifacts, public share links (`/s/{token}`), export (`.html`, `.docx`, `.md`) |

## Quick Commands

```sh
# Test everything
cargo test --workspace --locked

# Run one app locally
CRAB_VAULT=~/Notes cargo run -p mindcrab
CRAB_VAULT=~/Notes cargo run -p intcrab
CRAB_VAULT=~/Notes cargo run -p daycrab
CRAB_VAULT=~/Notes cargo run -p canvascrab
CRAB_VAULT=~/Notes cargo run -p docscrab

# Run all five via Docker Compose
docker compose up -d
```

## App Switcher & Environment Variables

- Common: `CRAB_VAULT` (`MINDCRAB_VAULT`), `CRAB_DATA` (`MINDCRAB_DATA`), `CRAB_TOKEN` (`MINDCRAB_TOKEN`), `CRAB_COOKIE_SECURE`
- Optional cross-app links in each sidebar: `CRAB_MINDCRAB_URL`, `CRAB_INTCRAB_URL`, `CRAB_DAYCRAB_URL`, `CRAB_CANVASCRAB_URL`, `CRAB_DOCSCRAB_URL`
- IntCrab keeps backwards compatibility with all existing `MINDCRAB_MCP_*`, `MINDCRAB_MEMORY_*`, `MINDCRAB_EMBED_*`, `MINDCRAB_HOOK_*`, `MINDCRAB_REVIEW_REMEMBER`, and `MINDCRAB_AUTO_CAPTURE` variables.

## Unchanged

- `android/` is intentionally untouched in this split.
- `tests/fixtures/mcp_tools_v0.4.json` continues to pin the v0.4 MCP contract in `apps/intcrab`.
