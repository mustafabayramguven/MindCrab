# Calendar tasks: line format

MindCrab's calendar is built from ordinary checkbox tasks. The server (`src/tasks.rs`),
the web app and the Android core (`android/core/src/tasks.rs`) all read and write the
same format, so a task made in one place looks the same in the others and in Obsidian.

## A task

```markdown
- [ ] 09:00 - 10:30 Takım toplantısı 📅 2026-12-18 ⏫
```

- **Checkbox**: `- [ ]` open, `- [x]` done (`*`, `+` and `1.` lists work too).
- **Date**: `📅 YYYY-MM-DD` (due). `⏳` scheduled, `🛫` start, `✅` done date, `🔁` recurrence and
  priority marks (`🔺 ⏫ 🔼 🔽 ⏬`) are kept as they are (Obsidian Tasks syntax).
  The day a task belongs to is its due date, else its scheduled date, else the date of
  the daily note it is in (`<daily_dir>/YYYY-MM-DD.md`).
- **Time** (Day Planner style): the text may start with a start time and an optional end
  time: `09:00 Text`, `09:00 - 10:30 Text`, `9:00-10:30 Text`, `18.00 Text`. Separators
  `-`, `–`, `—` with or without spaces; `:` or `.` between hours and minutes.
  When the text does not start with a time, the first time anywhere in the text is the
  start time and there is no end (older notes write `Cuma 18 Ara, 18.00: Deadlift`).
  A time is never part of a longer number or a date (`18.12.2026`, `v1.25`, `3×10`).
- **Text**: the body without the leading time range and without the markers above.
- A task with a date and a time is an *event* on the calendar; one with a date only is an
  all-day item. With no end time, calendars draw one hour.

## Subtasks

```markdown
- [ ] Bitirme projesi 📅 2026-12-20
    - [x] Kaynak taraması ✅ 2026-12-14
    - [ ] Taslak yazımı
        - [ ] Giriş bölümü
    - [ ] Sunum
```

A task line indented deeper than the closest task line above it (a tab counts as 4
spaces) is that task's subtask. Track a stack of `(indent, line)`: for each list item,
pop while the top's indent is `>=` the item's indent; a task item's parent is the top
task left on the stack (if any), then the item is pushed. A non-blank line that is not a
list item (a heading or a paragraph) empties the stack.

- `parent`: the 1-based line number of the parent task (none for top level).
- A subtask without its own date belongs to its parent's day and is shown under the
  parent, not as its own calendar item. A subtask with its own date also shows on that day.
- Progress of a big task = done subtasks / all subtasks (direct children only).

## Writing

When an app rewrites a task (edit), it keeps the indentation, the list marker, the
checkbox and every marker it does not change, and puts the parts in this order:

```
<indent><marker> [<x| >] [HH:MM[ - HH:MM] ]<text>[ ⏳ date][ 🛫 date][ 🔁 rule][ <priority>][ 📅 date][ ✅ date]
```

- New tasks without a target note go under the `## Tasks` heading of the daily note of
  their date (made from the daily template when missing); undated ones into today's.
- A new subtask goes right after its parent's last descendant, indented one level (4
  spaces, or a tab when the parent's own indentation uses tabs) deeper than the parent.
- Deleting a task removes its line; deleting with subtasks removes the whole subtree.
- Edits are sent as the whole note with `expected_hash` (`PUT /api/note`), so a note
  changed elsewhere in the meantime is never overwritten silently.
