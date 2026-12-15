# Changelog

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
