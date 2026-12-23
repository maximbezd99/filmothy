mod board;
mod character;
mod generate;
mod timeline;

use super::args::OnBoard;
use crate::error::{Error, Result};
use crate::takes;
use serde_json::{Value, json};

/// What an assistant's program is told about a tool, so that it needn't ask the user about each call.
#[derive(Clone, Copy, PartialEq)]
pub enum Does {
    Reads,
    /// Changes the board, in a way that can be taken back.
    Edits,
    Deletes,
    /// Reaches beyond the board: the web, OpenRouter.
    Fetches,
    Spends,
}

/// All the others are about one board, and are told which by its id.
const OF_NO_BOARD: &[&str] = &["list_boards", "create_board", "get_user_screen", "list_models"];

pub struct Tool {
    pub name: &'static str,
    title: &'static str,
    description: &'static str,
    does: Does,
    takes: fn() -> Value,
}

impl Tool {
    pub fn json(&self) -> Value {
        let (does, mut takes) = (self.does, (self.takes)());
        if !OF_NO_BOARD.contains(&self.name) {
            let on = takes::of::<OnBoard>();
            takes["properties"]["board"] = on["properties"]["board"].clone();
            let required = [&on, &takes].into_iter().filter_map(|t| t["required"].as_array()).flatten();
            takes["required"] = required.cloned().collect();
        }
        json!({
            "name": self.name, "title": self.title, "description": self.description, "inputSchema": takes,
            "annotations": {
                "readOnlyHint": matches!(does, Does::Reads | Does::Fetches),
                "destructiveHint": does == Does::Deletes,
                "openWorldHint": matches!(does, Does::Fetches | Does::Spends),
            },
        })
    }
}

pub fn all() -> impl Iterator<Item = &'static Tool> {
    board::TOOLS.iter().chain(generate::TOOLS).chain(timeline::TOOLS).chain(character::TOOLS)
}

/// Takes the board's id out of what a tool was given.
pub fn take_board(tool: &str, args: &mut Value) -> Result<Option<String>> {
    if OF_NO_BOARD.contains(&tool) || !all().any(|t| t.name == tool) {
        return Ok(None);
    }
    let given = args.as_object_mut().and_then(|a| a.remove("board"));
    match serde_json::from_value(json!({ "board": given })) {
        Ok(OnBoard { board }) if !board.trim().is_empty() => Ok(Some(board)),
        _ => Err(Error::invalid(format!("nothing was done: {tool} needs `board`, the id of the board it's about"))),
    }
}
