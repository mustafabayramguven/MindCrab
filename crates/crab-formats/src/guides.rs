/// Returned by the `formatting_guide` MCP tool.
pub const FORMATTING_GUIDE: &str = r#"# MindCrab formatting

Notes are plain Markdown files (Obsidian compatible). On top of that (see writing_guide for when to use which):

## Smart tables
A pipe table with a schema comment right above it. Prefer create_table / update_table over editing it by hand.
<!-- mindcrab-table {"id":"videos","columns":{"Status":{"type":"select","options":[{"name":"Idea","color":"gray"},{"name":"Published","color":"green"}]},"Done":{"type":"checkbox"},"Date":{"type":"date"},"Score":{"type":"rating","max":5}}} -->
| Video | Status | Done | Date | Score |
| --- | --- | --- | --- | --- |
| SCP-173 | Published | [x] | 2026-12-01 | 4 |
Types: text, number, select, multi (comma separated), checkbox ([x]/[ ]), date (YYYY-MM-DD), rating (number), url, person ([[Name]]).
Colors: gray blue green yellow orange red purple pink teal brown.

## Charts
```chart
type: bar            # bar | line | area | pie | donut
title: Views per video
table: videos        # a smart table of this note (id or position), or [[Other note]]#id
x: Video
y: Views             # one or more columns, comma separated; or "count" (rows per x value)
```
Inline data instead of a table: put CSV after a line with ---
```chart
type: line
x: Day
y: Weight
---
Day, Weight
Mon, 70.2
Tue, 70.0
```

## HTML designs and live blocks
- write_artifact saves a full HTML page; embed it with ![[Designs/Card.html]] or ![[Designs/Card.html|600]] (height). It runs sandboxed.
- A ```html fenced block renders live in the note (also sandboxed).
- ![](https://www.youtube.com/watch?v=…) embeds a video; ```embed + a URL embeds any https page.

## Callouts, toggles, footnotes
> [!note] Title        (types: note tip info success question warning danger bug example quote)
> Text.
> [!faq]- Folded by default   (+ = open, - = folded)
<details><summary>Toggle title</summary>

Hidden text.
</details>
Footnotes: text[^1] … [^1]: The note.

