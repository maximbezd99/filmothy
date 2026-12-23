use super::AppState;
use crate::board::edit::Edit;
use crate::board::{Which, Board};
use crate::error::{Error, ErrorKind, Result};
use serde::Serialize;
use utoipa::ToSchema;

/// What a list of edits did.
#[derive(Serialize, ToSchema, Debug)]
pub struct EditsOut {
    /// The revision this made: an edit `undo` with it takes all of it back. Left out if there's nothing to take back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<u64>,
    /// What each edit did, in words.
    pub did: Vec<String>,
    /// The numbers of the items each edit made, moved or laid out.
    pub made: Vec<Vec<u32>>,
    /// What to look at: things that lie on each other now, what an `undo` had to leave.
    pub warnings: Vec<String>,
}

impl AppState {
    /// All of them or none, as one revision.
    pub async fn edit(&self, ops: &[Edit]) -> Result<EditsOut> {
        if cfg!(windows) {
            self.close_videos();
        }
        let mut app = self.app.lock().await;
        let on = self.named(&mut app)?;
        let id = on.board.id().to_string();
        let done = self.none_unread(&on.board, ops).and_then(|_| on.board.edit(ops, &|rev| self.history.past(&id, rev)));
        let rev = self.commit(on)?;
        let done = done?;
        let numbers = |ids: &Vec<String>| ids.iter().filter_map(|id| on.board.item(id)).map(|i| i.n).collect();
        Ok(EditsOut { rev, did: done.did, made: done.made.iter().map(numbers).collect(), warnings: done.warnings })
    }

    /// A text isn't written over with what an assistant made of it before someone else changed it.
    fn none_unread(&self, b: &Board, ops: &[Edit]) -> Result<()> {
        let written = |op: &Edit| matches!(op, Edit::Update { items: Which::These(_), text: Some(_), .. });
        if !ops.iter().any(written) {
            return Ok(());
        }
        let unread = self.unread(b);
        for op in ops {
            let Edit::Update { items: Which::These(keys), text: Some(_), .. } = op else { continue };
            if let Some(i) = keys.iter().filter_map(|k| b.find_item(k).ok()).find(|i| unread.contains(&i.file)) {
                self.shown(b, [i.file.as_str()]);
                return Err(Error::new(ErrorKind::Conflict, format!(
                    "the text of #{} was, or may have been, changed by someone else since you last read it. Nothing was changed. It says now:\n{}\n\
                     To change a part of it, use replace_text; to write over it all the same, send this again", i.n, b.read_text(i))));
            }
        }
        Ok(())
    }
}
