//! What the app is given when it starts (from the command line and the
//! environment, read in `main` only).

use std::{path::PathBuf, time::Duration};

pub struct Settings {
    /// The folder holding every board.
    pub library: PathBuf,
    /// How often a video being made is asked about.
    pub poll: Duration,
    /// An OpenRouter key from the environment, if there's none in a key file.
    pub env_key: Option<String>,
    /// Another address for OpenRouter (a proxy, or a stand-in in tests).
    pub openrouter_base: Option<String>,
    /// Say which files are served (for finding out what pages load).
    pub log_files: bool,
    /// Version of the web UI; when it changes, open pages reload themselves.
    pub ui_version: String,
}
