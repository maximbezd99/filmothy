use super::args::{AddMedia, EditBoard};
use super::lines::Lines;
use super::reply::text;
use crate::app::{AppState, NewFile, Shared, Together};
use crate::board::{Item, edit::read_edits};
use crate::error::Result;
use serde_json::Value;

pub async fn edit(s: &AppState, a: EditBoard) -> Result<Value> {
    let done = s.edit(&read_edits(a.ops)?).await?;
    let mut said = String::new();
    for (n, did) in done.did.iter().enumerate() {
        said += &if done.did.len() > 1 { format!("{}. {did}\n", n + 1) } else { format!("{did}\n") };
    }
    for w in &done.warnings {
        said += &format!("Look: {w}\n");
    }
    said += &match done.rev {
        Some(rev) => format!("Revision {rev} (to take it back: {{\"op\":\"undo\",\"rev\":{rev}}})"),
        None => "Nothing to take back: every item, page, tag and zone is as it was".to_string(),
    };
    Ok(text(&said))
}

pub async fn add_media(s: &Shared, a: AddMedia) -> Result<Value> {
    let files = a.files.into_iter().map(|f| NewFile { src: f.src, caption: f.caption }).collect();
    let added = s.add_files(files, Together { to: a.to, width: a.width, columns: a.columns }).await?;
    let mut said = match rows(s, &added.items).await {
        Ok(rows) => rows,
        Err(e) => format!("{} added, but {}.\n", added.items.len(), e.msg),
    };
    if !added.failed.is_empty() {
        said += &format!("Not added: {}\n", added.failed.join("; "));
    }
    if !added.coming.is_empty() {
        said += &format!("Still coming, and put on the board by themselves once they're there, within 5 minutes if at all: {}. Don't add them again.\n",
            added.coming.join("; "));
    }
    Ok(text(said.trim_end()))
}

/// What was just made.
pub async fn rows(s: &AppState, ids: &[String]) -> Result<String> {
    s.read(|b| {
        let items: Vec<&Item> = ids.iter().filter_map(|id| b.item(id)).collect();
        let lines = Lines::new(b, &items, true);
        Ok(items.iter().map(|i| lines.row(i) + "\n").collect())
    }).await
}
