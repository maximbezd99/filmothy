//! Adding what's at a link: an image or a video, or a web page's preview image.

use super::AppState;
use crate::board::Place;
use crate::error::{Error, Kind, Result};
use crate::media::sniff::{sniff_image, sniff_video, sniff_audio};
use serde_json::Value;

/// The largest file taken, uploaded or downloaded.
pub const MAX_UPLOAD: usize = 200 * 1024 * 1024;

impl AppState {
    /// Download an image or video from a URL into the board. If the URL is a web page,
    /// fall back to the page's preview image (og:image / twitter:image).
    pub async fn add_image_url(&self, url: &str, place: Place) -> Result<Value> {
        let url = reqwest::Url::parse(url.trim()).map_err(|_| Error::invalid("that doesn't look like a URL"))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(Error::invalid("only http(s) links are supported"));
        }
        let (mut bytes, mut final_url) = fetch(&self.http, url.clone()).await?;
        if sniff_image(&bytes).is_none() && sniff_video(&bytes).is_none() && sniff_audio(&bytes).is_none() {
            let html = String::from_utf8_lossy(&bytes[..bytes.len().min(512 * 1024)]).into_owned();
            let preview = find_preview_image(&html).and_then(|u| final_url.join(&u).ok());
            match preview {
                Some(img_url) => (bytes, final_url) = fetch(&self.http, img_url).await?,
                None => return Err(Error::new(Kind::Unreadable, "that link is not an image, a video or a sound")),
            }
        }
        let name = final_url
            .path_segments()
            .and_then(|mut segs| segs.next_back().map(str::to_string))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| url.host_str().unwrap_or("image").to_string());
        self.add_media(&bytes, &name, place, Some(url.to_string())).await
    }
}


async fn fetch(http: &reqwest::Client, url: reqwest::Url) -> Result<(Vec<u8>, reqwest::Url)> {
    let fail = |e: reqwest::Error| Error::upstream(format!("download failed: {e}"));
    // (longer than usual: it may be a video)
    let resp = http.get(url).timeout(std::time::Duration::from_secs(300)).send().await.map_err(fail)?.error_for_status().map_err(fail)?;
    if resp.content_length().is_some_and(|n| n as usize > MAX_UPLOAD) {
        return Err(Error::invalid("file is too large"));
    }
    let final_url = resp.url().clone();
    let bytes = resp.bytes().await.map_err(fail)?.to_vec();
    Ok((bytes, final_url))
}

/// Find `<meta property="og:image" content="...">` (or twitter:image) in HTML.
pub fn find_preview_image(html: &str) -> Option<String> {
    // (ASCII only: the same length, so the places found in it are places in `html`)
    let lower = html.to_ascii_lowercase();
    for key in ["og:image:secure_url", "og:image", "twitter:image"] {
        let mut from = 0;
        while let Some(pos) = lower[from..].find(key).map(|p| p + from) {
            from = pos + key.len();
            let Some(start) = lower[..pos].rfind("<meta") else { continue };
            let Some(end) = lower[pos..].find('>').map(|e| e + pos) else { continue };
            if lower[start..pos].contains('>') {
                continue;
            }
            let tag = &html[start..end];
            let tag_lower = &lower[start..end];
            // the key must be the attribute value, not just appear in content
            if !(tag_lower.contains(&format!("\"{key}\"")) || tag_lower.contains(&format!("'{key}'"))) {
                continue;
            }
            if let Some(c) = tag_lower.find("content=") {
                let rest = &tag[c + 8..];
                let Some(quote) = rest.chars().next() else { continue };
                let value = if quote == '"' || quote == '\'' {
                    rest[1..].split(quote).next()
                } else {
                    rest.split(|ch: char| ch.is_whitespace() || ch == '/').next()
                };
                if let Some(v) = value.filter(|v| !v.is_empty()) {
                    return Some(v.replace("&amp;", "&"));
                }
            }
        }
    }
    None
}
