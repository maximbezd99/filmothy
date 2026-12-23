use super::{AppState, in_reading_order};
use crate::board::{Board, Item, Kind, Pick, TagColor, pick};
use crate::error::{Error, Result};
use crate::media::{sheet::{self, Spot, Tile}, sniff::has_ext, thumbs};
use futures_util::future::join_all;
use std::{collections::HashSet, path::{Path, PathBuf}};

/// Pictures of items, made into one.
pub struct Sheet {
    pub jpeg: Vec<u8>,
    /// The items on it, in order; for keyframes, the seconds of each.
    pub shown: Vec<String>,
    pub times: Vec<f64>,
    /// Those that have no picture to show, and why.
    pub without: Vec<String>,
}

/// A page's part, drawn.
pub struct PageMap {
    pub jpeg: Vec<u8>,
    pub page: String,
    /// x, y, width and height.
    pub area: [f64; 4],
    pub items: usize,
}

/// More would be drawn too small to make out anyway.
const MOST_DRAWN: usize = 4000;

fn color(c: TagColor) -> [u8; 3] {
    match c {
        TagColor::Gray => [160, 160, 165],
        TagColor::Red => [232, 88, 80],
        TagColor::Orange => [240, 146, 60],
        TagColor::Yellow => [236, 200, 70],
        TagColor::Green => [92, 190, 112],
        TagColor::Blue => [84, 150, 240],
        TagColor::Purple => [168, 120, 235],
        TagColor::Pink => [238, 120, 178],
    }
}

fn picture(i: &Item) -> Option<&String> {
    if i.kind == Kind::Image { Some(&i.file) } else { i.poster.as_ref() }
}

/// These can't be drawn here, only in a browser.
const NOT_DRAWN: &[&str] = &["svg", "avif", "ico"];

fn why_not(b: &Board, i: &Item) -> String {
    let why = match i.kind {
        Kind::Image if has_ext(Path::new(&i.file), NOT_DRAWN) => "in a format that can't be shown here",
        Kind::Video if i.frames.is_none() => "its stills are still being taken: try again in a minute",
        Kind::Video => "a video the server can't read: it has a still once the board has been shown in a browser",
        Kind::Text => "a text: get_items shows it",
        Kind::Audio => "a sound",
        Kind::Timeline => "a timeline: view_timeline shows it",
        Kind::Character => "a character: get_character says what it's made of",
        Kind::Image => "its file is missing",
    };
    format!("{} is {why}", b.call(i))
}

impl AppState {
    async fn small(&self, root: &Path, files: Vec<Option<PathBuf>>, want: u32) -> Vec<Option<PathBuf>> {
        join_all(files.into_iter().map(|f| async move { Some(thumbs::for_width(root, &f?, want, &self.thumbs).await) })).await
    }

    /// The pictures of these items on one sheet. One video comes as its keyframes, one image alone.
    pub async fn sheet_of(&self, ids: &[String], most: usize) -> Result<Sheet> {
        let (root, items, without) = self.read(|b| {
            let (mut items, mut without) = (vec![], vec![]);
            for id in ids {
                let i = b.find_item(id)?;
                match picture(i).filter(|f| !has_ext(Path::new(f), NOT_DRAWN)).and_then(|f| b.resolve(f)) {
                    Some(path) => items.push((i.clone(), path)),
                    None => without.push(why_not(b, i)),
                }
            }
            Ok((b.root().to_path_buf(), items, without))
        }).await?;
        if let [(one, path)] = &items[..] {
            if one.kind == Kind::Video {
                let frames = self.keyframe_files(one, most).await;
                if frames.len() > 1 {
                    return self.keyframes_sheet(one, frames, without).await;
                }
            }
            let (id, path) = (one.id.clone(), path.clone());
            let jpeg = tokio::task::spawn_blocking(move || sheet::one(&path)).await.map_err(|e| Error::internal(e.to_string()))?;
            return match jpeg {
                Some(jpeg) => Ok(Sheet { jpeg, shown: vec![id], times: vec![], without }),
                None => Err(Error::invalid(format!("#{} is in a format that can't be shown here ({})", one.n, one.file))),
            };
        }
        if items.is_empty() {
            return Err(Error::invalid(if without.is_empty() { "there's nothing to look at".into() } else { without.join("; ") }));
        }
        let shapes: Vec<f64> = items.iter().filter_map(|(i, _)| Some(i.w / i.height()?)).collect();
        let shown = items.iter().map(|(i, _)| i.id.clone()).collect();
        let labels: Vec<String> = items.iter().map(|(i, _)| format!("#{}", i.n)).collect();
        let files = self.small(&root, items.into_iter().map(|(_, p)| Some(p)).collect(), 480).await;
        let tiles: Vec<Tile> = files.into_iter().zip(labels).map(|(file, label)| Tile { file, label }).collect();
        let jpeg = tokio::task::spawn_blocking(move || sheet::sheet(&tiles, &shapes)).await.map_err(|e| Error::internal(e.to_string()))?;
        Ok(Sheet { jpeg: jpeg.map_err(Error::internal)?, shown, times: vec![], without })
    }

