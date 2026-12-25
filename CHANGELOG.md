# Changelog

## Unreleased

**Security and reliability.** The result of a full review of the code.

- **Sign-in:** the browser gets its own session instead of the token in a cookie. Signing out ends it on the server, changing `MINDCRAB_TOKEN` ends all of them; a browser that is signed in now stays signed in. Requests that change something are refused when they come from another website. Generated tokens are no longer written to the log (`docker compose exec mindcrab crab-app token` prints yours). New `MINDCRAB_TRUSTED_PROXIES`.
- **Shares** show only files the note really links to, end when the note is deleted, and never include the content of private notes embedded in them.
- **Hidden from AI** now holds in every place: embeds, links, counts, history, tables, semantic search and error messages. Hidden notes are not sent to the embeddings provider.
- **Canvas:** a board that was changed elsewhere, or could not be loaded, is no longer overwritten; making a board with a name that exists doesn't empty it. `GET /api/canvas` returns `{path, content, hash}`, `PUT` takes `expected_hash`.
- **Smart tables:** a `|` always ends a cell, also between backticks (as in GitHub Markdown); unknown column types are text, ratings go up to 20.
- **Web app:** links from other sites can't create notes without asking. Offline copies are dropped after 30 days without reaching the server.
- **DayCrab, CanvasCrab, DocsCrab and IntCrab on their own:** the calendar, text and note cards, sharing, images and the connection page work again.
- **TideCrab:** sign-in with a platform is tied to the browser that started it; tokens and keys are kept out of error messages.
- **Android:** only `https://` server addresses (plain `http://` just for the phone itself, `127.0.0.1`); a wrong year or a huge repeat interval no longer freezes or crashes the app; release builds without a signing key stay unsigned. The server token is encrypted with a key from the phone's keystore (signed-in phones stay signed in), and release builds leave out unused code.

**Connections for your own devices.** A connection limited to folders can now be allowed to see hidden notes (`ai: false`, `.mcpignore`) in those folders, so an app of yours can file private data that no AI connection can read. Off by default, also for existing connections.

**TideCrab, social stats as a separate app.** YouTube, Instagram and TikTok numbers from the official APIs, written into smart tables: `Sosyal/Videolar.md` (one row per video or post), `Sosyal/Hesaplar.md` (accounts) and `Sosyal/Geçmiş.md` (one row a day, with charts). Optional: MindCrab doesn't include it and works the same without it. TideCrab writes into MindCrab through MindCrab's MCP endpoint with a connection key you make in Settings > Connections, limited to the `Sosyal` folder, so it can't read or change any other note; it checks the note's hash before each write, so your own edits and columns are kept. Own login page (port 3441), read-only platform scopes, tokens refreshed automatically and kept in its data folder (0600). About 7 MB of memory idle, 9 MB after fetching 200 videos. Image `ghcr.io/<owner>/tidecrab`, compose profile `stats`. Setup guide in Turkish: `docs/tidecrab.md`.

