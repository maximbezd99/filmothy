use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::PathBuf, time::{SystemTime, UNIX_EPOCH}};

#[derive(Serialize, Deserialize, Default)]
pub struct Config {
    /// By the boards' ids, in Unix seconds.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub opened: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "GenerateSettings::is_empty")]
    pub generate: GenerateSettings,

    #[serde(default, rename = "openrouter_key", skip_serializing)]
    legacy_openrouter_key: Option<String>,
    #[serde(default, rename = "image_model", skip_serializing)]
    legacy_image_model: Option<String>,
    #[serde(default, rename = "image_aspect", skip_serializing)]
    legacy_image_aspect: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct GenerateSettings {
    /// The key itself is never written into this config.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openrouter_key_file: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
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
    /// In seconds.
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

impl Config {
    pub fn file() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("filmothy").join("config.json"))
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

    fn migrate(&mut self) -> bool {
        let mut moved = false;
        let g = &mut self.generate;
        if let Some(m) = self.legacy_image_model.take() {
            g.model.get_or_insert(m);
            moved = true;
        }
        if let Some(a) = self.legacy_image_aspect.take() {
            g.aspect_ratio.get_or_insert(a);
            moved = true;
        }
        if let Some(key) = self.legacy_openrouter_key.take() {
            moved = true;
            if g.openrouter_key_file.is_none()
                && let Some(path) = Self::default_key_file() {
                    match write_private(&path, &key) {
                        Ok(()) => g.openrouter_key_file = Some(path),
                        Err(e) => eprintln!("warning: could not move the OpenRouter key to {}: {e}", path.display()),
                    }
                }
        }
        moved
    }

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

    pub fn touch(&mut self, board: &str) {
        self.opened.insert(board.to_string(), SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()));
        self.save();
    }
}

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
