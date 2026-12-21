//! Items on the open board: adding, changing, removing them.

use super::views::{item_out, item_value};
use super::{AppState, DeletedOut};
use crate::board::{Item, ItemPatch, Place};
use crate::error::{Error, Result};
use serde_json::Value;

impl AppState {
    /// Everything about an item.
    pub async fn item(&self, id: &str) -> Result<Value> {
        self.read(|b| Ok(item_value(b, b.item(id).ok_or_else(|| Error::not_found("no such item"))?))).await
    }

    pub async fn add_text(&self, text: &str, place: Place) -> Result<Value> {
        if text.trim().is_empty() {
            return Err(Error::invalid("text is empty"));
        }
        self.write(|b| { let item = b.add_text(text, place)?; Ok(item_value(b, &item)) }).await
    }

    /// Add an image or a video, from its bytes.
    pub async fn add_media(&self, bytes: &[u8], name: &str, place: Place, source: Option<String>) -> Result<Value> {
        self.write(|b| { let item = b.add_media(bytes, name, place, source)?; Ok(item_value(b, &item)) }).await
    }

    /// Keep a still of a video (the browser makes it, as the server can't decode every video).
    pub async fn set_poster(&self, id: &str, jpeg: &[u8]) -> Result<Value> {
        self.write(|b| { let item = b.set_poster(id, jpeg)?; Ok(item_value(b, &item)) }).await
    }

    pub async fn update(&self, id: &str, mut patch: ItemPatch, to_front: bool) -> Result<Value> {
        self.write(|b| {
            if to_front {
                patch.z = Some(b.next_z());
            }
            let item = b.update(id, patch)?;
            Ok(item_value(b, &item))
        }).await
    }

    /// Show an item on one more page.
    pub async fn show_on_page(&self, id: &str, place: Place) -> Result<Value> {
        self.write(|b| { let item = b.show_on_page(id, place)?; Ok(item_value(b, &item)) }).await
    }

    pub async fn delete(&self, id: &str) -> Result<DeletedOut> {
        self.write(|b| {
            let d = b.delete(id)?;
            Ok(DeletedOut { ok: true, item: item_out(b, &d.item), trashed: d.trashed })
        }).await
    }

    /// Put back a removed item (undo).
    pub async fn restore(&self, item: Item, trashed: Option<&str>) -> Result<Value> {
        self.write(|b| { let item = b.restore(item, trashed)?; Ok(item_value(b, &item)) }).await
    }
}
