//! Pages, tags and zones of the open board.

use super::AppState;
use crate::board::{Page, Tag, TagColor, Zone, ZonePatch};
use crate::error::Result;

impl AppState {
    pub async fn add_page(&self, name: &str) -> Result<Page> {
        self.write(|b| b.add_page(name)).await
    }

    /// Rename a page (found by id or name).
    pub async fn rename_page(&self, page: &str, name: &str) -> Result<Page> {
        self.write(|b| b.rename_page(page, name)).await
    }

    /// Delete a page (found by id or name) and its items. -> how many items went with it.
    pub async fn delete_page(&self, page: &str) -> Result<usize> {
        self.write(|b| b.delete_page(page)).await
    }

    /// The open board's pages (none if no board is open).
    pub async fn pages(&self) -> Vec<Page> {
        self.read(|b| Ok(b.pages().to_vec())).await.unwrap_or_default()
    }

    /// The open board's tags (none if no board is open).
    pub async fn tags(&self) -> Vec<Tag> {
        self.read(|b| Ok(b.tags().to_vec())).await.unwrap_or_default()
    }

    pub async fn add_tag(&self, name: &str, color: Option<TagColor>) -> Result<Tag> {
        self.write(|b| b.add_tag(name, color)).await
    }

    /// A tag, made with `skip` if that's asked for.
    pub async fn add_tag_with(&self, name: &str, color: Option<TagColor>, skip: Option<bool>) -> Result<Tag> {
        self.write(|b| {
            let tag = b.add_tag(name, color)?;
            match skip {
                Some(skip) if skip != tag.skip => b.update_tag(&tag.id, None, None, Some(skip)),
                _ => Ok(tag),
            }
        }).await
    }

    pub async fn update_tag(&self, key: &str, name: Option<&str>, color: Option<TagColor>, skip: Option<bool>) -> Result<Tag> {
        self.write(|b| b.update_tag(key, name, color, skip)).await
    }

    pub async fn delete_tag(&self, id: &str) -> Result<()> {
        self.write(|b| b.delete_tag(id)).await
    }

    /// Tag ids for tag names, creating tags that don't exist yet (for MCP).
    pub async fn tag_ids_for(&self, names: &[String]) -> Result<Vec<String>> {
        self.write(|b| names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()).map(|n| Ok(b.add_tag(n, None)?.id)).collect()).await
    }

    pub async fn add_zone(&self, tag: &str, page: Option<&str>, at: [f64; 4], id: Option<String>) -> Result<Zone> {
        self.write(|b| b.add_zone(tag, page, at, id)).await
    }

    pub async fn update_zone(&self, id: &str, patch: ZonePatch) -> Result<Zone> {
        self.write(|b| b.update_zone(id, patch)).await
    }

    pub async fn delete_zone(&self, id: &str) -> Result<()> {
        self.write(|b| b.delete_zone(id)).await
    }
}

