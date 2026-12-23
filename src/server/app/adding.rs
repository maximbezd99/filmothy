//! Files put on the board, several in one go.

use super::{AppState, Shared, history::{board_asked, seen_through}};
use crate::board::{INCOMING_DIR, ItemKey, MEDIA_HEAD, Place, edit::To, media_kind};
use crate::error::{Error, Result};
use crate::media::delete_old_files;
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use std::{collections::BTreeMap, io::ErrorKind, path::{Path, PathBuf}, sync::Arc};
use tokio::{io::AsyncReadExt, sync::Semaphore, task::JoinSet, time::{Instant, timeout_at}};

const AT_ONCE: usize = 4;

pub struct NewFile {
    /// A link, the path of a file on the server's machine, or a `data:` address.
    pub src: String,
    pub caption: Option<String>,
}

/// How they're laid out.
pub struct Together {
    pub to: To,
    pub width: Option<f64>,
    pub columns: Option<usize>,
}

#[derive(Default)]
pub struct AddedFiles {
    /// Ids.
    pub items: Vec<String>,
    pub failed: Vec<String>,
    /// These are put on the board once they're there.
    pub coming: Vec<String>,
}

/// In the board's folder, till it's taken from there or let go of.
struct Incoming(PathBuf);

impl Drop for Incoming {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct Got {
    file: Incoming,
    name: String,
    source: Option<String>,
    caption: Option<String>,
}

/// In the order they were asked for.
type Came = BTreeMap<usize, Result<Got>>;

impl AppState {
    /// All that can be got, laid out together; if none can, it's an error.
    pub async fn add_files(self: &Shared, files: Vec<NewFile>, lay: Together) -> Result<AddedFiles> {
        if files.is_empty() {
            return Err(Error::invalid("give at least one file"));
        }
        // Before anything is downloaded.
        let root = self.read(|b| { b.free_spots(&lay.to, &[(20.0, 20.0)], None)?; Ok(b.root().to_path_buf()) }).await?;
        let me = self.clone();
        seen_through(async move { me.bring(board_asked()?, root, files, lay).await }).await
    }

    async fn bring(self: Shared, board: String, root: PathBuf, files: Vec<NewFile>, lay: Together) -> Result<AddedFiles> {
        let dir = root.join(INCOMING_DIR);
        // Not `create_dir_all`: a board deleted meanwhile isn't made again.
        tokio::fs::create_dir(&dir).await.or_else(|e| if e.kind() == ErrorKind::AlreadyExists { Ok(()) } else { Err(e) })?;
        delete_old_files(&dir);
        let names: Vec<String> = files.iter().map(|f| short(&f.src)).collect();
        let (few, mut jobs) = (Arc::new(Semaphore::new(AT_ONCE)), JoinSet::new());
        for (n, f) in files.into_iter().enumerate() {
            let (s, few, dir) = (self.clone(), few.clone(), dir.clone());
            jobs.spawn(async move {
                let _turn = few.acquire_owned().await;
                (n, s.get_file(f, &dir).await)
            });
        }
        let (until, mut came) = (Instant::now() + self.settings.patience, Came::new());
        while let Ok(Some(done)) = timeout_at(until, jobs.join_next()).await {
            came.extend(done.ok());
        }
        let late = !jobs.is_empty();
        let coming = names.iter().enumerate().filter(|(n, _)| late && !came.contains_key(n)).map(|(_, name)| name.clone()).collect();
        let (items, failed) = self.land(&board, came, &names, &lay).await?;
        if items.is_empty() && !late {
            return Err(Error::invalid(format!("nothing was added: {}", failed.join("; "))));
        }
        if late {
            let lay = Together { to: beside(lay.to, items.last()), ..lay };
            tokio::spawn(async move {
                let mut came = Came::new();
                while let Some(done) = jobs.join_next().await {
                    came.extend(done.ok());
                }
                let failed = self.land(&board, came, &names, &lay).await.map_or_else(|e| vec![e.msg], |(_, failed)| failed);
                for why in failed { eprintln!("warning: not added to the board {board}: {why}") }
            });
        }
        Ok(AddedFiles { items, failed, coming })
    }

