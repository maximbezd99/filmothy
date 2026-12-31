//! The environment is read here, and only here.

// The app is opened from the desktop: with a console, it would show one behind its window.
#![cfg_attr(all(windowed, windows), windows_subsystem = "windows")]

use filmothy::auth::Auth;
use filmothy::mcp::{self, Target};
use filmothy::app::Library;
use filmothy::run::{Env, address, is_running, open_browser, start_server};
use std::{io::IsTerminal, path::PathBuf, time::Duration};

const DEFAULT_PORT: u16 = 7878;

fn env(library: Option<PathBuf>) -> Env {
    let var = |k: &str| std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    Env {
        library: library.filter(|l| !l.as_os_str().is_empty())
            .or_else(|| dirs::data_local_dir().map(|d| d.join("filmothy").join("boards")))
            .unwrap_or_else(|| PathBuf::from("filmothy-boards")),
        // Tests against a stand-in server make these shorter.
        video_poll: Duration::from_millis(var("FILMOTHY_POLL_MS").and_then(|v| v.parse().ok()).unwrap_or(10_000)),
        patience: Duration::from_millis(var("FILMOTHY_PATIENCE_MS").and_then(|v| v.parse().ok()).unwrap_or(50_000)),
        openrouter_key: var("OPENROUTER_API_KEY"),
        openrouter_base: var("OPENROUTER_BASE_URL"),
        log_files: std::env::var_os("FILMOTHY_LOG_FILES").is_some(),
        auth: or_stop(Auth::load()),
    }
}

fn or_stop<T>(result: filmothy::error::Result<T>) -> T {
    result.unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    })
}

/// A local mood board.
#[derive(clap::Parser)]
#[command(
    name = "filmothy",
    about = "filmothy - a local mood board",
    after_help = "\
Boards are kept in the app's data folder, one folder per board:
  macOS    ~/Library/Application Support/filmothy/boards
  Linux    ~/.local/share/filmothy/boards
  Windows  %LOCALAPPDATA%\\filmothy\\boards

The running app also serves MCP over HTTP at http://127.0.0.1:7878/mcp
and a REST API under /api, described at http://127.0.0.1:7878/openapi.json."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Name of the board to show in the browser (default: the one it showed last)
    board: Option<String>,
    /// Port to listen on
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Don't open the browser automatically
    #[arg(long)]
    no_open: bool,
    /// Keep boards in DIR instead of the usual place
    #[arg(long, value_name = "DIR", env = "FILMOTHY_LIBRARY")]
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
    /// Who may use the app: anyone who reaches it, unless you set a username and passcode
    Auth {
        #[command(subcommand)]
        what: AuthCommand,
    },
}

#[derive(clap::Subcommand)]
enum AuthCommand {
    /// Ask everyone to sign in with this username, and a passcode that's asked for (or read from stdin). Signs everyone out
    Set { username: String },
    /// Ask nobody to sign in any more
    Off,
    /// A key for scripts and assistants, sent as `Authorization: Bearer <key>`. It works until the passcode is changed
    Key,
}

const IN_A_WINDOW: bool = cfg!(windowed);

fn main() {
    let runtime = tokio::runtime::Runtime::new().expect("couldn't start");
    let window = runtime.block_on(run());
    #[cfg(windowed)]
    if let Some(url) = window {
        filmothy::window::show(url, runtime);
    }
    #[cfg(not(windowed))]
    {
        let _ = window;
        // Dropped, it would wait for whatever ffmpeg is doing.
        runtime.shutdown_timeout(Duration::from_millis(500));
    }
}

fn say_ffmpeg(dir: bool) {
    match filmothy::media::ffmpeg::Ffmpeg::find() {
        Ok(f) if dir => println!("{}", f.ffmpeg.parent().unwrap_or(&f.ffmpeg).display()),
        Ok(f) => println!("ffmpeg {} at {}", f.version, f.ffmpeg.display()),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

fn change_auth(what: AuthCommand) -> filmothy::error::Result<()> {
    const THEN: &str = "If Filmothy is running, start it again: it reads this when it starts.";
    match what {
        AuthCommand::Set { username } => {
            Auth::set(&username, &ask_passcode()?)?;
            eprintln!("Filmothy now asks for that username and passcode. {THEN}");
        }
        AuthCommand::Off if Auth::turn_off()? => eprintln!("Filmothy no longer asks anyone to sign in. {THEN}"),
        AuthCommand::Off => eprintln!("Nobody had to sign in."),
        AuthCommand::Key => match Auth::load()? {
            Some(auth) => println!("{}", auth.key()),
            None => return Err(filmothy::error::Error::invalid("no key is needed: nobody has to sign in")),
        },
    }
    Ok(())
}

fn ask_passcode() -> std::io::Result<String> {
    if !std::io::stdin().is_terminal() {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        return Ok(line.trim_end_matches(['\r', '\n']).to_string());
    }
    let passcode = rpassword::prompt_password("Passcode: ")?;
    if rpassword::prompt_password("Again: ")? != passcode {
        return Err(std::io::Error::other("those weren't the same"));
    }
    Ok(passcode)
}

/// To the app that's already running, as someone who's signed in.
fn client(auth: Option<&Auth>) -> reqwest::Client {
    let key = auth.map(|a| format!("Bearer {}", a.key()).parse().expect("a key is plain letters"));
    let headers = key.map(|k| (reqwest::header::AUTHORIZATION, k)).into_iter().collect();
    reqwest::Client::builder().default_headers(headers).build().expect("http client")
}

async fn run() -> Option<String> {
    use clap::Parser;
    // Older macOS adds a `-psn_…` argument when an app is opened from the Finder.
    let cli = Cli::parse_from(std::env::args().filter(|a| !a.starts_with("-psn_")));
    if let Some(Command::Auth { what }) = cli.command {
        or_stop(change_auth(what));
        return None;
    }
    let env = env(cli.library);
    let (mut port, open) = (cli.port, !cli.no_open);
    let board = cli.board.and_then(|name| Library::new(env.library.clone()).called(&name).map_err(|e| eprintln!("{e}")).ok());
    let mcp_mode = match cli.command {
        Some(Command::Mcp { port: p }) => {
            port = p;
            true
        }
        Some(Command::Ffmpeg { dir }) => {
            say_ffmpeg(dir);
            return None;
        }
        Some(Command::Auth { .. }) | None => false,
    };

    if mcp_mode {
        let target = if is_running(port).await {
            eprintln!("filmothy mcp: using the app already running on port {port}");
            Target::Remote(client(env.auth.as_ref()), format!("http://127.0.0.1:{port}/mcp"))
        } else {
            Target::Local(start_server(port, None, false, env).await)
        };
        mcp::stdio(target).await;
        return None;
    }

    if is_running(port).await {
        eprintln!("Filmothy is already running at {}", address(port, None));
        let url = address(port, board.as_deref());
        if open && IN_A_WINDOW {
            return Some(url);
        }
        if open {
            open_browser(&url);
        }
        return None;
    }

    let state = start_server(port, board.clone(), open && !IN_A_WINDOW, env).await;
    if open && IN_A_WINDOW {
        return Some(address(state.port, board.as_deref()));
    }
    eprintln!("  (Ctrl+C to stop)");
    let _ = tokio::signal::ctrl_c().await;
    state.stop_all_renders();
    None
}
