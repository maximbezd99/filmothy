//! The OpenRouter key: in a key file (the app's own, or one of the user's),
//! or from the environment.

use crate::app::AppState;
use crate::board::display_path;
use crate::config::{Config, write_private};
use crate::error::{Error, Kind, Result};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Read a key file: the key is its first non-empty line.
pub fn read_key_file(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "file not found".to_string(),
        std::io::ErrorKind::PermissionDenied => "can't read the file (permission denied)".to_string(),
        _ => format!("can't read the file: {e}"),
    })?;
    text.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string).ok_or_else(|| "the file is empty".to_string())
}

impl AppState {
    /// The API key and where it came from: the key file named in the config, or
    /// the environment.
    fn api_key(&self, config: &Config) -> Option<(String, &'static str)> {
        if let Some(path) = &config.generate.openrouter_key_file {
            if let Ok(k) = read_key_file(path) {
                return Some((k, "file"));
            }
        }
        self.settings.env_key.clone().map(|k| (k, "env"))
    }

    /// The API key, or an error saying what to do about it.
    pub fn require_key(&self, config: &Config) -> Result<String> {
        self.api_key(config).map(|(k, _)| k).ok_or_else(|| {
            let msg = match config.generate.openrouter_key_file.as_ref().map(|p| (p, read_key_file(p))) {
                Some((path, Err(e))) => format!("can't read the OpenRouter key file {}: {e}", display_path(path)),
                _ => "add your OpenRouter API key first".into(),
            };
            Error::new(Kind::NeedsKey, msg)
        })
    }

    /// Generation settings, for the UI.
    pub fn settings_view(&self, config: &Config) -> Value {
        let key = self.api_key(config);
        let file = config.generate.openrouter_key_file.as_ref();
        json!({
            "openrouter": {
                "connected": key.is_some(),
                // Enough to recognise the key, without showing it.
                "hint": key.as_ref().map(|(k, _)| {
                    let tail: String = k.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
                    format!("…{tail}")
                }),
                "from_env": key.as_ref().is_some_and(|(_, from)| *from == "env"),
                // The key file, and whether the app made it (from a pasted key).
                "file": file.map(|p| display_path(p)),
                "file_managed": file.is_some() && file == Config::default_key_file().as_ref(),
                "file_error": file.and_then(|p| read_key_file(p).err()),
            },
            "model": config.generate.model,
            "aspect_ratio": config.generate.aspect_ratio,
            "video": config.generate.video,
        })
    }

    pub async fn get_settings(&self) -> Value {
        self.settings_view(&self.app.lock().await.config)
    }

    /// Set the OpenRouter API key (pasted, or the `file` that holds it), after
    /// checking it with OpenRouter.
    pub async fn set_key(&self, key: Option<&str>, file: Option<&str>) -> Result<Value> {
        let file = file.map(str::trim).filter(|f| !f.is_empty()).map(super::super::library::expand_path);
        let key = match &file {
            Some(path) => read_key_file(path).map_err(|e| Error::invalid(format!("{}: {e}", display_path(path))))?,
            None => key.unwrap_or("").trim().to_string(),
        };
        if key.is_empty() {
            return Err(Error::invalid("paste your OpenRouter API key"));
        }
        self.store_key(&key, file).await?;
        Ok(self.get_settings().await)
    }

    /// Check a key with OpenRouter, then keep it in the app's own key file, or
    /// remember the user's `file` that holds it.
    pub async fn store_key(&self, key: &str, file: Option<PathBuf>) -> Result<()> {
        self.openrouter.check_key(key).await?;
        let mut app = self.app.lock().await;
        let path = match file {
            Some(path) => path,
            None => {
                let path = Config::default_key_file().ok_or_else(|| Error::invalid("no settings folder on this system"))?;
                write_private(&path, key)?;
                path
            }
        };
        let old = app.config.generate.openrouter_key_file.replace(path.clone());
        // Switching to the user's own file: drop the copy the app had made.
        if old.is_some() && old != Some(path) && old == Config::default_key_file() {
            let _ = std::fs::remove_file(old.unwrap());
        }
        app.config.save();
        self.search.wake();
        Ok(())
    }

    /// Forget the OpenRouter API key. A key file the app made is deleted; the
    /// user's own key file is left alone.
    pub async fn remove_key(&self) -> Value {
        let mut app = self.app.lock().await;
        if let Some(path) = app.config.generate.openrouter_key_file.take() {
            if Some(&path) == Config::default_key_file().as_ref() {
                let _ = std::fs::remove_file(&path);
            }
        }
        app.config.save();
        self.settings_view(&app.config)
    }
}