    async fn keyframes_sheet(&self, video: &Item, frames: Vec<(f64, PathBuf)>, without: Vec<String>) -> Result<Sheet> {
        let times: Vec<f64> = frames.iter().map(|f| f.0).collect();
        let shapes = vec![video.height().map_or(16.0 / 9.0, |h| video.w / h)];
        let tiles: Vec<Tile> = frames.into_iter().map(|(t, file)| Tile { file: Some(file), label: format!("{t:.1}s") }).collect();
        let jpeg = tokio::task::spawn_blocking(move || sheet::sheet(&tiles, &shapes)).await.map_err(|e| Error::internal(e.to_string()))?;
        Ok(Sheet { jpeg: jpeg.map_err(Error::internal)?, shown: vec![video.id.clone()], times, without })
    }

    /// What can be looked at of what's asked for, each thing once, in reading order.
    pub async fn pictures(&self, q: &Pick) -> Result<Vec<String>> {
        self.read(|b| {
            let mut seen = HashSet::new();
            let mut found: Vec<&Item> = pick(b, q)?.items.into_iter().filter(|i| picture(i).is_some() && seen.insert(&i.file)).collect();
            in_reading_order(b, &mut found);
            Ok(found.iter().map(|i| i.id.clone()).collect())
        }).await
    }

    /// A page, or a part of it, as it's laid out.
    pub async fn page_map(&self, page: Option<&str>, within: Option<[f64; 4]>) -> Result<PageMap> {
        let (root, name, area, mut spots, zones) = self.read(|b| {
            let page = match page { Some(p) => b.page_named(p)?, None => &b.pages()[0] };
            let all: Vec<&Item> = b.items().iter().filter(|i| i.page == page.id).collect();
            let zones: Vec<([f64; 4], [u8; 3])> = b.zones().iter().filter(|z| z.page == page.id)
                .map(|z| ([z.x, z.y, z.w, z.h], b.find_tag(&z.tag).map_or([160; 3], |t| color(t.color)))).collect();
            let boxes: Vec<[f64; 4]> = all.iter().map(|i| { let r = b.rect(i); [r.x0, r.y0, r.x1 - r.x0, r.y1 - r.y0] }).collect();
            let area = within.or_else(|| around(boxes.iter().chain(zones.iter().map(|z| &z.0))))
                .ok_or_else(|| Error::invalid(format!("the page {} is empty", page.name)))?;
            let zones: Vec<_> = zones.into_iter().filter(|z| meets(&z.0, &area)).collect();
            let mut here: Vec<(&Item, [f64; 4])> = all.into_iter().zip(boxes).filter(|(_, at)| meets(at, &area)).collect();
            here.sort_by_key(|(i, _)| i.z);
            let spots: Vec<Spot> = here.into_iter().map(|(i, at)| Spot {
                at,
                fill: match i.kind { Kind::Text => [214, 206, 180], Kind::Audio => [96, 140, 150], Kind::Timeline => [120, 100, 150], _ => [70, 70, 74] },
                tile: Tile { file: picture(i).filter(|_| sheet::is_seen(area, i.w)).and_then(|f| b.resolve(f)), label: format!("#{}", i.n) },
            }).collect();
            Ok((b.root().to_path_buf(), page.name.clone(), area, spots, zones))
        }).await?;
        let items = spots.len();
        if items > MOST_DRAWN {
            return Err(Error::invalid(format!(
                "there are {items} items in that part of {name}, too many to draw: give a smaller part with `within` (x, y, width, height)")));
        }
        let files = spots.iter_mut().map(|s| s.tile.file.take()).collect();
        for (s, f) in spots.iter_mut().zip(self.small(&root, files, 480).await) {
            s.tile.file = f;
        }
        let jpeg = tokio::task::spawn_blocking(move || sheet::map(area, &spots, &zones)).await.map_err(|e| Error::internal(e.to_string()))?;
        Ok(PageMap { jpeg: jpeg.map_err(Error::internal)?, page: name, area, items })
    }
}

fn meets(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

fn around<'a>(all: impl Iterator<Item = &'a [f64; 4]>) -> Option<[f64; 4]> {
    let r = all.map(|a| [a[0], a[1], a[0] + a[2], a[1] + a[3]])
        .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])?;
    Some([r[0] - 20.0, r[1] - 20.0, r[2] - r[0] + 40.0, r[3] - r[1] + 40.0])
}
