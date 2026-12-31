use super::AppState;
use crate::board::Place;
use crate::error::{Error, ErrorKind, Result};
use crate::media::sniff::{sniff_image, sniff_video, sniff_audio};
use serde_json::Value;

pub const MAX_UPLOAD: usize = 200 * 1024 * 1024;

pub(super) fn too_large() -> Error {
    Error::invalid(format!("the file is too large: {} MB at most", MAX_UPLOAD >> 20))
}

impl AppState {
    pub async fn add_image_url(&self, url: &str, place: Place) -> Result<Value> {
        let (bytes, name, url) = self.download(url).await?;
        self.add_media(&bytes, &name, place, Some(url)).await
    }

    /// -> the file, a name for it, and the link. For a web page: its preview image.
    pub(super) async fn download(&self, url: &str) -> Result<(Vec<u8>, String, String)> {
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
                None => return Err(Error::new(ErrorKind::Unreadable, "that link is not an image, a video or a sound")),
            }
        }
        let name = final_url
            .path_segments()
            .and_then(|mut segs| segs.next_back().map(str::to_string))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| url.host_str().unwrap_or("image").to_string());
        Ok((bytes, name, url.to_string()))
    }
}

async fn fetch(http: &reqwest::Client, url: reqwest::Url) -> Result<(Vec<u8>, reqwest::Url)> {
    let fail = |e: reqwest::Error| Error::upstream(format!("download failed: {e}"));
    // Longer than the client's own limit: it may be a video.
    let mut resp = http.get(url).timeout(std::time::Duration::from_secs(300)).send().await.map_err(fail)?.error_for_status().map_err(fail)?;
    let (final_url, mut bytes) = (resp.url().clone(), vec![]);
    let fits = |n: usize| if n > MAX_UPLOAD { Err(too_large()) } else { Ok(()) };
    fits(resp.content_length().unwrap_or(0) as usize)?;
    while let Some(part) = resp.chunk().await.map_err(fail)? {
        fits(bytes.len() + part.len())?;
        bytes.extend_from_slice(&part);
    }
    Ok((bytes, final_url))
}

pub fn find_preview_image(html: &str) -> Option<String> {
    // ASCII only, so places found in it are places in `html`.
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
            // The key may also just appear in the content.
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
