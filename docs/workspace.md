# MindCrab workspace layout

One repository, one Cargo workspace. Each feature lives in its own folder, can be
reviewed on its own and builds into its own small app. `apps/mindcrab` puts every
feature together into the full MindCrab, which is what the Docker image
`ghcr.io/mustafabayramguven/mindcrab` and the default `docker-compose.yml` run.

## Where things are

| Folder | What it holds |
| --- | --- |
| `crates/crab-core` | Vault files, Markdown parser and renderer, SQLite index (`IndexHook`), file watcher, the core `App` |
| `crates/crab-formats` | Frontmatter queries (`bases`), writing guides |
| `crates/crab-tasks` | Task syntax parser and line editor (calendar and tasks) |
| `crates/crab-collab` | Comments, suggested edits, share links, section edits, HTML artifacts |
| `crates/crab-http` | Shared HTTP pieces: auth, rate limiter, ETag, SSE, static assets, app switcher, vault file serving (`files`), and the `Host` trait |
| `apps/intcrab` | AI memory, MCP server (HTTP and stdio), review queue, activity and undo, connections, semantic search |
| `apps/daycrab` | Calendar UI (`web/calendar.js`) and the standalone calendar app |
| `apps/canvascrab` | JSON Canvas board (`web/canvas.js`, `canvas_path`/`read_canvas`/`write_canvas`) |
| `apps/docscrab` | Docs features: `api` (comments, suggestions, tables, artifacts, shares, export), `export`, `web/docs.js` |
| `apps/socialcrab` | YouTube, Instagram and TikTok stats into smart tables (`api` routes, one background thread; guide: `docs/sosyal.md`) |
| `apps/mindcrab` | The full app: notes UI and REST API, and it mounts the feature code above |
| `web-shared/` | CSS, fonts, icons and i18n used by every app |

So a calendar change shows up under `apps/daycrab/web` and `crates/crab-tasks`, a docs
change under `apps/docscrab` and `crates/crab-collab`, and so on.

## Shared code, not copies

Feature crates write their HTTP handlers against `crab_http::Host` (anything that can
hand out the vault `App`). The same handlers then serve both the full app and the
feature's own binary:

- docs: `docscrab::api::{routes, event_routes, public_routes}`
- MCP over HTTP: `intcrab::server::mcp_routes`
- vault files with streaming, `Range` and sandboxed SVG/HTML: `crab_http::files::file`
- social stats: `socialcrab::api::{routes, public_routes}` (state implements `SocialHost`)

The full app's web UI is served from the feature folders too (`apps/mindcrab/src/web.rs`),
so `calendar.js`, `canvas.js` and `docs.js` exist once.

Still duplicated, to be moved next: the task REST handlers (full app and DayCrab) and
the canvas handlers (full app and CanvasCrab).

## Apps

| App | Port | Index database | Env prefix |
| --- | --- | --- | --- |
| `mindcrab` (full) | 3436 | `<vault>/.mindcrab/index.db` | `MINDCRAB_*` (unchanged from 1.4) |
| `intcrab` | 3437 | `index.db` | `CRAB_*`, plus the `MINDCRAB_MCP_*`, `MINDCRAB_MEMORY_*`, `MINDCRAB_EMBED_*` options |
| `daycrab` | 3438 | `daycrab.db` | `CRAB_*` |
| `canvascrab` | 3439 | `canvascrab.db` | `CRAB_*` |
| `docscrab` | 3440 | `docscrab.db` | `CRAB_*` |
| `socialcrab` | 3441 | `socialcrab.db` | `CRAB_*`, plus the `MINDCRAB_SOCIAL_*`, `MINDCRAB_YT_*`, `MINDCRAB_IG_*`, `MINDCRAB_TIKTOK_*` options |

All apps work on the same Markdown files. What lives only in a database (comments,
suggestions, share links, activity) belongs to the app that wrote it: comments made in
the full app don't show in a standalone DocsCrab, and the other way round.

## Commands

```sh
cargo test --workspace --locked            # everything
cargo test --locked -p daycrab             # one app
MINDCRAB_VAULT=~/Notes cargo run -p mindcrab      # full app
CRAB_VAULT=~/Notes cargo run -p daycrab -- serve  # calendar alone

docker compose up -d                                # full app
docker compose --profile features up -d daycrab     # plus a feature app alone
```

## CI

`.github/workflows/ci.yml` runs one lint job (fmt, clippy, JS syntax), then one test job
per app plus one for the shared crates, then builds one image per app
(`ghcr.io/<owner>/<app>`). Tags attach a static Linux binary of every app to the release.
