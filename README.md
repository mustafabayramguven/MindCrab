<p align="center"><img src="web/icon.svg" width="96" alt=""></p>

<h1 align="center">MindCrab</h1>

<p align="center">
A self-hosted, Obsidian-style Markdown notebook written in Rust — with a built-in
<b>MCP server</b> so Claude, Gemini, Codex and other AI assistants can use your notes as <b>long-term memory</b>.
</p>

<p align="center">
<a href="#quick-start">Quick start</a> ·
<a href="#connect-an-ai-mcp">Connect an AI</a> ·
<a href="#configuration">Configuration</a> ·
<a href="#türkçe-hızlı-başlangıç">Türkçe</a>
</p>

---

## Why

Your notes are plain `.md` files in a folder you own. MindCrab gives that folder:

- a fast **Material You** web app (desktop + phone, installable as a PWA),
- a **full-text index** with backlinks, tags and a graph — plus optional **semantic search** (search by meaning),
- an **MCP endpoint** with memory-focused tools, so every AI you use reads from and writes to the *same* memory — and you can see, edit and undo everything it wrote.

One ~10 MB static binary, no database server, no CDN, no telemetry. Runs fine on a 1 GB VPS.

## Features

**Docs-style editing (new in 1.0)**
- **Live editor** (CodeMirror 6): Markdown formats itself as you type — marks hide away from the cursor, headings, lists, checkboxes, links, images, callouts and embeds show as they will look. Source and preview modes stay one click away
- **`/` menu** for every block (headings, lists, to-dos, smart table, chart, callout, toggle, code, HTML/design, video embed, diagram, math, date, mention…) and a **formatting bubble** on selected text
- **Smart tables**: typed columns — *status/select* with coloured chips, *multi-select*, *checkbox*, *date*, *number*, *rating* (★), *URL*, *person* — click a cell to change it, add/sort/filter rows, rename/retype columns, edit option colours. Saved as a normal Markdown table with a one-line schema comment, so Obsidian and git still read it
- **Charts** from a table or inline CSV: bar, line, area, pie, donut — ```` ```chart ```` blocks, light/dark aware
- **Designs & HTML artifacts**: `.html` files in the vault (e.g. a page or mockup made in Claude Design) show live inside notes with `![[Designs/Card.html|400]]`, open full-screen from the file tree, and run **sandboxed** (no access to your session or the API). ```` ```html ```` blocks render live too; ```` ```embed ```` and YouTube/Vimeo links embed pages and videos
- **Comments**: select words → comment; threads with replies, emoji reactions and *resolve*; an AI can comment too (`add_comment`)
- **Suggested edits**: an AI (or you) proposes a change, you see ~~old~~ → new in the note and accept or reject it
- **Callouts** with titles and folding (`> [!warning]- Title`), `==highlights==`, **date chips** `@2026-12-15` (open that day's journal) and **mentions** `@[[Person]]`
- **Note icon & cover image**, **outline** panel, and **tabs**: a note `Plan.md` with a folder `Plan/` shows its notes as tabs
- **Share links**: a public, read-only page for one note (optionally expiring, revocable)
- **Export**: Word (`.docx`), PDF (print), standalone HTML, Markdown
- **Live updates**: when an AI or another device changes the open note, it updates instantly (server-sent events)

**Notebook (Obsidian-compatible)**
- `[[Wikilinks]]`, `[[Note|alias]]`, `[[Note#Heading]]`, embeds `![[image.png]]`, relative Markdown links
- Rename / move a note **or a whole folder** → every link pointing at the moved notes is rewritten
- Backlinks with context, outgoing links (missing ones are one click to create), **unlinked mentions**
- `#tags`, nested `#tags/like/this` and YAML frontmatter `tags:`
- GitHub/Obsidian callouts (`> [!TIP]`), tables, footnotes, task lists (tick them in preview)
- Edit · split · preview modes, autosave, `[[` autocomplete, list continuation, paste/drop images
- Full-text search (SQLite FTS5) that ignores diacritics — `seker` finds `şeker` — with `tag:`, `path:` and `"phrase"` filters
- Force-directed graph (global or around the current note)
- **Embeds** `![[Note]]`, `![[Note#Heading]]`, `![[Note^block]]` show the content inline; **hover a link** to preview it
- **Math** (`$…$`, `$$…$$`, KaTeX) and **Mermaid** diagrams — bundled, loaded only when a note uses them
- **Bases**: a ```` ```base ```` block turns frontmatter into a sortable table, cards or list (see below)
- **Properties editor**: edit frontmatter as a form
- **Tasks page**: every `- [ ]` across the vault, grouped into overdue / today / next 7 days / later; Obsidian Tasks syntax (`📅 due`, `⏳ scheduled`, `✅ done`, `⏫` priority); tick them anywhere
- **Calendar**: month view with your daily notes and due tasks; weekly (`2026-W47`) and monthly (`2026-11`) notes with their own templates
- **Canvas**: infinite board with text, note and link cards, groups and arrows — saved as [JSON Canvas](https://jsoncanvas.org), so `.canvas` files open in Obsidian too
- **Share to MindCrab** (Android, installed PWA): share a link, text or image from any app straight into today's journal or a new note
- Daily notes (`Journal/YYYY-MM-DD.md`) and **templates** (`Templates/`, Obsidian-style `{{title}}`, `{{date}}`, `{{time}}`, `{{date:DD.MM.YYYY}}`) — pick one for a new note or insert it from the toolbar
- **Semantic search** (optional): finds notes by meaning, not just words — “sunucu” finds a note about your “Oracle makinesi”. Hybrid ranking (keywords + vectors), “related notes” in the side panel. Works with Ollama (fully local), Gemini, OpenAI or any OpenAI-compatible embeddings API
- **Works offline** (installable PWA): opened notes stay readable without a connection, “download all notes” for the whole vault, edits made offline are kept on the device and synced (with conflict check) when you're back
- Works on an **existing Obsidian vault**; edits made in Obsidian, Syncthing, git or any editor are picked up live (inotify + periodic rescan)

**Memory for AI**
- MCP over Streamable HTTP (`/mcp`) *and* stdio (`mindcrab mcp`)
- `memory_overview` → a small index at the start of a chat (topics, active project, pending approvals — about 35 estimated tokens with five topics, at most 20 topics listed); the assistant then asks for a topic, project or query and gets only the most relevant facts within a token budget (default 400 tokens, 5 facts) — or, with `since`, only what changed (`{}` when nothing did)
- `search_notes` uses keywords **and meaning** when semantic search is on; `related_notes` surfaces notes the user never linked
- `remember` → one fact per line in `Memory/<Topic>.md` with a kind (rule, decision, correction, preference…), optional `key` and `project`; a new value for the same key **replaces** the old one, which moves under `## History` instead of being deleted; repeats are not stored twice; replies `{"ok":true,"id":"m7f3a2c"}`
- **Memory profiles** per connection — *Manual* (default), *Review everything*, *Smart*, *Autonomous*: decide whether the assistant saves on its own and what waits for your approval; guesses (`kind: inference`) and possible contradictions always wait, secrets are refused
- **Checkpoints**: one short status per project (`done` / `next` / `open` / linked notes), only when something worth continuing happened; a project read opens with the latest one
- **Lifecycle**: saying a fact again confirms it (`confirmed=` date); facts can be archived with a reason; expired, old temporary notes, stale checkpoints and unfinished work show up in Review as *may be out of date*
- **Provenance**: `memory_overview {id}` shows who wrote a fact, when, when it was last confirmed and what it replaced
- Surgical edits (`edit_note`, `append_to_note` under a heading) and optimistic locking (`expected_hash`) so an AI never silently overwrites your changes
- **Every change is versioned** — by you, the web UI, an AI or an external editor — with a diff view and one-click restore
- Deletes go to `.trash/`, never `rm`
- **Hidden from AI**: `ai: false` in a note's frontmatter, or patterns in `.mcpignore` (`Private/`, `Health/**`, `*.secret.md`) — hidden notes behave exactly like notes that don't exist for every AI
- **Connections**: give each AI its own token, limited to some folders, read-only, and/or with **approval required** for what it remembers; revoke any time
- **AI activity feed**: every change an AI made, with a diff and one-click undo (also for creates, deletes and moves)
- **Review & cleanup**: approve/edit/reject remembered facts; find repeated or stale facts in the memory folder (`memory_review` lets the AI tidy up too)

**Design**
- Material 3 colour roles generated from one seed hue (OKLCH), 8 presets + custom colour + monochrome, light/dark/system
- Roboto Flex and Material Symbols bundled (no external requests)
- Turkish and English UI (follows the browser language)

## Quick start

### Docker Compose

```yaml
services:
  mindcrab:
    image: ghcr.io/mustafabayramguven/mindcrab:latest
    restart: unless-stopped
    ports: ["3436:3436"]
    volumes: ["./vault:/data/vault"]
    environment:
      MINDCRAB_TOKEN: change-me-to-a-long-random-string
    user: "1000:1000"
```

```sh
mkdir vault && docker compose up -d
```

Open `http://your-server:3436` and sign in with the token. If you leave `MINDCRAB_TOKEN` empty, one is generated and saved to `vault/.mindcrab/mindcrab_token` (it is not written to the log); `docker compose exec mindcrab crab-app token` prints it.

### Binary

```sh
cargo build --release
MINDCRAB_VAULT=~/Notes ./target/release/mindcrab        # serves on :3436
```

### Behind Caddy (HTTPS)

```caddy
notes.example.com {
    reverse_proxy mindcrab:3436
}
```

Set `MINDCRAB_COOKIE_SECURE=true` once it is served over HTTPS (a proxy that sends `X-Forwarded-Proto: https`, as Caddy does, turns it on by itself). claude.ai connectors need a public HTTPS URL.

## Connect an AI (MCP)

**Settings → Connect AI** in the web app shows your endpoint, token and copy-ready snippets. Endpoint: `https://your-host/mcp`, auth: `Authorization: Bearer <token>`.

**Claude Code**
```sh
claude mcp add --transport http mindcrab https://your-host/mcp \
  --header "Authorization: Bearer $MINDCRAB_TOKEN"
```

**claude.ai / Claude Desktop** — *Settings → Connectors → Add custom connector* and paste the URL that contains the token:
```
https://your-host/mcp/<token>
```
(Custom connectors can't send headers, so the token goes in the path. Treat that URL like a password.)

**Gemini CLI** — `~/.gemini/settings.json`
```json
{
  "mcpServers": {
    "mindcrab": {
      "httpUrl": "https://your-host/mcp",
      "headers": { "Authorization": "Bearer <token>" }
    }
  }
}
```
or `gemini mcp add --transport http mindcrab https://your-host/mcp --header "Authorization: Bearer <token>"`.

**Codex CLI** — `~/.codex/config.toml`
```toml
[mcp_servers.mindcrab]
url = "https://your-host/mcp"
bearer_token_env_var = "MINDCRAB_TOKEN"
```

**Local stdio** (client launches the binary, no server needed)
```json
{ "mcpServers": { "mindcrab": { "command": "mindcrab", "args": ["mcp"], "env": { "MINDCRAB_VAULT": "/home/me/Notes" } } } }
```

### Lifecycle hooks (Claude Code, Codex)

Clients that run commands on session events can get the memory index without the assistant asking for it:

- **`mindcrab hook session-start`** adds the tiny index plus the current project's latest checkpoint (about 100 estimated tokens; `MINDCRAB_HOOK_BUDGET`, default 150) once per session, and again after the client compacts its context (with a note that earlier reads are gone). The project is the folder name of the working directory, or `MINDCRAB_PROJECT`.
- **`mindcrab hook prompt`** prints nothing for ordinary messages. Only when a short message looks like a correction or a lasting preference ("hayır, öyle değil", "bundan sonra…", "from now on…", "I told you…") does it add one line asking the assistant to keep it with `remember` (or to ask first).
- Nothing is saved by a hook, no message gets memory injected, and a hook never breaks the client: on any error it prints nothing and exits 0.
- With `MINDCRAB_URL` + `MINDCRAB_HOOK_TOKEN` (use a connection token: its folders, privacy rules and profile apply) the hook asks your server; without them it opens the local vault (`MINDCRAB_VAULT`).

Print the settings to paste — Claude Code `~/.claude/settings.json` (or a project's `.claude/settings.json`), Codex `.codex/hooks.json`:

```sh
mindcrab hook-config claude   # includes an "env" block for MINDCRAB_URL / MINDCRAB_HOOK_TOKEN
mindcrab hook-config codex    # set the two variables in the shell that starts Codex
```

### Tools

| Tool | What it does |
|---|---|
| `memory_overview` | Call first. No arguments: tiny index. `topic` / `project` / `query`: ranked facts within `budget` (tokens) and `limit`; `since`: only changes; `history`: replaced facts too; `id`: one fact with its provenance; `compact:false`: the old full overview (`MEMORY.md`, recent notes, tags, tasks) |
| `search_notes` | Ranked search (keywords + meaning) with snippets; `tag:`, `path:`, `"phrase"`; `mode` = auto/keyword/semantic |
| `read_note` | Full Markdown + hash + backlinks (accepts a path, name or title) |
| `list_notes` | By folder, alphabetical or most recent |
| `get_links` | Backlinks with context, outgoing links, unlinked mentions |
| `related_notes` | Notes closest in meaning (semantic search) |
| `list_tags` | Tags with counts |
| `query_notes` | Database-style query over frontmatter (same engine as bases) |
| `list_tasks` | Open/done tasks with due dates, filters |
| `memory_review` | Possible repeats and facts that may be out of date (with ids) |
| `daily_note` | Read or append to a day's, week's or month's journal note |
| `remember` | Save one durable fact to `Memory/<topic>.md` (`kind`, `key`, `project`, `supersedes`, `until`); `checkpoint` for a project status; `archive` to retire a fact; `person` for someone in the user's life |
| `write_note` | Create / replace (with `expected_hash`) |
| `edit_note` | Replace one exact snippet |
| `append_to_note` | Append to the end or under a heading |
| `add_task` / `complete_task` | Add a task (with due date) / tick or reopen one |
| `move_note` | Rename/move a note or folder and fix links |
| `delete_note` | Move to trash |
| `note_history` / `restore_revision` | List, read and restore earlier versions |
| `edit_section` | Append / prepend / replace / delete the part of a note under a heading, or insert after it |
| `read_table` / `create_table` / `update_table` | Smart tables as JSON; typed columns; set cells, add/move/delete rows, add/retype columns, sort |
| `list_comments` / `add_comment` / `resolve_comment` | Read and answer the user's comments, comment on exact words, resolve threads |
| `suggest_edit` | Propose a change the user accepts or rejects in the note |
| `write_artifact` | Save an HTML page (design, mockup, mini app) and optionally embed it in a note |
| `writing_guide` | How to decide: where content goes, edit vs `suggest_edit` vs `add_comment`, which block fits (table, chart, callout, diagram, HTML) |
| `formatting_guide` | Syntax for smart tables, charts, embeds, callouts and chips |

With `MINDCRAB_MCP_READ_ONLY=true` (or a read-only connection) only the read tools are exposed.

The tools of 0.x keep their names and inputs (a test pins them), so existing MCP connections keep working after an upgrade.

### Privacy and per-AI access

- **Hide notes from all AIs**: add `ai: false` to a note's frontmatter, or list paths in **Settings → Hidden from AI** (stored as `.mcpignore` in the vault, gitignore syntax). Hidden notes never appear in search, links, tags, tasks or queries, and can't be read or changed — they look like they don't exist. A lock icon marks them in the file tree.
- **Connections** (Settings → Connections): create one token per assistant. Each can be limited to folders (`Projects, Memory`), made read-only, and set to *facts need my approval* — then `remember` lands in **Review** instead of your notes. History shows changes as `mcp:<connection name>`. Delete a connection to revoke it instantly. *Sees hidden notes* is for your own app or device that files private data: it can read and write hidden notes in its folders (a folder is required), and AIs still can't see them.
- **Memory profile** (per connection):

  | Profile | Saves on its own | New facts | Replace (key / supersedes) | Archive | Guesses, contradictions |
  |---|---|---|---|---|---|
  | Manual (default) | no — only when you ask | saved | saved | done | Review |
  | Review everything | no — only when you ask | Review | Review | Review | Review |
  | Smart | yes | saved | saved | Review | Review |
  | Autonomous | yes | saved | saved | done | Review |

  In **Review** you approve, edit, reject, *replace the old fact*, archive stale facts or keep them (*still true*).
- `MINDCRAB_MEMORY_PROFILE=manual|review|smart|autonomous` sets the profile of the main token and stdio. The older `MINDCRAB_REVIEW_REMEMBER=true` (= review) and `MINDCRAB_AUTO_CAPTURE=true` (= smart) still work; connections saved by older versions keep their meaning.

### How the memory is organised

```
vault/
├── MEMORY.md          ← the guide + index every assistant reads first (you own it)
├── Memory/
│   ├── Inbox.md       ← facts without a topic
│   ├── Preferences.md ← - Prefers Fish shell — _2026-11-21, claude-code · preference · key=shell_ ^m1a2b3c
│   └── Servers.md
├── Journal/2026-11-21.md
└── … your own notes and folders
```

Edit `MEMORY.md` to tell assistants how *you* want them to use the vault (what to store, where, in which language). The server also sends short instructions on `initialize`.

### Memory records

Each fact is one Markdown bullet — readable and editable in Obsidian, nothing hidden:

```
- Backend is written in Rust — _2026-12-16, claude · decision · key=backend · project=mindcrab_ ^m7f3a2c
```

- **Stamp** after ` — _`: date and writer, then optional fields: the kind, `key=`, `project=`, `until=YYYY-MM-DD`, `replaces ^id`, `superseded by ^id`.
- **`^m7f3a2c`** is an Obsidian block id: link a fact with `[[Memory/Servers#^m7f3a2c]]`. Lines from older versions and bullets you write yourself are facts too (their id is derived from the text).
- **Kinds and weight:** `rule` 100 · `decision` 95 · `correction` 90 · `preference` / `goal` 85 · `project` / `wip` 80 · `fact` 70 · `checkpoint` 50 · `temp` 20. Rules, corrections, preferences and goals never age; other facts slowly lose rank; `until` makes a fact expire.
- **Replacing, not deleting:** a new fact with the same `key` (same topic and project) or an explicit `supersedes` id moves the old line under `## History` (or `## Geçmiş`). Normal reads skip it, `history:true` shows it. Without a key, a fact that looks like a contradiction of an existing rule/decision/preference goes to Review.
- **Projects:** facts with `project=x` are only returned for project `x`; global facts come along only when they are standing rules/preferences or match the query.
- **Ranking** is local and deterministic: kind weight + query word overlap (Turkish suffixes folded) + project match + recency (the newer of written / confirmed) + who wrote it. No model needed; when semantic search is configured and no word matches, the facts of the memory note closest in meaning are used.
- **Checkpoints:** `remember` with `checkpoint: {done, next, open, refs}` and a `project` writes one line (`done: …; next: …; open: …; see [[note]]`, at most ~160 tokens). Each project keeps one live checkpoint — a new one replaces the previous (kept in History), the same one twice is ignored. A `project` / `topic` read without a query starts with it. Assistants in the Smart and Autonomous profiles are told to save one only after a milestone, a decision or unfinished work — never a summary of every chat.
- **Confirm, archive, stale:** remembering a fact that is already there (also in other words — same numbers, ≥ 85 % of the words) stamps `confirmed=<today>` instead of adding it again. `remember {archive: id, fact: reason}` moves a fact under History as `archived: reason`. `memory_review` lists *possible repeats* (compared through shared words, not all pairs) and facts that *may be out of date*: expired, `temp` older than 30 days, checkpoints older than 60, `wip` not confirmed for 90, other facts not confirmed for a year. Rules, corrections, preferences and goals never go stale by age.
- **Provenance:** `memory_overview {id: "m7f3a2c"}` returns that fact's note, kind, status, writer, date, last confirmation, key, project, archive reason and its replacement chain in both directions.
- **People:** `remember {person: "Ayşe Yılmaz", fact: …}` keeps facts about someone in the user's life in `Memory/People/<name>.md` (`kind: person`, `aliases: [Ayşe hoca]`). Another spelling or an alias finds the same note, and queries match names and aliases. Guesses about a person wait in Review; the tool tells assistants not to store health or private details.
- **Synonyms:** a `Synonyms.md` (or `Sözlük.md`) note at the vault root with lines like `- auth = kimlik doğrulama = login` makes memory queries treat those words as one — useful without semantic search. A dictionary hidden from AI is not used.
- **Often shown, never confirmed:** every fact a read returns is counted; one shown 10+ times, older than 30 days and never confirmed is listed in Review next to the stale ones. (*Archive* = wrong/outdated, *Still true* = confirmed.)
- **Token budget:** sizes are estimated locally (~3.5 ASCII / ~1.5 other characters per token, on the high side); a long fact is cut at a sentence or word boundary.
- **`since`:** every read in a topic/project returns `rev`; passing it back returns only added, replaced or removed facts. A cursor is tied to the connection's permissions and to that topic/project, so a permission change or a different scope falls back to a full read.
- The `Memory/` notes stay the source of truth: the index (`memory` table) is rebuilt from them on reindex, and an existing vault is picked up on the first start after an upgrade — old lines are not rewritten.

## Smart tables and charts

**Social stats:** the separate, optional TideCrab app fills `Sosyal/Videolar.md`, `Sosyal/Hesaplar.md` and `Sosyal/Geçmiş.md` from the YouTube, Instagram and TikTok APIs on a schedule. It writes through a MindCrab connection key limited to that folder (Turkish guide: [docs/tidecrab.md](docs/tidecrab.md)).

A smart table is a pipe table with a schema comment right above it:

```markdown
<!-- mindcrab-table {"id":"videos","columns":{"Status":{"type":"select","options":[{"name":"Idea","color":"gray"},{"name":"Live","color":"green"}]},"Done":{"type":"checkbox"},"Date":{"type":"date"},"Score":{"type":"rating"}}} -->
| Video | Status | Done | Date | Score |
| --- | --- | --- | --- | --- |
| SCP-173 | Live | [x] | 2026-12-01 | 5 |
```

Type `/table` in the editor to start one; everything else is point and click. A chart draws from it:

````markdown
```chart
type: bar          # bar | line | area | pie | donut
title: Views per video
table: videos      # id or position in this note, or [[Other note]]#id
x: Video
y: Views           # columns (comma separated) or "count"
```
````

or from inline CSV after a `---` line.

## Bases (table views)

````markdown
```base
from: Books                 # folder (optional)
tag: book                   # tag (optional)
where:                      # all must hold
  - rating >= 4
  - status != dropped
  - has author
columns: [title, author, rating, finished]
sort: -rating               # "-" = descending
view: table                 # table | cards | list
```
````

Conditions: `=` `!=` `>` `>=` `<` `<=` `contains`, `has field`, `missing field`. Built-in fields: `title`, `path`, `folder`, `name`, `tags`, `modified`. Click a column header to sort. The same query is available to AIs as `query_notes`.

## Semantic search

Off by default. Point MindCrab at any OpenAI-compatible `/embeddings` endpoint and it chunks every note, embeds the chunks in the background (only changed chunks are re-embedded) and fuses vector hits with keyword hits. Without it everything else works the same.

**Gemini** (free tier, good multilingual quality — fine for a small VPS):

```yaml
      MINDCRAB_EMBED_URL: https://generativelanguage.googleapis.com/v1beta/openai
      MINDCRAB_EMBED_MODEL: gemini-embedding-001
      MINDCRAB_EMBED_KEY: <your Gemini API key>
      MINDCRAB_EMBED_DIMS: "768"          # optional, smaller vectors
```

**Ollama** (fully local — needs a machine with ~1 GB free RAM for the model):

```sh
ollama pull embeddinggemma      # multilingual; or bge-m3, qwen3-embedding, nomic-embed-text
```
```yaml
      MINDCRAB_EMBED_URL: http://ollama:11434/v1
      MINDCRAB_EMBED_MODEL: embeddinggemma
      # nomic-embed-text needs prefixes:
      # MINDCRAB_EMBED_QUERY_PREFIX: "search_query: "
      # MINDCRAB_EMBED_DOC_PREFIX: "search_document: "
```

Changing the model re-embeds the vault automatically. Progress and errors are shown in **Settings → Semantic search**; if the API is down, search quietly falls back to keywords. Note text is sent to the embeddings provider you configure — use Ollama if it must stay on your hardware. Notes hidden from AI are not sent.

## Offline

Install MindCrab as an app (browser menu → *Install* / *Add to Home screen*). Needs HTTPS (or `localhost`).
Notes you open are cached on the device; **Settings → Offline → Download all notes** caches the whole vault. Edits made offline are stored locally, survive reloads, and are saved when the connection returns — if the note changed elsewhere meanwhile you choose which version wins (the other one stays in History). *Sign out* clears the device cache.

## Configuration

All options are flags or environment variables.

| Variable | Default | |
|---|---|---|
| `MINDCRAB_VAULT` | `./vault` | Folder with the notes |
| `MINDCRAB_DATA` | `<vault>/.mindcrab` | Index (`index.db`) and generated tokens |
| `MINDCRAB_HOST` / `MINDCRAB_PORT` | `0.0.0.0` / `3436` | Listen address |
| `MINDCRAB_TOKEN` | generated | Web UI + REST API token (≥ 16 chars) |
| `MINDCRAB_MCP_TOKEN` | = web token | Separate token for AI clients |
| `MINDCRAB_MCP_READ_ONLY` | `false` | Expose only read tools |
| `MINDCRAB_REVIEW_REMEMBER` | `false` | Same as profile `review` |
| `MINDCRAB_MEMORY_PROFILE` | – | `manual`, `review`, `smart` or `autonomous` for the main token / stdio (overrides the next two) |
| `MINDCRAB_AUTO_CAPTURE` | `false` | Same as profile `smart` |
| `MINDCRAB_MEMORY_BUDGET` | `400` | Token budget of a `memory_overview` read (estimated locally) |
| `MINDCRAB_MEMORY_LIMIT` | `5` | Facts returned by a `memory_overview` read |
| `MINDCRAB_URL` / `MINDCRAB_HOOK_TOKEN` | – | Server and token a `mindcrab hook` asks (without them: local vault) |
| `MINDCRAB_PROJECT` | folder name | Project for `mindcrab hook session-start` |
| `MINDCRAB_HOOK_BUDGET` | `150` | Token budget of the session-start hook text |
| `MINDCRAB_COOKIE_SECURE` | `false` | Always set the `Secure` cookie (it is also set when the proxy reports HTTPS) |
| `MINDCRAB_TRUSTED_PROXIES` | `private` | Whose `X-Forwarded-*` headers count: `private` (any loopback/private address), `none`, or a list of addresses and CIDR ranges (`172.18.0.0/16`). Set `none` if the port is open without a proxy |
| `MINDCRAB_DAILY_DIR` | `Journal` | Daily notes folder |
| `MINDCRAB_MEMORY_DIR` | `Memory` | Folder for `remember` |
| `MINDCRAB_TEMPLATES_DIR` | `Templates` | Template notes (`Daily.md` shapes daily notes) |
| `MINDCRAB_EMBED_URL` | – | OpenAI-compatible embeddings base URL (enables semantic search) |
| `MINDCRAB_EMBED_MODEL` | – | Embedding model name |
| `MINDCRAB_EMBED_KEY` | – | API key (Bearer), if the provider needs one |
| `MINDCRAB_EMBED_DIMS` | – | Output dimensions, for APIs that support it |
| `MINDCRAB_EMBED_QUERY_PREFIX` / `_DOC_PREFIX` | – | Prefixes some models expect |
| `MINDCRAB_EMBED_MIN_SCORE` | `0` | Minimum cosine similarity for semantic hits |
| `MINDCRAB_EMBED_BATCH` | `32` | Chunks per embeddings request |
| `MINDCRAB_NO_SEED` | `false` | Don't create starter notes in an empty vault |
| `RUST_LOG` | `mindcrab=info` | Log level |

Commands: `mindcrab serve` (default) · `mindcrab mcp` (stdio) · `mindcrab reindex` · `mindcrab token` · `mindcrab hook session-start|prompt` · `mindcrab hook-config claude|codex`.

Boolean variables accept `1/0`, `true/false`, `yes/no`, `on/off`.

**Performance:** a 5,000-note vault (20 MB) is indexed in under a second on first start (files are parsed in parallel and written in one transaction). Responses are compressed (brotli/gzip) and carry ETags, so the UI's background refresh usually gets a tiny `304`. Autosaves from one editing session share a single history entry (a new snapshot is taken after 5 minutes, or when an AI or another app touches the note).

**Backups:** the vault folder *is* the backup — notes are plain files. `.mindcrab/index.db` holds the search index and version history; copy it too if you want to keep history. Add `.mindcrab/` and `.trash/` to `.gitignore` if the vault is a git repo.

## Security notes

- Every path from the UI or an AI is normalised; `..`, absolute paths and hidden folders (`.mindcrab`, `.git`, `.obsidian`, `.trash`) are rejected.
- Rendered Markdown is sanitised (ammonia); attachments are served with a sandboxing CSP and `nosniff`.
- HTML artifacts and ```` ```html ```` blocks run in sandboxed iframes with an opaque origin (`Content-Security-Policy: sandbox`): they can't read the session cookie or call the API.
- Share links are random 144-bit tokens; a shared page shows that one note and only the files it links to. Revoke a link, or delete the note, and it stops working at once.
- The browser gets a session of its own, not the token: signing out ends it on the server too, and changing `MINDCRAB_TOKEN` ends all of them. Requests from other websites are refused (over plain http this compares `Origin` with `Host`, so a proxy must pass `Host` on).
- Tokens are compared in constant time and never logged; failed logins are slowed down. Use HTTPS when exposed to the internet.
- MCP clients only get vault access — there is no shell or network tool.

## Development

```sh
cargo test
cargo run -- --vault ./dev-vault
```

The web UI lives in `apps/*/web/` and `web-shared/` (plain ES modules, no build step) and is embedded into the binary at compile time.
The one bundled dependency, CodeMirror, is prebuilt into `apps/docscrab/web/vendor/cm.js`; `web-src/editor/build.sh` rebuilds it.
`web-src/icons.py` adds Material Symbols the UI uses to `web-shared/icons.js`, `web-src/share_css.py` regenerates the share page styles.

## Türkçe hızlı başlangıç

MindCrab, Rust ile yazılmış, kendi sunucunda çalışan Obsidian benzeri bir Markdown not defteri. İçinde MCP sunucusu var. Böylece Claude, Gemini ve Codex gibi asistanlar notlarını **ortak uzun süreli hafıza** olarak kullanabilir.

1. `docker compose up -d` ile başlat ve `http://sunucu:3436` adresine gir. Anahtar `MINDCRAB_TOKEN` içindedir; boş bırakırsan üretilir; `docker compose exec mindcrab crab-app token` ile görürsün.
2. **Ayarlar → Yapay zekâ bağla** bölümünden uç noktayı ve hazır yapılandırmaları kopyala.
3. Anlama göre arama için `MINDCRAB_EMBED_URL` ve `MINDCRAB_EMBED_MODEL` ayarla (Gemini ya da Ollama, yukarıdaki örneklere bak). Böylece "sunucu" araması "Oracle makinesi" geçen notu da bulur.
4. Uygulamayı telefona kur. Açtığın notlar çevrimdışı da okunur; çevrimdışı yaptığın değişiklikler bağlantı gelince kaydedilir.
5. **Ayarlar → Yapay zekâdan gizli** bölümünde istediğin klasörleri gizle (ya da nota `ai: false` yaz). **Bağlantılar** bölümünden her asistana ayrı, klasörle sınırlı ya da onaylı anahtar ver.
6. Asistanlar sohbet başında `memory_overview` ile küçük bir dizin alır (beş konuda yaklaşık 35 token), sonra yalnızca o konuya/projeye ait en ilgili bilgileri ister. Küçük bilgileri `Memory/<Konu>.md` içine tür (kural, karar, düzeltme, tercih…) ve isteğe bağlı anahtarla tek satır olarak kaydeder; aynı anahtarın yeni değeri eskisini silmez, `## History` altına taşır. Yaptıkları her değişiklik notun **Geçmiş** sekmesinde görünür ve geri alınabilir.
7. **Bağlantılar** bölümünde her asistana bir **hafıza profili** seç: *Manuel* (varsayılan, yalnızca istediğini kaydeder), *Her şey onayımla*, *Akıllı* (kurallarını, kararlarını, düzeltmelerini ve yarım işleri kendisi kaydeder; arşivleme onayını bekler) ya da *Otonom*. Tahminler ve çelişebilecek bilgiler her zaman **Onay ve temizlik** sayfasında seni bekler; orada eskimiş olabilecek bilgileri arşivleyebilir ya da "hâlâ doğru" diyebilirsin.
8. Asistan önemli bir aşama bittiğinde ya da iş yarım kaldığında proje için tek satırlık bir **checkpoint** bırakır (yapılan, sıradaki, açık kalanlar). Yeni oturumda projeyi okuyunca ilk bu gelir.
9. **Claude Code / Codex hook'ları:** `mindcrab hook-config claude` çıktısını ayarlara yapıştır, `MINDCRAB_URL` ve bir bağlantı tokenını (`MINDCRAB_HOOK_TOKEN`) ver. Oturum başında küçük dizin ve projenin son checkpoint'i (~100 token) kendiliğinden gelir; "hayır, bundan sonra…" gibi bir düzeltme yazınca asistana kaydetmesi hatırlatılır. Sıradan mesajlara hiçbir şey eklenmez.
10. Kişiler `Memory/People/<Ad>.md` notlarında tutulur (takma adlar `aliases` ile); kasanın kökündeki `Sözlük.md` (`- auth = kimlik doğrulama`) hafıza aramasında eşanlamlıları birleştirir.

**1.0 ile gelenler:** yazarken biçimlenen editör (`/` menüsü), durum çipli akıllı tablolar, tablodan grafik, notun içinde canlı görünen HTML tasarımlar (Claude Design çıktıları gibi), yorumlar ve öneriler (yapay zekâ da yorum/öneri bırakabilir), not ikonu ve kapak, sekmeler, salt okunur paylaşım linki, Word/PDF/HTML dışa aktarma ve yapay zekâ bir notu değiştirince anında güncellenen sayfa. Eski MCP bağlantıları aynen çalışır.

Notlar düz `.md` dosyalarıdır. Var olan bir Obsidian kasasını da bağlayabilirsin, dışarıdan yapılan değişiklikler canlı olarak algılanır.

## License

MIT. Bundled: [Material Symbols](https://github.com/google/material-design-icons) (Apache-2.0), [Roboto Flex](https://github.com/googlefonts/roboto-flex) (OFL-1.1, see `web-shared/fonts/OFL.txt`), [KaTeX](https://katex.org) (MIT) and [Mermaid](https://mermaid.js.org) (MIT) and [CodeMirror](https://codemirror.net) (MIT) — licenses in `web/vendor/`.
