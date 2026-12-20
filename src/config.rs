//! App-level settings that aren't tied to a single board: when each board was
//! last opened, the board that was open last, and image generation settings.
//! Stored in the OS user config directory.
//!
//! The boards themselves live in the library (see `library`): one folder per
//! board, in the OS's local data directory.

use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::PathBuf, sync::OnceLock};

static LIBRARY: OnceLock<PathBuf> = OnceLock::new();

/// Use another library folder (from `--library` or MOODBOARD_LIBRARY). Call before `library()`.
pub fn set_library(dir: PathBuf) {
    let _ = LIBRARY.set(dir);
}

/// The folder holding every board, one subfolder each:
/// macOS `~/Library/Application Support/moodboard/boards`,
/// Linux `~/.local/share/moodboard/boards`, Windows `%LOCALAPPDATA%\moodboard\boards`.
pub fn library() -> &'static PathBuf {
    LIBRARY.get_or_init(|| {
        std::env::var_os("MOODBOARD_LIBRARY")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| dirs::data_local_dir().map(|d| d.join("moodboard").join("boards")))
            .unwrap_or_else(|| PathBuf::from("moodboard-boards"))
    })
}

#[derive(Serialize, Deserialize, Default)]
pub struct Config {
    /// When each board was last opened (Unix seconds), by board name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub opened: BTreeMap<String, u64>,
    /// The board open last (its name), reopened on start.
    #[serde(default)]
    pub last: Option<String>,
    // Older versions listed boards by folder path.
    #[serde(default, rename = "recents", skip_serializing)]
    legacy_recents: Vec<Recent>,
    /// Image and video generation settings.
    #[serde(default, skip_serializing_if = "GenerateSettings::is_empty")]
    pub generate: GenerateSettings,

    // Older versions kept these at the top level; they're moved into
    // `generate` (and the key into a key file) on load.
    #[serde(default, rename = "openrouter_key", skip_serializing)]
    legacy_openrouter_key: Option<String>,
    #[serde(default, rename = "image_model", skip_serializing)]
    legacy_image_model: Option<String>,
    #[serde(default, rename = "image_aspect", skip_serializing)]
    legacy_image_aspect: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct GenerateSettings {
    /// File holding the OpenRouter API key. The key itself is never written
    /// into this config.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openrouter_key_file: Option<PathBuf>,
    /// Model used last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Aspect ratio used last, e.g. "4:3".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    /// The choices made for the last video.
    #[serde(default, skip_serializing_if = "VideoSettings::is_empty")]
    pub video: VideoSettings,
}

#[derive(Serialize, Deserialize, Default, PartialEq)]
pub struct VideoSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    /// Length in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<bool>,
}

impl VideoSettings {
    fn is_empty(&self) -> bool {
        *self == VideoSettings::default()
    }
}

impl GenerateSettings {
    fn is_empty(&self) -> bool {
        self.openrouter_key_file.is_none() && self.model.is_none() && self.aspect_ratio.is_none() && self.video.is_empty()
    }
}

#[derive(Deserialize, Clone)]
pub struct Recent {
    pub path: PathBuf,
    pub opened: u64,
}

impl Config {
    pub fn file() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("moodboard").join("config.json"))
    }

    pub fn load() -> Config {
        let mut config: Config = Self::file()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if config.migrate() {
            config.save();
        }
        config
    }

    /// Bring settings from older versions into `generate`. True if anything moved.
    fn migrate(&mut self) -> bool {
        let mut moved = false;
        // Boards used to be listed by folder path: keep their names.
        let name_of = |p: &std::path::Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
        for r in std::mem::take(&mut self.legacy_recents) {
            if let Some(n) = name_of(&r.path) {
                let t = self.opened.entry(n).or_insert(0);
                *t = (*t).max(r.opened);
            }
            moved = true;
        }
        if let Some(l) = self.last.clone().filter(|l| l.contains(['/', '\\'])) {
            self.last = name_of(std::path::Path::new(&l));
            moved = true;
        }
        let g = &mut self.generate;
        if let Some(m) = self.legacy_image_model.take() {
            g.model.get_or_insert(m);
            moved = true;
        }
        if let Some(a) = self.legacy_image_aspect.take() {
            g.aspect_ratio.get_or_insert(a);
            moved = true;
        }
        // A key stored in the config itself goes out to its own file.
        if let Some(key) = self.legacy_openrouter_key.take() {
            moved = true;
            if g.openrouter_key_file.is_none() {
                if let Some(path) = Self::default_key_file() {
                    match write_private(&path, &key) {
                        Ok(()) => g.openrouter_key_file = Some(path),
                        Err(e) => eprintln!("warning: could not move the OpenRouter key to {}: {e}", path.display()),
                    }
                }
            }
        }
        moved
    }

    /// Where a key pasted into the app is saved: next to this config.
    pub fn default_key_file() -> Option<PathBuf> {
        Self::file().map(|f| f.with_file_name("openrouter.key"))
    }

    pub fn save(&self) {
        let Some(path) = Self::file() else { return };
        let result = (|| -> std::io::Result<()> {
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(&path, serde_json::to_vec_pretty(self)?)
        })();
        if let Err(e) = result {
            eprintln!("warning: could not save {}: {e}", path.display());
        }
    }

    /// Record that a board was opened.
    pub fn touch(&mut self, name: &str) {
        self.opened.insert(name.to_string(), crate::board::now());
        self.last = Some(name.to_string());
        self.save();
    }

    /// A board was renamed (`to: Some`) or deleted (`to: None`).
    pub fn board_moved(&mut self, from: &str, to: Option<&str>) {
        let t = self.opened.remove(from);
        if let (Some(to), Some(t)) = (to, t) {
            self.opened.insert(to.to_string(), t);
        }
        if self.last.as_deref() == Some(from) {
            self.last = to.map(str::to_string);
        }
        self.save();
    }
}

/// Write a file only this user can read (for secrets such as API keys).
pub fn write_private(path: &std::path::Path, contents: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    use std::io::Write;
    let mut f = opts.open(path)?;
    f.write_all(contents.as_bytes())?;
    f.write_all(b"\n")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}
