# Changelog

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
