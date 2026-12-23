use crate::board::{ItemKey, Place, Priority, TagColor, Which};
use crate::error::{Error, Result};
use serde::Deserialize;
use serde_json::Value;
use utoipa::ToSchema;

/// Where something goes: at `x` and `y`, in a free spot in a `zone`, or in the first free spot
/// `below` or `right_of` an item, `gap` px from it and from each other. With just a `page`: to the right of what's there.
#[derive(Deserialize, Default, Clone, Debug, PartialEq, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct To {
    pub page: Option<String>,
    pub zone: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub below: Option<ItemKey>,
    pub right_of: Option<ItemKey>,
    pub gap: Option<f64>,
}

impl To {
    pub fn place(self, w: Option<f64>, font: Option<f64>, caption: Option<String>) -> Place {
        let To { page, zone, x, y, below, right_of, gap } = self;
        Place { x, y, w, font, caption, page, zone, below, right_of, gap }
    }

    /// Whether it says which page, by its name or by what's on it.
    pub fn says_page(&self) -> bool {
        self.page.is_some() || self.zone.is_some() || self.below.is_some() || self.right_of.is_some()
    }

    /// Whether it says more than the page.
    pub fn is_spot(&self) -> bool {
        self.x.is_some() || self.y.is_some() || self.zone.is_some() || self.below.is_some() || self.right_of.is_some()
    }
}

/// What to lay things out by. Numbers in names count as numbers: "frame 2" comes before "frame 10".
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    /// Its caption, or its text.
    Name,
    /// When it was added.
    Added,
}

/// One edit of the board. `items` are numbers (or ids), `"@2"` for what the second edit of the same list made or
/// laid out, or an object saying which (see `Pick`), looked up when its turn comes.
#[derive(Deserialize, Clone, Debug, ToSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    /// Add a text, or several (`texts`), laid out in `columns`; or one `above` each of these items, as wide as it, in their order.
    AddText {
        text: Option<String>,
        texts: Option<Vec<String>>,
        #[schema(value_type = Option<Value>)]
        above: Option<Which>,
        #[serde(default)]
        to: To,
        columns: Option<usize>,
        width: Option<f64>,
        font_size: Option<f64>,
        #[serde(default)]
        tags: Vec<String>,
    },
    /// Change items: only what's given.
    Update {
        #[schema(value_type = Value)]
        items: Which,
        text: Option<String>,
        caption: Option<String>,
        width: Option<f64>,
        font_size: Option<f64>,
        priority: Option<Priority>,
        #[serde(default)]
        add_tags: Vec<String>,
        #[serde(default)]
        remove_tags: Vec<String>,
        /// Draw them on top of everything.
        #[serde(default)]
        to_front: bool,
        /// Refuse, unless it's this many items.
        expect: Option<usize>,
    },
    /// Replace a phrase (`find`, as it's written) or what a regular expression matches (`pattern`; `with` may say `$1`) in texts and captions.
    ReplaceText {
        #[schema(value_type = Value)]
        items: Which,
        find: Option<String>,
        pattern: Option<String>,
        with: String,
        expect: Option<usize>,
    },
    /// Move items as a group: `by` so many px, or `to` a place.
    Move {
        #[schema(value_type = Value)]
        items: Which,
        by: Option<[f64; 2]>,
        to: Option<To>,
        expect: Option<usize>,
    },
    /// Lay items out in rows of `columns`, none on top of another.
    Arrange {
        #[schema(value_type = Value)]
        items: Which,
        #[serde(default)]
        to: To,
        columns: Option<usize>,
        sort: Option<Sort>,
        /// Make them all this wide.
        width: Option<f64>,
        expect: Option<usize>,
    },
    /// Show items on one more page, laid out in rows of `columns`: the same things, not copies.
    Show {
        #[schema(value_type = Value)]
        items: Which,
        to: To,
        columns: Option<usize>,
        sort: Option<Sort>,
        width: Option<f64>,
        expect: Option<usize>,
    },
    /// Delete items. They stay in the trash for 7 days. `expect` is needed unless they're said by number.
    Delete {
        #[schema(value_type = Value)]
        items: Which,
        expect: Option<usize>,
    },
    /// Put items back from the trash, where they were.
    Restore {
        #[schema(value_type = Value)]
        items: Which,
        expect: Option<usize>,
    },
    AddPage { page: String },
    RenamePage { page: String, name: String },
    /// Delete a page and everything on it.
    DeletePage { page: String },
    AddTag { tag: String, color: Option<TagColor>, #[serde(default)] skip: bool },
    /// `skip`: leave items with it out of what assistants read, unless they ask for it.
    UpdateTag { tag: String, name: Option<String>, color: Option<TagColor>, skip: Option<bool> },
    /// Give everything that has `tag` (zones too) the tag `into` instead, and delete `tag`.
    MergeTag { tag: String, into: String },
    DeleteTag { tag: String },
    /// Take the placeholder of a failed image or video off the board.
    Dismiss { generation: String },
    /// A zone gives its tag to everything in it: at `x`, `y`, `width`, `height`, or `around` items.
    AddZone {
        tag: String,
        page: Option<String>,
        x: Option<f64>, y: Option<f64>, width: Option<f64>, height: Option<f64>,
        #[schema(value_type = Option<Value>)]
        around: Option<Which>,
    },
    /// `move_items`: what's in it moves along.
    UpdateZone {
        /// Its tag, or its id.
        zone: String,
        page: Option<String>,
        tag: Option<String>,
        x: Option<f64>, y: Option<f64>, width: Option<f64>, height: Option<f64>,
        #[serde(default)]
        move_items: bool,
    },
    DeleteZone { zone: String, page: Option<String> },
    /// Take back what an earlier list of edits did (its `rev`). What was changed again since stays as it is.
    Undo { rev: u64 },
}