    /// -> the items made, and what couldn't be added
    async fn land(&self, board: &str, came: Came, names: &[String], lay: &Together) -> Result<(Vec<String>, Vec<String>)> {
        let (mut got, mut failed) = (vec![], vec![]);
        for (n, r) in came {
            match r {
                Ok(g) => got.push((n, g)),
                Err(e) => failed.push(format!("{}: {}", names[n], e.msg)),
            }
        }
        if got.is_empty() {
            return Ok((vec![], failed));
        }
        let ids = self.on_board(board, |b| b.atomically(|b| {
            let page = b.free_spots(&lay.to, &[(20.0, 20.0)], None)?.0;
            let mut ids = vec![];
            for (n, g) in got {
                let place = Place { x: Some(0.0), y: Some(0.0), w: lay.width, caption: g.caption, page: Some(page.clone()), ..Default::default() };
                match b.adopt(&g.file.0, &g.name, place, g.source) {
                    Ok(i) => ids.push(i.id),
                    Err(e) => failed.push(format!("{}: {}", names[n], e.msg)),
                }
            }
            if !ids.is_empty() {
                b.lay_out(&ids, &lay.to, lay.columns)?;
            }
            Ok(ids)
        })).await?;
        Ok((ids, failed))
    }

    async fn get_file(&self, f: NewFile, dir: &Path) -> Result<Got> {
        let (src, caption) = (f.src.trim(), f.caption);
        let file = Incoming(dir.join(super::random_name("in-")));
        if let Some(rest) = src.strip_prefix("data:") {
            let (kind, data) = rest.split_once(";base64,").ok_or_else(|| Error::invalid("a data: address has to be base64 (data:image/png;base64,…)"))?;
            let bytes = B64.decode(data.replace(['\n', '\r', ' '], "")).map_err(|e| Error::invalid(format!("it isn't valid base64: {e}")))?;
            tokio::fs::write(&file.0, bytes).await?;
            return Ok(Got { file, name: kind.split('/').next().unwrap_or("image").to_string(), source: None, caption });
        }
        if src.starts_with("http://") || src.starts_with("https://") {
            let (bytes, name, url) = self.download(src).await?;
            tokio::fs::write(&file.0, bytes).await?;
            return Ok(Got { file, name, source: Some(url), caption });
        }
        let link = reqwest::Url::parse(src).ok().filter(|u| u.scheme() == "file").and_then(|u| u.to_file_path().ok());
        let path = &link.unwrap_or_else(|| PathBuf::from(src));
        if !path.is_absolute() {
            return Err(Error::invalid("it's neither a link (https://…), nor a whole path on the server's machine (/…), nor a data: address"));
        }
        let cant = |e: std::io::Error| Error::invalid(format!("the server can't read it: {e}"));
        let mut head = vec![];
        tokio::fs::File::open(path).await.map_err(cant)?.take(MEDIA_HEAD).read_to_end(&mut head).await.map_err(cant)?;
        media_kind(&head)?;
        tokio::fs::copy(path, &file.0).await.map_err(cant)?;
        Ok(Got { file, name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(), source: None, caption })
    }
}

/// Where those that come later go: the exact spot is taken by those that came first.
fn beside(to: To, last: Option<&String>) -> To {
    match last {
        Some(id) if to.x.is_some() || to.y.is_some() => To { right_of: Some(ItemKey(id.clone())), gap: to.gap, ..Default::default() },
        _ => to,
    }
}

fn short(src: &str) -> String {
    let s: String = src.trim().chars().take(80).collect();
    if s.len() < src.trim().len() { format!("{s}…") } else { s }
}
