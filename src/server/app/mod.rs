//! Everything the app keeps is in `AppState`, and nowhere else.

mod boards;
mod characters;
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
mod trash;
mod watch;
pub mod views;

pub use connect::{SignIns, pasted_code};
pub use fetch::{MAX_UPLOAD, find_preview_image};
pub use characters::{CharacterPatch, CharacterView, NewCharacter, TraitSaid};
pub use generate::{GenerateBody, RefInput, VideoBody, keys::read_key_file};
pub use pick::{Pick, Picked, pick};
pub use search::{Hit, SearchOut, Source, Store, TextKeys, wanted};
pub use settings::Settings;
pub use timelines::{ClipView, EditHow, EditOut, FramesQuery, Gap, LevelsOut, LiveOut, LivePart, NewTimeline, RenderBody, RenderOut, TimelineView};
pub use views::out::{
    BoardOut, BoardSummary, DeletedOut, ErrorOut, GenerationOut, GenerationsOut, ItemOut, ItemsOut, JobOut, OkOut, Placement, SyncOut, TimelineOut,
    TrashedBoard, TrashedItem,
};
pub use crate::openrouter::{images::{ImageModel, ImagePrice}, videos::{Audio, VideoModel, VideoPrice}};

use crate::{config::Config, openrouter};
use clock::Clock;
use library::Library;
use session::Open;
use std::sync::Arc;
use tokio::sync::{Mutex, Semaphore};

pub struct App {
    open: Option<Open>,
    pub config: Config,
    rescanned: Option<std::time::Instant>,
}

pub struct AppState {
    pub app: Mutex<App>,
    pub settings: Settings,
    pub clock: Clock,
    pub library: Library,
    pub http: reqwest::Client,
    pub openrouter: openrouter::Client,
    pub port: u16,
    pub thumbs: Semaphore,
    models: generate::Models,
    videos: generate::Followed,
    sign_ins: SignIns,
    search: search::Search,
    keyframes: keyframes::Keyframes,
    watch: watch::Watch,
    /// `Err`: why there's no ffmpeg.
    media: std::result::Result<Arc<crate::media::render::Sources>, String>,
    pub packs: crate::packs::Packs,
    renders: timelines::Renders,
    lives: timelines::Lives,
    sounds: sounds::Sounds,
    edits_done: timelines::EditsDone,
}

pub type Shared = Arc<AppState>;

impl AppState {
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
            packs: Default::default(),
            renders: Default::default(),
            lives: Default::default(),
            sounds: Default::default(),
            edits_done: Default::default(),
        }
    }

    pub async fn start(self: &Shared) {
        keyframes::start(self);
        watch::start(self);
        search::start(self);
        sounds::start(self);
        trash::start(self);
        if let Err(e) = &self.media {
            eprintln!("  ffmpeg isn't there, so timelines can't be rendered: {e}");
        }
        self.resume_jobs().await;
    }
}
