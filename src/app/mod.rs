//! The app: the open board and everything around it, as the REST API and MCP
//! use it. Everything it keeps is here, in `AppState`, passed to whoever
//! needs it; nothing is kept anywhere else.
//!
//! Every change to the open board goes through `read` or `write` (see
//! `session`), which is where it's saved, given a revision, sent to pages and
//! handed to the workers (keyframes, search).

mod boards;
mod clock;
mod connect;
mod fetch;
mod generate;
mod generations;
mod items;
mod keyframes;
mod labels;
mod library;
mod pick;
mod search;
mod session;
mod settings;
mod sounds;
mod sync;
mod timelines;
mod watch;
pub mod views;

pub use connect::{SignIns, pasted_code};
pub use fetch::{MAX_UPLOAD, find_preview_image};
pub use generate::{GenerateBody, RefInput, VideoBody, keys::read_key_file};
pub use pick::{Pick, Picked, pick};
pub use search::{Hit, SearchOut, Source, Store, TextKeys, wanted};
pub use settings::Settings;
pub use timelines::{ClipView, EditHow, EditOut, FramesQuery, Gap, LevelsOut, LiveOut, LivePart, NewTimeline, RenderBody, RenderOut, TimelineView};
pub use crate::media::render::Quality;
pub use views::out::*;
pub use crate::openrouter::{images::{ImageModel, ImagePrice}, videos::{Audio, VideoModel, VideoPrice}};

use crate::{config::Config, openrouter};
use clock::Clock;
use library::Library;
use session::Open;
use std::sync::Arc;
use tokio::sync::{Mutex, Semaphore};

/// What the app is working on: the open board and the settings.
pub struct App {
    open: Option<Open>,
    pub config: Config,
    /// When the board's folder was last looked through (see `sync`).
    rescanned: Option<std::time::Instant>,
}

pub struct AppState {
    pub app: Mutex<App>,
    /// What was given when the app started.
    pub settings: Settings,
    /// The revision, and waiting for the next one.
    pub clock: Clock,
    /// The folder holding every board.
    pub library: Library,
    /// For downloading what's at a link.
    pub http: reqwest::Client,
    pub openrouter: openrouter::Client,
    /// The port the app is reached at.
    pub port: u16,
    /// Smaller copies of images being made at once.
    pub thumbs: Semaphore,
    /// OpenRouter's model lists, kept a while.
    models: generate::Models,
    /// Videos being made.
    videos: generate::videos::Followed,
    /// Sign-ins to OpenRouter under way.
    sign_ins: SignIns,
    search: search::Search,
    keyframes: keyframes::Keyframes,
    /// The open board's folder, watched for changes.
    watch: watch::Watch,
    /// ffmpeg, to render timelines and read sounds with (or why it isn't there).
    media: std::result::Result<Arc<crate::media::render::Sources>, String>,
    renders: timelines::Renders,
    /// Timelines being played as they're made, for pages' previews.
    lives: timelines::Lives,
    sounds: sounds::Sounds,
    /// Timelines' recent revisions, and edits made with a key (so one sent again isn't made twice).
    edits_done: timelines::EditsDone,
}

pub type Shared = Arc<AppState>;

impl AppState {
    /// The app with `config`, at `port`, opening the board called `board`
    /// (or the one open last). Workers start with `start`.
    pub fn new(settings: Settings, config: Config, http: reqwest::Client, port: u16) -> AppState {
        let openrouter = openrouter::Client::new(http.clone(), settings.openrouter_base.as_deref());
        AppState {
            app: Mutex::new(App { open: None, config, rescanned: None }),
            library: Library::new(settings.library.clone()),
            settings,
            clock: Clock::default(),
            http,
            openrouter,
            port,
            thumbs: crate::media::thumbs::workers(),
            models: Default::default(),
            videos: Default::default(),
            sign_ins: Default::default(),
            search: Default::default(),
            keyframes: Default::default(),
            watch: Default::default(),
            media: crate::media::ffmpeg::Ffmpeg::find().map(|ff| Arc::new(crate::media::render::Sources::new(ff))),
            renders: Default::default(),
            lives: Default::default(),
            sounds: Default::default(),
            edits_done: Default::default(),
        }
    }

    /// The workers: keyframes, sounds, search, watching the folder, and following videos being made.
    pub async fn start(self: &Shared) {
        keyframes::start(self);
        watch::start(self);
        search::start(self);
        sounds::start(self);
        if let Err(e) = &self.media {
            eprintln!("  ffmpeg isn't there, so timelines can't be rendered: {e}");
        }
        self.resume_videos().await;
    }
}
