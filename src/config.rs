//! App-level settings that aren't tied to a single board: recent boards and
//! the board that was open last. Stored in the OS user config directory.

use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

const MAX_RECENTS: usize = 15;

#[derive(Serialize, Deserialize, Default)]
pub struct Config {
    #[serde(default)]
    pub recents: Vec<Recent>,
    #[serde(default)]
    pub last: Option<PathBuf>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Recent {
    pub path: PathBuf,
    pub opened: u64,
}

impl Config {
    pub fn file() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("moodboard").join("config.json"))
    }

    pub fn load() -> Config {
        Self::file()
            .and_then(|p| fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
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

    /// Record that a board was opened: move it to the front of recents.
    pub fn touch(&mut self, path: PathBuf) {
        self.recents.retain(|r| r.path != path);
        self.recents.insert(0, Recent { path: path.clone(), opened: crate::board::now() });
        self.recents.truncate(MAX_RECENTS);
        self.last = Some(path);
        self.save();
    }

    pub fn forget(&mut self, path: &PathBuf) {
        self.recents.retain(|r| &r.path != path);
        if self.last.as_ref() == Some(path) {
            self.last = None;
        }
        self.save();
    }
}
