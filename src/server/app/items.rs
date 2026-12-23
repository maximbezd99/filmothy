use super::views::{item_out, item_value};
use super::{AppState, DeletedOut};
use crate::board::{Board, Item, ItemPatch, Place};
use crate::error::{Error, Result};
use serde_json::Value;

impl AppState {
    /// The id of an item said by its number or its id.
    pub async fn item_id(&self, key: &str) -> Result<String> {
        self.read(|b| Ok(b.find_item(key)?.id.clone())).await
    }

    pub async fn item(&self, id: &str) -> Result<Value> {
        self.read(|b| Ok(item_value(b, b.find_item(id)?))).await
    }

    pub async fn add_text(&self, text: &str, place: Place) -> Result<Value> {
        if text.trim().is_empty() {
            return Err(Error::invalid("text is empty"));
        }
        self.write(|b| { let item = b.add_text(text, place)?; Ok(item_value(b, &item)) }).await
    }

    pub async fn add_media(&self, bytes: &[u8], name: &str, place: Place, source: Option<String>) -> Result<Value> {
        self.write(|b| { let item = b.add_media(bytes, name, place, source)?; Ok(item_value(b, &item)) }).await
    }

    /// A still the browser made, as the server can't decode every video.
    pub async fn set_poster(&self, id: &str, jpeg: &[u8]) -> Result<Value> {
        self.write(|b| { let id = b.find_item(id)?.id.clone(); let item = b.set_poster(&id, jpeg)?; Ok(item_value(b, &item)) }).await
    }

    pub async fn update(&self, id: &str, mut patch: ItemPatch, to_front: bool) -> Result<Value> {
        self.write(|b| {
            if to_front {
                patch.z = Some(b.next_z());
            }
            if let Some(tags) = &mut patch.tags {
                // The page sends all that an item has, and one of them may have been deleted just now.
                tags.retain(|t| b.find_tag(t).is_some() || !Board::is_id(t));
                *tags = tags.iter().map(|t| Ok(b.tag_named(t).map_err(|e| Error::invalid(e.msg))?.id.clone())).collect::<Result<_>>()?;
            }
            let id = b.find_item(id)?.id.clone();
            let item = b.update(&id, patch)?;
            Ok(item_value(b, &item))
        }).await
    }

    pub async fn show_on_page(&self, id: &str, place: Place) -> Result<Value> {
        self.write(|b| { let id = b.find_item(id)?.id.clone(); let item = b.show_on_page(&id, place)?; Ok(item_value(b, &item)) }).await
    }

    pub async fn delete(&self, id: &str) -> Result<DeletedOut> {
        if cfg!(windows) {
            self.close_videos();
        }
        self.write(|b| {
            let id = b.find_item(id)?.id.clone();
            let d = b.delete(&id)?;
            Ok(DeletedOut { ok: true, item: item_out(b, &d.item), trashed: d.trashed })
        }).await
    }

    pub async fn restore(&self, item: Item, trashed: Option<&str>) -> Result<Value> {
        self.write(|b| { let item = b.restore(item, trashed)?; Ok(item_value(b, &item)) }).await
    }
}
