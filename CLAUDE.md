# Filmothy

A local mood board. One Rust binary (axum) serves the REST API, an MCP server for assistants, and the browser UI in `src/web/`, which is plain ES modules built into the binary. A board is a folder on disk with an index file. Assistants do most of the editing, over MCP; people look on, choose and correct, in the browser. Both work at the same time, so every change shows in every open page within a second.

## Where things are

Each layer uses only the ones above it in its list. `tests/architecture.rs` checks this for the server, `tests/web.rs` for the browser. `src/app/` is neither: it puts the apps for macOS and Windows together (`cargo app`).

**Server (`src/server/`)**

| Layer | What it is |
|---|---|
| `src/server/media/` | Files: thumbnails, keyframes, and `src/server/media/render/`, which turns a timeline's `Plan` into pictures and sound through ffmpeg. Knows nothing of boards. |
| `src/server/packs.rs`, `packs/` | The catalogue characters are put together from, with the styles and sheet formats there are (`packs/characters/`), built into the binary. |
| `src/server/board/` | A board on disk and its rules, with no network or threads. `src/server/board/edit/` has the list of edits assistants make, `pick.rs` how items are chosen (by number or by what they are), `past.rs` what undoing needs. `src/server/board/timeline/` has the edits (`ops.rs`), their placing (`place.rs`, `group.rs`) and what must hold (`check.rs`). `src/server/board/character/` has what goes together (`choose.rs`), the user's own styles (`styles.rs`) and the prompt (`prompt.rs`). |
| `src/server/openrouter/` | OpenRouter's API: images, videos, embeddings, signing in. |
| `src/server/app/` | The boards in use and everything around them, in one `AppState`: sync, search, generating, `src/server/app/timelines/`. |
| `src/server/auth.rs` | Signing in, for a server that asks for it: the username and passcode, and the tokens given for them. |
| `src/server/takes.rs` | Reads what's sent by its schema: anything unknown or of the wrong kind is refused, saying what would do. |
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

- **Which board:** every call of an assistant and every request says its board by id (`board`, `/api/boards/{board}/…`); there's no current one. The id is in the board's folder (`.filmothy-id`, `src/server/board/id.rs`) and never changes; its name is the folder's, for people. `src/server/app/library.rs` finds the folder of an id, wherever it was moved, and gives an id to a folder without one and to a copy. `for_user` and `on_behalf` note the board for as long as the call lasts, and `read` and `write` use it (`src/server/app/session.rs`). A board is read from its folder when it's first asked for, and leaves memory when others need the room: nobody notices either. The page's own is in its address (`/#k3f9x2`, `src/web/core/address.js`).
- **A change to an item:** `src/web/board/edit.js` shows it, then sends it to `src/server/http/items.rs`, which calls `AppState` in `src/server/app/items.rs`. That changes the `Board` through `write` (`src/server/app/session.rs`), which saves it and moves the revision on (`src/server/app/clock.rs`).
- **Seeing others' changes:** `src/web/board/sync.js` waits on `/api/sync` for a new revision, then asks for what changed since (`src/server/app/views/`). `src/server/app/watch.rs` notices changes made in the folder itself.
- **A file from the user's computer:** `sendFile` in `src/web/core/api.js` sends it in parts of 8 MB to `/images`, as a proxy on the way may refuse more in one request (Cloudflare: over 100 MB). `src/server/app/uploads.rs` puts them together in the board's `.incoming`. Only the server knows how large a file may be (`MAX_UPLOAD`).
- **Deleting:** the file goes to the board's `.trash/`, a board to the library's (`src/server/board/trash.rs`; `.deleted.json` there says since when). `src/server/app/trash.rs` erases what's been there for 7 days, at the start and every hour. The windows that show it (`src/web/organize/trash.js`, `src/web/home/trash.js`) are both `src/web/ui/trash.js`.
- **An edit to a timeline:** `src/web/timeline/actions.js` and `drag.js` make ops, and `src/web/timeline/edit.js` sends them one batch at a time. `edit_timeline` in `src/server/app/timelines/mod.rs` applies them all or none (`src/server/board/timeline/ops.rs`). Moves show at once in the page by the same rules, copied in `src/web/timeline/group.js` and `model.js`.
- **A video on the board, playing:** `src/web/board/video-player.js` gives the few in use a player; `src/web/board/video-loading.js` shows how much is there, that it waits and why: a slow connection, no data, none at all, or the file. After an error it asks the server for one byte (`reach` in `src/web/core/api.js`) to tell the link from the file, and goes on by itself where it was. Files are sent in parts of 4 MB at most (`src/server/http/files.rs`).
- **The preview, playing:** `src/web/timeline/player.js` starts a `Stream` (`stream.js`) with one lane for pictures and one for sound. Each reads `/api/boards/{board}/timelines/{id}/live`, made by `src/server/app/timelines/live.rs` and `src/server/media/render/live.rs`. After an edit, `feed.js` holds the playhead until the changed part has come. `quality.js` picks the size.
- **The preview, stopped:** `src/web/timeline/frames.js` asks for single frames and keeps them, by what each frame shows.
- **An export:** `src/server/app/timelines/renders.rs` runs `src/server/media/render/export.rs`. The preview and the export share one mixer (`audio.rs`) and one way of putting a frame together (`compose.rs`).
- **Generating:** `src/web/generate/jobs.js` shows a placeholder (an item of the kind `making`, only in the page) and asks the server, which keeps it as the `job` of a generation (`src/server/app/generate/jobs.rs`) until what's made takes its place. What goes on after its call lands on the board it was asked for, whatever that's called by then (`on_board` in `src/server/app/session.rs`).
- **An assistant's call:** `src/server/mcp/tools/` lists the tools, `src/server/mcp/args/` what they take (the `///` there are what assistants read), checked by `src/server/takes.rs`. `calls.rs` runs them; `lines.rs` writes the lines about items, `overview.rs` a board or page as a whole, `reply.rs` the reply. `edit_board` and `POST /api/boards/{board}/edits` are the same list of edits: `src/server/board/edit/`.
- **What an assistant is told without asking:** each has a session (`src/server/mcp/mod.rs`). `src/server/app/history.rs` keeps what every revision changed and who made it, so a reply can end with what others did since the last call, and `undo` can take a revision back. `src/server/app/assistants.rs` keeps, for each board an assistant works on, which texts others changed that it hasn't been shown.
- **What the user sees:** each page of the app says what it shows with every `/api/sync` (`src/web/board/looking.js`; a higher layer adds its part through `hooks.screen`). `src/server/app/screens.rs` keeps it by browser tab, `get_user_screen` (`src/server/mcp/screens.rs`) and `GET /api/screens` tell it.
- **Signing in:** off unless `filmothy auth set <username>` was run, which asks for a passcode and keeps both beside the settings (`auth.json`); the server reads that when it starts. Then `src/server/http/auth/` stands before the whole router, `/mcp` and files included: a new address is closed without doing anything for it, and only the few listed there are open. A browser gets a cookie from the page there. An assistant finds out from the 401 where to sign in, by OAuth as the MCP specification has it (`oauth.rs`). A script sends a key from `filmothy auth key`; `filmothy mcp` makes its own. A request from this computer gets in no easier: behind a proxy they all come from there.