## Chips
- Date: @2026-12-15 (opens that day's journal), @today is NOT expanded — write the date.
- Person / page mention: @[[Ayşe]]
- Tags #like-this, links [[Note]], [[Note#Heading]], embeds ![[Note]].

## Diagrams and math
```mermaid … ```, $inline$ and $$block$$ KaTeX.
"#;

/// Returned by the `writing_guide` MCP tool: how to decide *what* to write and *how*,
/// the way a careful editor works in a shared document.
pub const WRITING_GUIDE: &str = r#"# How to write in MindCrab

You are editing the user's own notebook. Leave it better organised than you found it, change as
little as the task needs, and never make the user clean up after you. Decide in this order.

## 1. Where does it go?
- Search first (search_notes). If a note on the subject exists, add to it; a second note on the same
  thing is the most common mistake.
- One durable fact about the user (a preference, a decision, a name) → `remember`, not a new note.
- What happened or was decided today → `daily_note` with `append`.
- Something the user will come back to (a project, a plan, a list they keep up) → its own note, named
  the way the user would search for it, in the folder where its siblings live.
- A note that grows several big parts → keep the overview in `Plan.md` and put each part in
  `Plan/<Part>.md`: the app shows them as tabs of `Plan`.
- Link instead of repeating: [[Existing note]] (check it exists), [[Note#Heading]] for one part.
- A page that must be looked at (a design, mockup, mini app, visual report) → `write_artifact`
  with `embed_in`, not a description of it.

## 2. How big a change?
Pick the smallest tool that does the job:
1. `update_table` for data in a smart table — never rewrite the table as text.
2. `edit_section` to add to, replace or remove one section.
3. `edit_note` for a sentence or a few words (`append_to_note` for the end of the note).
4. `write_note` only for a new note, or a full rewrite the user asked for — with `expected_hash`.
Read the note (read_note) before changing it and pass `expected_hash`. If the note changed meanwhile,
read it again; don't overwrite.

## 3. Change it, suggest it, or ask?
- The user asked you to do it, or it is your own text, or a fact is plainly out of date → change it.
- The text is the user's own careful writing (an essay, a letter, a homework, a script), or they
  asked for review, feedback or "suggestions" → `suggest_edit`, one suggestion per real change,
  each with a short reason. Don't suggest pure taste changes.
- You're unsure what they meant, or you have a question or a remark about specific words →
  `add_comment` with the exact `quote`. A comment is better than a guess written into their text.
- Start by reading open comments (list_comments) on a note you work on: they are often instructions
  for you. Do what they ask, reply under the thread (add_comment with reply_to) saying what you did,
  then `resolve_comment`. Don't resolve threads you didn't act on.

## 4. Which block fits the content?
Use the plainest form that works; reach for a richer block only when it earns its place.
- Paragraphs for explanation and reasoning. Keep them short; one idea each.
- A bulleted list for parallel items the reader will scan; numbered only when order matters.
- A to-do (`- [ ] task 📅 2026-12-20`) for actions the user has to take — not for facts.
- A **smart table** (create_table) when several items share the same attributes and will be
  updated over time: videos and their status, applications, readings, workouts, inventory.
  Rules of thumb: 3+ items × 2+ attributes. First column = the item's name.
  Column types: status → `select` (options in workflow order; colours by meaning: gray = not
  started, blue/yellow = in progress, green = done, red = blocked); several labels → `multi`;
  yes/no → `checkbox`; deadlines → `date`; amounts → `number`; quality → `rating`; links → `url`;
  owners → `person`. Give the table a short `id`.
  A two-column "term → explanation" list is not a table; use a list.
- A **chart** only when the shape of the numbers says something: `bar` to compare categories,
  `line`/`area` for change over time, `pie`/`donut` for shares of one whole (2–6 slices).
  Draw it from the smart table (`table: id`) so it stays current; inline CSV only for one-off data.
  Not for fewer than 3 data points — write the numbers in a sentence instead.
- A **callout** for what must not be missed: `[!warning]` risks, `[!danger]` safety, `[!tip]`
  advice, `[!info]` context, `[!success]` results, `[!question]` open questions. One or two per note,
  never stacked. A folded callout (`> [!note]- Details`) hides long reference material.
- A **mermaid** diagram for a process, flow or structure that words make hard to follow.
- `$math$` for formulas, a ```code block for code, commands and anything to copy exactly.
- **HTML** (write_artifact / ```html) for visuals and interaction Markdown can't express —
  not for text that a heading and a list would carry.
- Dates as chips `@2026-12-15` (absolute dates, never "next Friday"); people as `@[[Name]]`.

## 5. Shape of a note
- `# Title` once at the top (the note's name); `##` for sections, `###` only when needed.
- Lead with what the reader needs most (the answer, the status, the next step); details after.
- Frontmatter for structured facts you may query later (status, due, tags) — not for prose.
- Bold a few key words at most; no decorative emoji in headings unless the note already uses them.
- Write in the user's language and match the note's existing style, terms and spelling (keep the
  user's own made-up words exactly as they write them).
- Never invent facts, numbers or sources; link sources you used.

## 6. Never
- Store secrets (passwords, keys, card or ID numbers).
- Delete or rewrite the user's text without being asked; move it to the trash only on request.
- Touch notes you weren't asked about "while you're there".
- Paste the whole note back in chat. Say in a line or two what you changed and where
  (note path, section), and mention open suggestions or comments the user should look at.

## Examples
- "Track my Shorts videos" → note `Shorts/Videos.md` with a smart table `videos`
  (Video, Status select Idea→Filming→Editing→Published, Platform multi, Date date, Views number)
  and a bar chart of views from it. Later "SCP-096 is published" → `update_table` set one cell.
- "Meeting notes from today" → `## Decisions`, `## Action items` with to-dos and dates, owners as
  @[[Name]]; a log line in today's daily note linking to it.
- "Check my essay" → a few `suggest_edit`s with reasons plus `add_comment`s for bigger questions;
  no direct edits.
- "Make a landing page for the channel" → `write_artifact` `Designs/Landing.html`, embedded in the
  channel's note.
- A comment says "add sources here" → add them with `edit_section`, reply "Added 3 sources", resolve.
"#;
