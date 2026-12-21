//! Reference images: images on the board a generation works from, copied
//! into the board's `.refs` folder so its record stays whole.

use crate::app::AppState;
use crate::board::{GenRef, Kind};
use crate::error::{Error, Result};
use crate::media::{hash_bytes, sniff::{mime_for, sniff_image}, thumbs::shrink_bytes};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde::Deserialize;
use std::path::Path;
use utoipa::ToSchema;

/// References are sent no larger than this on their longer side.
const REF_MAX_EDGE: u32 = 2048;
/// Where copies of reference images are kept, inside the board folder.
const REFS_DIR: &str = ".refs";

/// An image for a generation to work from. It has to be on the board: add it
/// there first.
#[derive(Deserialize, ToSchema, Clone, Debug)]
pub struct RefInput {
    /// An image item on the open board (any page), by id.
    pub item: String,
}

/// Prompts can point at a reference as `@Image1`, `@Image2`…: put it the way
/// the model expects (`name`, given the number). It has to be one of `count`.
pub fn name_images(prompt: &str, count: usize, name: impl Fn(usize) -> String) -> Result<String> {
    const TAG: &str = "@image";
    let mut out = String::new();
    let mut rest = prompt;
    while let Some(at) = rest.find('@') {
        let (before, tail) = rest.split_at(at);
        out.push_str(before);
        let digits = match tail.get(..TAG.len()) {
            Some(t) if t.eq_ignore_ascii_case(TAG) => tail[TAG.len()..].bytes().take_while(u8::is_ascii_digit).count(),
            _ => 0,
        };
        if digits == 0 {
            out.push('@');
            rest = &tail[1..];
            continue;
        }
        let end = TAG.len() + digits;
        match tail[TAG.len()..end].parse::<usize>() {
            Ok(n) if (1..=count).contains(&n) => out.push_str(&name(n)),
            _ => return Err(Error::invalid(format!("the prompt mentions {}, but {}", &tail[..end], match count {
                0 => "there are no reference images".to_string(),
                1 => "there's only 1 reference image".to_string(),
                n => format!("there are only {n} reference images"),
            }))),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    Ok(out)
}

impl AppState {
    /// Turn the references into images the model can take: each is copied
    /// (shrunk if large) into the board's `.refs` folder and encoded as a data URL.
    pub async fn prepare_refs(&self, root: &Path, refs: &[RefInput]) -> Result<Vec<(GenRef, String)>> {
        let mut out = vec![];
        for (n, r) in refs.iter().enumerate() {
            let which = || format!("reference {}", n + 1);
            let id = &r.item;
            let path = self.read(|b| {
                let it = b.item(id).ok_or_else(|| Error::invalid(format!("{}: there's no item {id} on this board", which())))?;
                if it.kind != Kind::Image {
                    return Err(Error::invalid(format!("{}: item {id} isn't an image", which())));
                }
                b.resolve(&it.file).ok_or_else(|| Error::invalid(format!("{}: the image file of item {id} is missing", which())))
            }).await?;
            let bytes = tokio::fs::read(&path).await?;
            let ext = match sniff_image(&bytes) {
                Some("svg") => return Err(Error::invalid(format!("{}: SVG images can't be used as references", which()))),
                Some(e) => e,
                None => return Err(Error::invalid(format!("{}: that isn't an image", which()))),
            };
            // Large pictures are shrunk: models don't need more, and it keeps the request small.
            let (bytes, ext) = tokio::task::spawn_blocking(move || match shrink_bytes(&bytes, REF_MAX_EDGE) {
                Some((small, e)) => (small, e),
                None => (bytes, ext),
            })
            .await
            .map_err(|e| Error::invalid(format!("couldn't prepare the reference: {e}")))?;
            let name = format!("{:016x}.{ext}", hash_bytes(&bytes));
            let dir = root.join(REFS_DIR);
            let dest = dir.join(&name);
            if !dest.is_file() {
                tokio::fs::create_dir_all(&dir).await?;
                tokio::fs::write(&dest, &bytes).await?;
            }
            let origin = GenRef { file: format!("{REFS_DIR}/{name}"), item: Some(id.clone()), url: None, role: None };
            let mime = mime_for(&dest);
            out.push((origin, format!("data:{mime};base64,{}", B64.encode(&bytes))));
        }
        Ok(out)
    }
}
