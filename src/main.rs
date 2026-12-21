//! The `moodboard` command: starts the app (or uses the one running), or
//! speaks MCP over stdin/stdout. The environment is read here, and only here.

use moodboard::mcp::{self, Target};
use moodboard::run::{Env, is_running, open_browser, start_server};
use std::{path::PathBuf, time::Duration};

const DEFAULT_PORT: u16 = 7878;

/// What the app is started with: `library` from the command line (or
/// MOODBOARD_LIBRARY), the rest from the environment.
fn env(library: Option<PathBuf>) -> Env {
    let var = |k: &str| std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    Env {
        // macOS ~/Library/Application Support/moodboard/boards, Linux ~/.local/share/moodboard/boards,
        // Windows %LOCALAPPDATA%\moodboard\boards
        library: library.filter(|l| !l.as_os_str().is_empty())
            .or_else(|| dirs::data_local_dir().map(|d| d.join("moodboard").join("boards")))
            .unwrap_or_else(|| PathBuf::from("moodboard-boards")),
        // (shorter in tests against a stand-in server)
        poll: Duration::from_millis(var("MOODBOARD_POLL_MS").and_then(|v| v.parse().ok()).unwrap_or(10_000)),
        openrouter_key: var("OPENROUTER_API_KEY"),
        openrouter_base: var("OPENROUTER_BASE_URL"),
        log_files: std::env::var_os("MOODBOARD_LOG_FILES").is_some(),
    }
}


/// A local mood board.
#[derive(clap::Parser)]
#[command(
    name = "moodboard",
    about = "moodboard - a local mood board",
    after_help = "\
Boards are kept in the app's data folder, one folder per board:
  macOS    ~/Library/Application Support/moodboard/boards
  Linux    ~/.local/share/moodboard/boards
  Windows  %LOCALAPPDATA%\\moodboard\\boards

The running app also serves MCP over HTTP at http://127.0.0.1:7878/mcp
and a REST API under /api, described at http://127.0.0.1:7878/openapi.json."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Name of a board to open on start (default: the one open last)
    board: Option<String>,
    /// Port to listen on
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Don't open the browser automatically
    #[arg(long)]
    no_open: bool,
    /// Keep boards in DIR instead of the usual place
    #[arg(long, value_name = "DIR", env = "MOODBOARD_LIBRARY")]
    library: Option<PathBuf>,
}

#[derive(clap::Subcommand)]
enum Command {
    /// MCP server over stdin/stdout, for AI assistants (uses the running app, or starts one)
    Mcp {
        /// Port of the app to use (or to start it on)
        #[arg(long, default_value_t = DEFAULT_PORT)]
        port: u16,
    },
    /// Which ffmpeg it renders timelines with
    Ffmpeg {
        /// Just the folder it's in
        #[arg(long)]
        dir: bool,
    },
}

/// Built as the macOS app (`cargo app`): the board opens in a window of its own.
const IN_A_WINDOW: bool = cfg!(all(feature = "app", target_os = "macos"));

fn main() {
    let runtime = tokio::runtime::Runtime::new().expect("couldn't start");
    let window = runtime.block_on(run());
    #[cfg(all(feature = "app", target_os = "macos"))]
    if let Some(url) = window {
        moodboard::window::show(url, runtime);
    }
    #[cfg(not(all(feature = "app", target_os = "macos")))]
    let _ = (window, runtime);
}

/// Where the ffmpeg in use is, its version and how it makes H.264 (`cargo app` copies it into the app).
fn say_ffmpeg(dir: bool) {
    match moodboard::media::ffmpeg::Ffmpeg::find() {
        Ok(f) if dir => println!("{}", f.ffmpeg.parent().unwrap_or(&f.ffmpeg).display()),
        Ok(f) => println!("ffmpeg {} at {}
H.264: {}", f.version, f.ffmpeg.display(), f.h264.join(" ")),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

/// Does what was asked for. -> the address to show in the app's window, if it has one.
async fn run() -> Option<String> {
    use clap::Parser;
    // (leaving out what older macOS adds when an app is opened from the Finder)
    let cli = Cli::parse_from(std::env::args().filter(|a| !a.starts_with("-psn_")));
    let env = env(cli.library);
    let (mut port, open, board) = (cli.port, !cli.no_open, cli.board);
    let mcp_mode = match cli.command {
        Some(Command::Mcp { port: p }) => {
            port = p;
            true
        }
        Some(Command::Ffmpeg { dir }) => {
            say_ffmpeg(dir);
            return None;
        }
        None => false,
    };

    if mcp_mode {
        let target = if is_running(port).await {
            eprintln!("moodboard mcp: using the app already running on port {port}");
            Target::Remote(reqwest::Client::new(), format!("http://127.0.0.1:{port}/mcp"))
        } else {
            Target::Local(start_server(port, None, false, env).await)
        };
        mcp::stdio(target).await;
        return None;
    }

    if is_running(port).await {
        let url = format!("http://127.0.0.1:{port}");
        eprintln!("Moodboard is already running at {url}");
        if let Some(name) = board {
            let _ = reqwest::Client::new()
                .post(format!("{url}/api/open"))
                .json(&serde_json::json!({ "name": name }))
                .send()
                .await;
        }
        if open && IN_A_WINDOW {
            return Some(url);
        }
        if open {
            open_browser(&url);
        }
        return None;
    }

    let state = start_server(port, board, open && !IN_A_WINDOW, env).await;
    if open && IN_A_WINDOW {
        return Some(format!("http://127.0.0.1:{}", state.port));
    }
    eprintln!("  (Ctrl+C to stop)");
    let _ = tokio::signal::ctrl_c().await;
    None
}