## Building and testing

The build downloads the ffmpeg it runs with (`build.rs`), and the tests use that one too. `FILMOTHY_FFMPEG_DIR=<folder>` builds with another. The binary holds a copy of `src/web/`, served under `/v/<version>/` (`src/server/http/ui.rs`): build again after changing the UI.

```sh
cargo build && cd tests/ui && FILMOTHY_BIN=../../target/debug/filmothy node run.js zones timeline-play   # some browser suites
cargo test --test timelines --test props --test edits   # the board's rules, on random edits
cargo test --test architecture --test web     # the structure of the code
cargo test --test renders --test agent_timeline   # exports, frame by frame; timeline edits over MCP
cargo test api                                # REST and MCP, and how long the answers are
cargo test                                    # everything
cargo bench                                   # what's measured, on a quiet machine; or one: --bench renders
```

Three folders, by what they answer:

- `tests/`: is it right? The same answer every time. A limit on how long something may take belongs here only when going over it is a fault of its own (a stream that stalls).
- `benches/`: how fast, how heavy? A folder each, with a `mod.rs` that `cargo bench` runs. Numbers next to targets, which depend on the machine: `renders`, `preview`, `answers` (how soon tools answer), `browser` (what the page costs a phone).
- `evals/`: how well do real assistants work with the board? Empty for now.

`cargo app` makes the app with a window of its own (`src/server/window/`), for the computer it runs on: `Filmothy.app` on a Mac with Apple Silicon; on Windows a folder with `Filmothy.exe`, which needs the Visual Studio Build Tools (C++) to build and WebView2 to run (part of Windows 11).

A release has the apps only; the server is built from source. To make one, change the version in `Cargo.toml` and push to `main`: when a version has no tag yet, `.github/workflows/release.yml` builds the app on macOS and Windows, checks that its window opens, tags the commit and publishes both. It runs no other tests: run them before. What the release says is `.github/release-notes.md`.

The suites that measure motion can fail while the machine is busy. Run one again alone before looking for a bug.

## The server far from its user

Videos need up to 16 Mbit/s. Over a long way that loses packets, Linux's default for sending TCP (cubic) slows down far below what the line can carry: over one with a round trip of 200 ms, a connection got 15 Mbit/s, and 64 to 74 with BBR. So when a video loads slowly, measure the way there before looking for a fault in Filmothy.

- What counts is the program the browser's connection ends at, and that it uses the kernel's TCP. `tailscale serve` doesn't: it sends with TCP of its own, which no setting of Linux reaches (`ss` shows no connection of the browser's).
- So on the VPS, Caddy serves the board at port 7879 of its Tailscale address (`filmothy-https.service`, `/etc/filmothy/Caddyfile`), with Tailscale's certificate and without HTTP/3, which wouldn't be the kernel's TCP either. `filmothy-bbr.service` (`/usr/local/sbin/filmothy-bbr`) has what's sent from that port use BBR; the rest of the machine stays on cubic. If the port changes, change it in both.
- To check, with the board open and a video playing: `ss -ti '( sport = :7879 )'` shows the browser's connection, with `bbr` and its `delivery_rate`.

## Rules

- An assistant pays for every character it reads, on every turn. A reply is short lines of text that fit a budget on any board (`tests/lib/answers.js`), says what was done by the items' numbers, and gives what to do next when something's left out or refused.
- `INVARIANTS.md` says what must always hold and which test shows it. Change them together.
- Tests are in `tests/`, never in `src/`. A failure found on random input becomes a test of its own.
- It runs on Windows too: move a board's files with `move_to`, and take real paths from `real_path` (`src/server/board/names.rs`).
- One way of doing each thing: no fallbacks, no second path kept for later.
- Comments only for a why the code can't show. Change or delete them with the code.
