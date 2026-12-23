mod board;
mod character;

use serde_json::{Value, json};

pub struct Hints {
    read_only: bool,
    destructive: bool,
    idempotent: bool,
    /// Reaches beyond the board: the web, OpenRouter.
    open_world: bool,
}

impl Hints {
    fn json(&self) -> Value {
        let mut o = json!({ "openWorldHint": self.open_world });
        if self.read_only { o["readOnlyHint"] = json!(true); }
        if self.destructive { o["destructiveHint"] = json!(true); }
        if self.idempotent { o["idempotentHint"] = json!(true); }
        o
    }
}

pub struct Tool {
    pub name: &'static str,
    title: &'static str,
    description: &'static str,
    hints: Hints,
    takes: fn() -> Value,
}

impl Tool {
    pub fn json(&self) -> Value {
        json!({ "name": self.name, "title": self.title, "description": self.description, "inputSchema": (self.takes)(), "annotations": self.hints.json() })
    }
}

pub fn all() -> impl Iterator<Item = &'static Tool> {
    board::TOOLS.iter().chain(character::TOOLS)
}