**TideCrab: Instagram through Facebook Login.** New Meta apps only offer Facebook Login ("Unified login"), so `TIDECRAB_IG_TOKEN` now also takes an `EAA...` token (a system user's never-expiring token): TideCrab reads it from graph.facebook.com, finds the Instagram account from the token's Facebook pages (or `TIDECRAB_IG_USER_ID`), skips refreshing it, and writes the same notes as before. A missing permission is named once on the page and in the log, and insight calls are skipped without `instagram_manage_insights`. A new token in `.env` now replaces the stored one. Guide: the new Meta steps (portfolio, Instagram Tester, configuration, system user token).

**TideCrab: everything the official APIs give.** New notes `Sosyal/Günlük.md` (each platform's own daily report), `Kitle.md` (country, city, age/gender, device, OS, subscribed or not), `Trafik.md` (traffic source, playback location, sharing service), `İzleyici tutma.md` (retention curve of the newest videos) and `Hikayeler.md` (Instagram stories, kept 180 days). `Videolar.md` and `Hesaplar.md` gain watch time, average view, percent viewed, completion and skip rates, followers gained/lost, profile views, engagement, dislikes, playlist adds and 28-day totals. YouTube asks per video and, with `TIDECRAB_YT_REVENUE=1` (Partner Program), revenue. New TikTok business module (Accounts API, `TIDECRAB_TTB_*`, needs TikTok's approval; built from the public docs, not yet tried against the real API) that replaces the public TikTok API when it works. Refused metrics fall back to smaller sets with a note instead of failing. Memory measured with fake APIs: 3-7 MB idle, 11-16 MB fetching 200 items per platform, 26-35 MB at 1000 items with 200 retention curves; compose limits the container to 64 MB.

**Workspace.** The code is now a Cargo workspace (`docs/workspace.md`): shared crates (`crab-core`, `crab-formats`, `crab-tasks`, `crab-collab`, `crab-http`) and one folder per feature (`apps/intcrab` AI memory and MCP, `apps/daycrab` calendar, `apps/canvascrab` canvas, `apps/docscrab` docs). `apps/mindcrab` is still the whole MindCrab with the same web UI, API, MCP and `MINDCRAB_*` settings; `docker compose pull && docker compose up -d` keeps working as before. Each feature also builds and ships as its own small app (CI tests each one and builds `ghcr.io/<owner>/<app>`; `docker compose --profile features` runs them).

A calendar that works like a calendar. Tasks stay plain Markdown lines (spec: `docs/calendar-tasks.md`, shared with the Android app).

- **Times:** `- [ ] 09:00 - 10:30 Meeting 📅 2026-12-18` is an event from 9:00 to 10:30 (also `9:00-10:30`, `18.00`, en/em dashes); without a leading time the first time in the text is the start (`Cuma 18 Ara, 18.00: Deadlift`). Dates (`18.12.2026`), versions (`v1.25`) and sets (`3×10`) are never times. Task text no longer includes the leading time.
- **Subtasks** by indentation (tabs count as 4 spaces; a heading or paragraph ends the list). Big tasks show progress (`3/5`); a subtask without its own date belongs to its parent's day.
- **Web calendar:** Day, Week, Month and Schedule (next 30 days, with overdue items) views, remembered per device; narrow screens start in Day. Week/Day have an all-day row, a 24-hour grid, side-by-side overlapping events and a red “now” line. Click an empty slot (or drag across it) or press **c** to add an event; click an event to edit its title, date, all-day/time, priority and done state, open its note, tick or add subtasks, or delete it (optionally with its subtasks). Drag events to another day or time, drag the bottom edge to change the end (long press on touch screens); drop on the all-day row to remove the time. Shortcuts: **t** today, **d / w / m / a** views, **← / →**. Done items are struck through, overdue ones marked red, colours follow the note (daily notes use the theme colour).
- **API:** `GET /api/tasks?from=&to=` (inclusive, by the task's day) and every row has `time`, `end`, `parent` and `date`. `POST /api/tasks` takes `start`, `end`, `priority` and `parent: {path, line, raw}` (a subtask after the parent's last descendant); dated tasks without a note go under “Tasks” in **that day's** daily note. New: `POST /api/tasks/edit` (`text`, `due`, `start`, `end`, `priority`, `done`; `""` removes a field) and `POST /api/tasks/delete` (`subtree`). Both check `raw` (409 when the line changed) and keep the other markers and the indentation; bad dates/times are a 400.
- MCP `list_tasks` shows the time range.
- Index: tasks gain `start_time`, `end_time`, `parent` (schema 6 — the vault is re-read once on start).

## 1.4.0 — 2026-12-16

Hooks for clients that have them, and a few things borrowed from avenoxbeyin.

- **`mindcrab hook session-start`** (Claude Code, Codex): the tiny memory index and the current project's latest checkpoint, ~100 estimated tokens, once per session and again after context compaction (telling the assistant its earlier reads are gone). Remote over MCP with `MINDCRAB_URL` + `MINDCRAB_HOOK_TOKEN` (connection scope applies) or local.
- **`mindcrab hook prompt`**: silent for ordinary messages; a one-line reminder only when a short message looks like a correction or a lasting preference (Turkish and English cues).
- **`mindcrab hook-config claude|codex`** prints the settings to paste. Hooks never save anything and never fail the client.
- **People:** `remember {person}` → `Memory/People/<name>.md` (`kind: person`, `aliases`); names and aliases resolve to the same note and match in queries.
- **Synonyms:** `Synonyms.md` / `Sözlük.md` at the vault root (`- auth = kimlik doğrulama = login`) widens memory queries.
- **Usage:** facts returned by reads are counted (`memory_usage`, kept across rebuilds); facts shown 10+ times and never confirmed are listed in Review.

## 1.3.0 — 2026-12-16

Memory that looks after itself — within limits the user sets.

- **Memory profiles** per connection: Manual (default), Review everything, Smart, Autonomous. They decide whether the assistant saves on its own and whether new facts, replacements and archiving wait for approval; guesses and possible contradictions always wait. Web: one *Memory* choice replaces the two switches. `MINDCRAB_MEMORY_PROFILE` for the main token and stdio; `MINDCRAB_REVIEW_REMEMBER` / `MINDCRAB_AUTO_CAPTURE` and connections saved by 1.2 keep their meaning.
- **Checkpoints:** `remember` with `checkpoint: {done, next, open, refs}` keeps one short status per project (≤ ~160 tokens, links to the notes); a new one replaces the last, the same one twice is ignored, and a project read opens with it. Only Smart/Autonomous assistants are told to write them, and only after a milestone, a decision or unfinished work.
- **Lifecycle:** remembering a known fact again (also reworded, same numbers) stamps `confirmed=<date>`; `remember {archive: id}` retires a fact under History with a reason; Review lists facts that *may be out of date* (expired, old `temp`, stale checkpoints, unconfirmed `wip`, facts unconfirmed for a year) with *Archive* / *Still true*.
- **Provenance:** `memory_overview {id}` — note, writer, date, last confirmation, key, project, archive reason and the replacement chain.
- **Dedupe:** near-identical facts (≥ 85 % shared words, same numbers in the same order) are confirmed instead of stored again; `memory_review` compares only facts that share a word (5,000 facts: 26 ms, release build).
- **Ranking:** recency counts the last confirmation; with semantic search configured, a query no word matches falls back to the memory note closest in meaning.
- API: `/api/memory/{id}/archive`, `/api/memory/{id}/confirm`; connections take `profile`.
- Index: memory rows gain `confirmed` (rebuilt from the notes automatically), `connections.profile`.

## 1.2.0 — 2026-12-16

Memory that sends only what matters now. Ideas from [avenoxbeyin](https://github.com/avenoxai/avenoxbeyin), done in Rust, deterministically, with no extra service or model.

- **Memory records:** every fact in `Memory/` is one bullet with a kind, optional `key`/`project`/`until` and an Obsidian block id (`^m7f3a2c`). Old lines and hand-written bullets keep working and are never rewritten just by indexing.
- **`memory_overview`** returns a small JSON index by default (measured: 116 characters, ~35 estimated tokens, instead of 2,657 characters with the whole `MEMORY.md` + recent notes + tags, on a test vault with five topics); with `topic`, `project` or `query` it returns the most relevant facts within a token budget (default 400, 5 facts, configurable: `budget`, `limit`, `MINDCRAB_MEMORY_BUDGET`, `MINDCRAB_MEMORY_LIMIT`). `compact:false` gives the previous output unchanged.
- **Delta reads:** `since` = the `rev` of an earlier read returns only added, replaced or removed facts, `{}` when nothing changed. Cursors are bound to the connection's permissions and the topic/project; anything else falls back to a full read.
- **Replacing instead of overwriting:** `remember` with the same `key` (or `supersedes: id`) moves the old fact under `## History`; `history:true` reads it back.
- **No duplicates:** the same fact (case, accents, punctuation and tags ignored) is not stored twice, also not in the approval queue.
- **Ranking:** kind weight (rule 100 … temp 20), query word overlap with Turkish suffix folding, project match, recency (rules and preferences don't age), and the writer.
- **Projects:** project facts never leak into another project's read.
- **Automatic capture**, off by default: a per-connection switch (and `MINDCRAB_AUTO_CAPTURE` for the main token) changes what the assistant is told — save on its own vs. only when asked. Guesses (`kind: inference`) and possible contradictions always wait for approval; Review can now *replace the old fact*. Passwords, keys and card numbers are refused.
- `remember` replies `{"ok":true,"id":"…"}`. All 0.x tool inputs keep working; new inputs are optional.
- Index: new `memory` / `memory_gone` tables (derived from the notes, rebuilt on reindex), `pending_facts.meta`, `connections.auto_capture`.

## 1.1.0 — 2026-12-15

- MCP: `writing_guide` tool — the decisions a careful editor makes in a shared document, for every AI that writes to the vault: where content goes, the smallest change that does the job, when to edit, suggest or comment (and answering the user's comment threads), which block fits (smart table, chart, callout, diagram, HTML artifact), the shape of a note and what never to do. The server instructions tell clients to read it before writing.

## 1.0.0 — 2026-12-15

Docs-style editing on top of plain Markdown files.

- **Live editor** (CodeMirror 6) with formatting that hides away from the cursor, a `/` block menu and a formatting bubble; source and preview modes remain.
- **Smart tables** with typed columns (status/select chips, multi-select, checkbox, date, number, rating, URL, person), sorting, filtering and option colours — stored as Markdown tables plus a schema comment.
- **Charts** (bar, line, area, pie, donut) from a table or inline CSV.
- **HTML artifacts and designs** shown live and sandboxed in notes, in the file tree and full-screen; ```` ```html ```` and ```` ```embed ```` blocks, YouTube/Vimeo embeds.
- **Comments** (threads, replies, reactions, resolve) and **suggested edits** (accept/reject in the note).
- Titled, foldable **callouts**, `==highlights==`, **date chips** and **@mentions**, note **icon and cover**, **outline**, **tabs** for sub-notes.
- **Share links** (public read-only page, expiry, revoke) and **export** to Word, PDF, HTML and Markdown.
- **Live updates** over server-sent events when an AI or another device edits a note.
- MCP: new tools `edit_section`, `read_table`, `create_table`, `update_table`, `list_comments`, `add_comment`, `resolve_comment`, `suggest_edit`, `write_artifact`, `formatting_guide`. The 21 tools of 0.4 are unchanged.
- Database migrations for the new comment, suggestion and share tables (kept across reindexing).
