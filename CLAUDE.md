# Filmothy

A local mood board. One Rust binary (axum) serves the REST API, an MCP server for assistants, and the browser UI in `src/web/`, which is plain ES modules built into the binary. A board is a folder on disk with an index file. People and assistants work on it at the same time, so every change shows in every open page within a second.

## Where things are

Each layer uses only the ones above it in its list. `evals/architecture.rs` checks this for the server, `evals/web.rs` for the browser. `src/app/` is neither: it puts the apps for macOS and Windows together (`cargo app`).

**Server (`src/server/`)**

| Layer | What it is |
|---|---|
| `src/server/media/` | Files: thumbnails, keyframes, and `src/server/media/render/`, which turns a timeline's `Plan` into pictures and sound through ffmpeg. Knows nothing of boards. |
| `src/server/packs.rs`, `packs/` | The catalogue characters are put together from, with the styles and sheet formats there are (`packs/characters/`), built into the binary. |
| `src/server/board/` | A board on disk and its rules, with no network or threads. `src/server/board/timeline/` has the edits (`ops.rs`), their placing (`place.rs`, `group.rs`) and what must hold (`check.rs`). `src/server/board/character/` has what goes together (`choose.rs`), the user's own styles (`styles.rs`) and the prompt (`prompt.rs`). |
| `src/server/openrouter/` | OpenRouter's API: images, videos, embeddings, signing in. |
| `src/server/app/` | The open board and everything around it, in one `AppState`: sync, search, generating, `src/server/app/timelines/`. |
| `src/server/http/`, `src/server/mcp/` | The two ways in. Both only translate, then call `AppState`. |

**Browser (`src/web/`)**

| Layer | What it is |
|---|---|
| `src/web/lib/` | Pure helpers. |
| `src/web/core/` | Shared state (`state.js`), requests (`api.js`), undo, where items lie (`space.js`), and `hooks.js`: how a lower layer calls a higher one. |
| `src/web/ui/` | Elements, icons, windows, and the one panel that hangs from a button (`popover.js`). |
| `src/web/gpu/` | Draws the board with WebGPU. Each item is a picture (a "card") made in a worker. |
| `src/web/board/` | Elements for the few items in use, the pointer, the view, editing, sync. `kinds.js` is how it reaches each kind of item. |
| `src/web/timeline/`, `src/web/organize/`, `src/web/generate/`, `src/web/home/` | Timelines; tags, zones, pages and search; generating; the home screen. |
| `src/web/character/` | Characters: the card, its window, and generating one. Built on `src/web/generate/`. |
| `src/web/main.js` | Installs everything, in a fixed order. `src/web/debug.js` is `window.filmothy`, for tests and the console. |

## How a request flows

- **A change to an item:** `src/web/board/edit.js` shows it, then sends it to `src/server/http/items.rs`, which calls `AppState` in `src/server/app/items.rs`. That changes the `Board` through `write` (`src/server/app/session.rs`), which saves it and moves the revision on (`src/server/app/clock.rs`).
- **Seeing others' changes:** `src/web/board/sync.js` waits on `/api/sync` for a new revision, then asks for what changed since (`src/server/app/views/`). `src/server/app/watch.rs` notices changes made in the folder itself.
- **Deleting:** the file goes to the board's `.trash/`, a board to the library's (`src/server/board/trash.rs`; `.deleted.json` there says since when). `src/server/app/trash.rs` erases what's been there for 7 days, at the start and every hour. The windows that show it (`src/web/organize/trash.js`, `src/web/home/trash.js`) are both `src/web/ui/trash.js`.
- **An edit to a timeline:** `src/web/timeline/actions.js` and `drag.js` make ops, and `src/web/timeline/edit.js` sends them one batch at a time. `edit_timeline` in `src/server/app/timelines/mod.rs` applies them all or none (`src/server/board/timeline/ops.rs`). Moves show at once in the page by the same rules, copied in `src/web/timeline/group.js` and `model.js`.
- **The preview, playing:** `src/web/timeline/player.js` starts a `Stream` (`stream.js`) with one lane for pictures and one for sound. Each reads `/api/timelines/{id}/live`, made by `src/server/app/timelines/live.rs` and `src/server/media/render/live.rs`. After an edit, `feed.js` holds the playhead until the changed part has come. `quality.js` picks the size.
- **The preview, stopped:** `src/web/timeline/frames.js` asks for single frames and keeps them, by what each frame shows.
- **An export:** `src/server/app/timelines/renders.rs` runs `src/server/media/render/export.rs`. The preview and the export share one mixer (`audio.rs`) and one way of putting a frame together (`compose.rs`).
- **Generating:** `src/web/generate/jobs.js` shows a placeholder (an item of the kind `making`, only in the page) and asks the server, which keeps it as the `job` of a generation (`src/server/app/generate/jobs.rs`) until what's made takes its place.
- **An assistant's call:** `src/server/mcp/tools/` lists the tools, `src/server/mcp/args/` what they take (the `///` there are what assistants read), `calls.rs` and `timeline.rs` run them, `present.rs` shapes the reply.

## Building and testing

The build downloads the ffmpeg it runs with (`build.rs`), and the tests use that one too. `FILMOTHY_FFMPEG_DIR=<folder>` builds with another. The binary holds a copy of `src/web/`, served under `/v/<version>/` (`src/server/http/ui.rs`): build again after changing the UI.

```sh
cargo build && cd tests/ui && FILMOTHY_BIN=../../target/debug/filmothy node run.js zones timeline-play   # some browser suites
cargo test --test timelines --test props      # the board's rules, on random edits
cargo test --test architecture --test web     # the structure of the code
cargo test --test timeline --test agent_timeline   # exports, and assistants' edits
cargo test api                                # REST and MCP
cargo test                                    # everything
cargo test --release --test preview -- --ignored   # what the preview costs, on a quiet machine
```

`cargo app` makes the app with a window of its own (`src/server/window/`), for the computer it runs on: `Filmothy.app` on a Mac with Apple Silicon; on Windows a folder with `Filmothy.exe`, which needs the Visual Studio Build Tools (C++) to build and WebView2 to run (part of Windows 11).

A release has the apps only; the server is built from source. To make one, change the version in `Cargo.toml` and push to `main`: when a version has no tag yet, `.github/workflows/release.yml` builds the app on macOS and Windows, checks that its window opens, tags the commit and publishes both. It runs no other tests: run them before. What the release says is `.github/release-notes.md`.

The suites that measure motion can fail while the machine is busy. Run one again alone before looking for a bug.

## Rules

- `INVARIANTS.md` says what must always hold and which test shows it. Change them together.
- Tests are in `tests/`, never in `src/`. A failure found on random input becomes a test of its own.
- It runs on Windows too: move a board's files with `move_to`, and take real paths from `real_path` (`src/server/board/names.rs`).
- One way of doing each thing: no fallbacks, no second path kept for later.
- Comments only for a why the code can't show. Change or delete them with the code.
