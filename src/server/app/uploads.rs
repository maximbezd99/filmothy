//! A file that's sent in parts, for a way to the server that only lets so much through at once.
//!
//! What has come lies in the board's folder. A part can be sent again, as its answer may have been lost on the way:
//! each says where in the file it goes, and once the file is on the board, its last part gets that item again.

use super::{AppState, fetch::{MAX_UPLOAD, too_large}, views::item_value};
use crate::board::{INCOMING_DIR, MEDIA_HEAD, Place, media_kind};
use crate::error::{Error, ErrorKind, Result};
use crate::media::delete_old_files;
use serde_json::{Value, json};
use std::{collections::VecDeque, fs, io::{Seek, SeekFrom, Write}, path::Path};
use tokio::sync::Mutex;

const REMEMBERED: usize = 200;

pub struct Part {
    /// Made up by who sends it, one for each file.
    pub upload: String,
    /// Where in the file this part goes.
    pub from: u64,
    /// Of the whole file.
    pub size: u64,
}

/// The last ones that are on the board: (upload, item's id).
#[derive(Default)]
pub struct Uploads(Mutex<VecDeque<(String, String)>>);

impl Part {
    fn check(&self, bytes: &[u8]) -> Result<()> {
        if !(8..=64).contains(&self.upload.len()) || !self.upload.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(Error::invalid("`upload` is 8 to 64 letters and digits, made up anew for each file"));
        }
        if self.size > MAX_UPLOAD as u64 {
            return Err(too_large());
        }
        // It's told at once, not after all of it was sent.
        if self.from == 0 && (bytes.len() as u64 >= MEDIA_HEAD || bytes.len() as u64 == self.size) {
            media_kind(bytes)?;
        }
        if bytes.is_empty() || self.from.checked_add(bytes.len() as u64).is_none_or(|end| end > self.size) {
            return Err(Error::invalid("a part has at least a byte, and lies inside the file: `from` and its length are at most `size`"));
        }
        Ok(())
    }

    /// -> how much of the file is there now
    fn write(&self, file: &Path, bytes: &[u8]) -> Result<u64> {
        let mut f = fs::OpenOptions::new().write(true).create(self.from == 0).truncate(false).open(file)
            .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { self.missing(0) } else { e.into() })?;
        let there = f.metadata()?.len();
        if self.from > there {
            return Err(self.missing(there));
        }
        f.set_len(self.from)?;
        f.seek(SeekFrom::Start(self.from))?;
        f.write_all(bytes)?;
        Ok(self.from + bytes.len() as u64)
    }

    fn missing(&self, there: u64) -> Error {
        Error::new(ErrorKind::Conflict, format!("only {there} bytes of that upload are there: go on from there"))
    }
}

impl AppState {
    /// -> the new item once all of it is there; before that, how much is
    pub async fn add_part(&self, bytes: &[u8], part: Part, name: &str, place: Place) -> Result<Value> {
        part.check(bytes)?;
        let mut done = self.uploads.0.lock().await;
        if let Some((_, item)) = done.iter().find(|d| d.0 == part.upload) {
            return self.item(item).await;
        }
        let dir = self.read(|b| Ok(b.root().join(INCOMING_DIR))).await?;
        if part.from == 0 {
            // Not `create_dir_all`: a board deleted meanwhile isn't made again.
            fs::create_dir(&dir).or_else(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { Ok(()) } else { Err(e) })?;
            delete_old_files(&dir);
        }
        let file = dir.join(format!("up-{}", part.upload));
        let there = part.write(&file, bytes)?;
        if there < part.size {
            return Ok(json!({ "received": there }));
        }
        let (id, item) = self.write(|b| { let item = b.adopt(&file, name, place, None)?; Ok((item.id.clone(), item_value(b, &item))) }).await?;
        done.push_back((part.upload, id));
        if done.len() > REMEMBERED {
            done.pop_front();
        }
        Ok(item)
    }
}
