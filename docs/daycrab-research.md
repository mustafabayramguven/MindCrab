# DayCrab redesign: what people love in planner, task and habit apps (research, Dec 2026)

Sources are linked inline. Caveat: several habit-psychology posts are written by indie app makers promoting their own apps. They are marked "(vendor)" and treated as anecdote, not proof.

## (a) Creating tasks fast
- **Natural-language quick add that highlights what it parsed.** Todoist highlights "tomorrow 4pm", "every 3 months", "in 5 days" or "someday" inline as you type. Tapping the highlight undoes it, so "monthly report" doesn't become a recurring task. Todoist's date parsing **doesn't support Turkish** yet, which leaves a gap DayCrab can fill ([Todoist help](https://todoist.com/help/articles/205325931)).
- **Parsed words are removed from the title.** Fantastical's "signature feature" fills the time, place and reminder fields and strips those words out of the event name ([andersnoren.se](https://andersnoren.se/gear/software/fantastical-review/)).
- **Capture without choosing a place.** Things' Magic Plus can be dragged to drop a task exactly where you want it ([MacStories](https://www.macstories.net/reviews/things-3-beauty-and-delight-in-a-task-manager/)). TickTick lets you send tasks to an Inbox with no date and set defaults for new tasks ([Android Authority](https://www.androidauthority.com/keep-coming-back-to-ticktick-3719344/)). Structured's quick entry and drag-to-reschedule "feel natural on a phone" ([Lifestack](https://lifestack.ai/blog/structured-app-review)).
- **Quick add straight from the widget.** Todoist has a 1x1 Quick Add widget, a + button on its list widget and voice capture ("Ramble") ([Todoist widget help](https://todoist.com/help/articles/206408179)).
- **Breaking a brain dump into steps.** Tiimo turns a brain dump into tasks with steps and time estimates, and the estimates stopped the reviewer from overcommitting ([TechRadar](https://www.techradar.com/computing/websites-apps/timo)).

## (b) Widgets
- **Checking tasks off without opening the app is what users ask for most.** Todoist completes a task when you tap its circle, but not in Compact mode ([help](https://todoist.com/help/articles/206408179)). Structured checks off tasks *and subtasks* from its widget and has a separate "Subtasks of current or next task" widget ([Structured help](https://help.structured.app/en/articles/330498)). Habitify users complain that its widget holds only one habit and opens a log screen. They ask for "multiple items, direct check-offs, instant updates, flexible sizing" ([Habitify feedback](https://feedback.habitify.me/p/feature-request-a-proper-tasks-widget-with-multi-check-in)). SlashGear marks non-interactive habit widgets as a drawback, and Loop has only one interactive widget out of six ([SlashGear](https://www.slashgear.com/1232500/the-best-android-widgets-for-tracking-habits)).
- **Several focused widgets beat one widget that does everything.**
  - TickTick: list, calendar, habits, countdown, add, and a habit heat map ([Lifestack](https://lifestack.ai/blog/ticktick-widgets)).
  - Loop: Checkmark, Frequency, Strength, History and Streak ([uhabits](https://github.com/iSoron/uhabits/discussions/689)).
  - Structured: Timeline, Inbox, Single task and Subtasks.
- **One emotional signal, not a dashboard.** Duolingo's widget shows only the streak and whether it is at risk. Duo looks more panicked as midnight nears and relaxed once the lesson is done. Half of widget users have a streak of 6+ months, retention is better, and learners rated the widget about as effective as push notifications ([Duolingo blog](https://blog.duolingo.com/widget-feature)).
- **Widgets must never be stale.** Google's Tier 3 ("low quality") list includes a widget that "does not update after an action in the widget or app" or crops its content. Tier 1 requires resizing (2x1 plus at least two of 1x1, 2x2, 4x2, 4x4), a list that scrolls and shows more items at larger sizes, dynamic and dark colors, the system corner radius, loading and error states on the widget itself, and the system launch transition ([widget quality](https://developer.android.com/develop/adaptive-apps/quality-guidelines/widget-quality)). Stale or broken widgets are a common complaint across TickTick, Habitify, Asana and others ([Habitify troubleshooting](https://intercom.help/habitify-app/en/articles/12448569-troubleshooting-widget-did-not-update-changes-on-habit), [Samsung community](https://eu.community.samsung.com/t5/galaxy-s25-series/ticktick-widgets-stopped-working/td-p/13471353)).
- **Interactive habit widgets.** Streaks lets you complete habits from Home Screen and Lock Screen widgets and auto-completes some from Health data ([App Store](https://apps.apple.com/us/app/streaks/id963034692)).

## (c) Streaks: when they motivate and when they punish
- **Lower the bar for what counts as a day.** When Duolingo let a single lesson count instead of the full daily goal, D14 retention rose 3.3%, learners on a streak rose 10.5%, and 7+ day streaks rose more than 40% ([Duolingo](https://blog.duolingo.com/improving-the-streak)). Letting users choose their own streak goal and the wording "commit to my goal" "significantly increased retention" ([Lenny's](https://www.lennysnewsletter.com/p/duolingo-streaks)).
- **Celebrate milestones like a game "power-up"**, with careful timing and a share card ([Duolingo](https://blog.duolingo.com/streak-milestone-design-animation)).
- **A score that rises and falls instead of a counter that resets.** Loop's habit strength is exponentially smoothed. A short break barely dents a high score, a perfect daily habit reaches about 80% after a month, and skipped days neither change the score nor break the streak ([uhabits](https://github.com/iSoron/uhabits/discussions/689)). In Lally 2010, one missed day didn't hurt habit formation, and automaticity took 18 to 254 days (median about 66) ([Indie Hackers, vendor](https://www.indiehackers.com/post/what-if-missing-one-day-on-a-streak-doesnt-actually-matter-rebuilt-my-tracker-around-the-2010-paper-everyone-mis-cites-47370cddb4)).
- **What makes streaks punishing.**
  - Resetting to zero triggers the "what-the-hell" effect: after one miss, people quit ([dev.to, vendor](https://dev.to/eastkap/the-hidden-psychology-of-why-we-abandon-habit-apps-and-what-actually-works-36g6)).
  - Breaking a streak can feel "worse than never starting" ([habitdoom, vendor](https://habitdoom.com/blog/streak-anxiety-habit-trackers)).
  - People game the counter with minimal effort, and freeze up-sells feel like pay-to-win ([Android Authority](https://www.androidauthority.com/reasons-give-up-duolingo-streak-3543009)).
- **Forgiving alternatives.**
  - Habitica: lost HP regenerates.
  - Done: partial credit, e.g. 23 of 30 completions.
  - Way of Life: a calendar log with no chain.
  - Habitica's gamification overwhelms some users, and its paid gems annoy others ([ChoosingTherapy](https://www.choosingtherapy.com/habitica-app-review/)).
- **Few habits on screen and a single tap or hold to complete.** Streaks' cap of six habits per page and its tap-and-hold completion are core to why it won an Apple Design Award ([MacStories](https://www.macstories.net/reviews/streaks-3-review/)).

## (d) Big tasks, subtasks and progress
- Things shows checklists in full on the task card and gives projects a progress indicator ([MacStories](https://www.macstories.net/reviews/things-3-beauty-and-delight-in-a-task-manager/)).
- Structured's widget lets you check off each subtask individually, which DayCrab's current widget can't do reliably ([Structured help](https://help.structured.app/en/articles/330498)).
- People keep asking for "X of Y subtasks" progress bars in Asana, ClickUp and NirvanaHQ ([Asana forum](https://forum.asana.com/t/subtask-progress-indicator-bar/33057/7)).

## (e) Timeline and day view
- Structured is called "the clearest daily view of any planner", with the whole day at a glance. It helps people with ADHD and time blindness because time feels concrete. Its widgets show what is running now and what comes next ([Lifestack](https://lifestack.ai/blog/structured-app-review), [Structured help](https://help.structured.app/en/articles/330498)).
- Tiimo pairs a visual timeline with icons, colors and time estimates ([TechRadar](https://www.techradar.com/computing/websites-apps/timo)).

## (f) Why people quit
In order of share of complaints ([Unstar 2026](https://unstar.app/id/blog/productivity-app-reviews-what-power-users-complain-about-2026)):
1. Slowness and input lag (21%)
2. Paywalls (18%)
3. Sync problems and data loss (15%)
4. Unwanted redesigns (12%)
5. Missing features, such as useful widgets and recurring tasks (10%)
6. Weak mobile apps (8%)
7. Too much complexity (6%)

Other reasons:
- Stale widgets.
- A streak that resets to zero after one miss.
- Gamification overload (Habitica).

## Glance constraints (official docs)
- **Sizes.** Use `SizeMode.Responsive(setOf(...))`: one layout per size, better performance and smoother resizing. `Exact` rebuilds on every resize and can make the UI jump ([Build UI](https://developer.android.com/develop/ui/compose/glance/build-ui)).
- **Lists.** `LazyColumn` becomes a `ListView` with the usual RemoteViews collection limits. Give each item an `itemId` so the scroll position survives updates on Android 12+. Snap scrolling needs Remote Compose (Glance 1.3.0-alpha, compileSdk 37).
- **Checkboxes.** `CheckBox`, `Switch` and `RadioButton` are native on Android 12+ and backported by Glance. You own the state: save it in the callback, then call `update()`. Only system fonts are allowed.
- **Actions** ([User interaction](https://developer.android.com/develop/ui/compose/glance/user-interaction)).
  - `actionRunCallback<T>()` with `ActionParameters` runs in an async BroadcastReceiver, so slow work should be handed to a Worker.
  - Then call `MyWidget().update(ctx, id)`.
  - Use `actionStartActivity` rather than starting an activity from a lambda, because trampolines are blocked on Android 12+.
- **Animation.** There is no arbitrary animation API in Glance. What you get:
  - the native checkbox state change;
  - a re-render on update;
  - the launcher's launch transition, which needs `@android:id/background` on the root (Glance sets it for you) and no broadcast trampoline ([Enhance](https://developer.android.com/develop/ui/views/appwidgets/enhance));
  - swapping between pre-drawn images per state, as Duolingo does with Duo's moods.
- **Versions.** Glance 1.2.0 is the stable release; it adds generated previews (`providePreview` / `setWidgetPreview`) and makes lambda callbacks stable, with minSdk 23. 1.3.0-alpha02 adds Remote Compose ([releases](https://developer.android.com/jetpack/androidx/releases/glance?hl=en)).

## Concrete feature list for DayCrab (prioritized)
**P0: fix the basics**
1. **Optimistic check-off in the widget.** A `CheckBox` with a stable `itemId` writes the state into Glance state immediately and re-renders. A Worker then makes the Rust core edit the Markdown `- [ ]` line. The widget updates right away, then again when the app or file changes, which meets the "no stale widget" rule.
2. **Line-anchored task IDs.** Use a hash of date + line number + text, and re-match by text if the line moves, so a checkbox tap always hits the right line, subtasks included. This is the likely cause of "can't tick subtasks in the big widget".
3. **Per-size layouts (`SizeMode.Responsive`).**
   - 2x1: next task plus streak.
   - 2x2: progress ring and 3 tasks.
   - 4x2: list.
   - 4x4: list with subtasks expanded, plus a mini timeline.
   - Max width/height so larger sizes don't add empty space.
4. **Subtasks in the widget.** Each parent row shows "2/5" and a thin progress bar. Tapping the chevron (`actionRunCallback` that toggles an expanded key) shows the indented child checkboxes. Ticking the last child offers to complete the parent.
5. **Quick-add widget button.** It opens a translucent capture activity via `actionStartActivity`, with the keyboard up and the cursor ready. Also a 1x1 "+" widget and a voice option.
6. **Turkish and English natural-language parser in Rust.** Handles "yarın 9'da", "her pazartesi", "3 gün sonra", "akşam", "p1", "#proje". Show highlight chips, tap a chip to undo it, strip parsed words from the title, and write Markdown such as `- [ ] Title 📅 2026-12-21 ⏰ 09:00 🔁 weekly`.
7. **Loading, error and empty states on the widget itself.** Empty state: "Day is clear, add something". Include a manual refresh, dynamic color with dark mode, the system corner radius and a generated preview.

**P1: make it pleasant**
8. **"Today" header** with the date, "3/7 done" and a progress ring drawn as a pre-rendered image for each 10% step.
9. **Big-task card.** A Things-style checklist inline in the app, the progress bar, and drag to reorder subtasks (Compose).
10. **Completion feedback in the app.** Strike-through, haptic, a short Compose animation, and the row sliding into "Done". In the widget, the state change plus a swap to a "done" image.
11. **Mood images for streak state (Duolingo).** A crab icon set: calm (done), neutral, worried after 18:00 if not done, and celebrating on milestones. Swap images per state instead of animating.
12. **Forgiving streaks.**
    - Count the day once one habit or task is done (user-tunable).
    - Two "rest days" or freezes per month that earn back, with no up-sell.
    - Weekly targets ("3x/week").
    - A missed day shows a supportive message, never a red "streak lost".
13. **Habit strength score** (Loop-style exponential smoothing) next to the streak, so a miss lowers the score instead of zeroing it. Add a history heat map widget at 4x2.
14. **Milestone celebration in the app** at 7, 30, 100 and 365 days: a full-screen Compose animation and a share card.
15. **Timeline day view** (Structured/Tiimo): a vertical hour column, colored blocks with icons, a "now" line, drag to resize or move, inbox tasks dragged into slots, and time estimates.
16. **"Now / Next" widget**: the current block with its time left and the next block, with check-off. The time left updates through scheduled updates.

**P2: depth**
17. **Templates and routines**, e.g. a "Morning" block with child steps, inserted into the day's note with one tap.
18. **Recurring tasks** that regenerate in the next daily note, with an option to repeat from the completion date (TickTick).
19. **Carry over open tasks** from yesterday's note with one tap, plus a widget badge "2 overdue".
20. **Negative habits** ("no sugar"): avoiding the habit keeps the streak, a slip is logged.
21. **Count and partial habits** (water 5/8) with +1 from the widget, no dialog.
22. **Cap the habit widget at about 6 items**, with paging in the app (Streaks).
23. **Performance budget**: cold start under 300 ms to quick add, everything local-first in Markdown, and sync never blocking input. Slowness is the #1 reason people quit.
24. **Keep the app focused.** Keep DayCrab small and single-purpose, and avoid gamification overload (Habitica's lesson).
