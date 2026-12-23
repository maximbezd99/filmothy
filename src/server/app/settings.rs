use std::{path::PathBuf, time::Duration};

pub struct Settings {
    pub library: PathBuf,
    /// How often a video being made is asked about.
    pub video_poll: Duration,
    /// How long an assistant's call goes on at most: shorter than any program waits for an answer.
    pub patience: Duration,
    pub env_key: Option<String>,
    pub openrouter_base: Option<String>,
    pub log_files: bool,
    pub ui_version: String,
}