impl Edit {
    pub fn name(&self) -> &'static str {
        match self {
            Edit::AddText { .. } => "add_text",
            Edit::Update { .. } => "update",
            Edit::ReplaceText { .. } => "replace_text",
            Edit::Move { .. } => "move",
            Edit::Arrange { .. } => "arrange",
            Edit::Show { .. } => "show",
            Edit::Delete { .. } => "delete",
            Edit::Restore { .. } => "restore",
            Edit::AddPage { .. } => "add_page",
            Edit::RenamePage { .. } => "rename_page",
            Edit::DeletePage { .. } => "delete_page",
            Edit::AddTag { .. } => "add_tag",
            Edit::UpdateTag { .. } => "update_tag",
            Edit::MergeTag { .. } => "merge_tag",
            Edit::DeleteTag { .. } => "delete_tag",
            Edit::AddZone { .. } => "add_zone",
            Edit::UpdateZone { .. } => "update_zone",
            Edit::DeleteZone { .. } => "delete_zone",
            Edit::Dismiss { .. } => "dismiss",
            Edit::Undo { .. } => "undo",
        }
    }
}

const NAMES: &str = "add_text, update, replace_text, move, arrange, show, delete, restore, add_page, rename_page, delete_page, \
add_tag, update_tag, merge_tag, delete_tag, add_zone, update_zone, delete_zone, dismiss, undo";

/// Each read on its own, so that the error says which one is wrong.
pub fn read_edits(list: Vec<Value>) -> Result<Vec<Edit>> {
    if list.is_empty() {
        return Err(Error::invalid("`ops` is a list of edits, at least one"));
    }
    list.into_iter().enumerate().map(|(n, v)| {
        let op = v.get("op").and_then(Value::as_str).unwrap_or("?").to_string();
        let known = NAMES.split(", ").any(|k| k == op);
        serde_json::from_value(v).map_err(|e| Error::invalid(match known {
            true => format!("edit {} ({op}) can't be read: {e}. Nothing was changed.", n + 1),
            false => format!("edit {}: there's no op `{op}` (there are {NAMES}). Nothing was changed.", n + 1),
        }))
    }).collect()
}

