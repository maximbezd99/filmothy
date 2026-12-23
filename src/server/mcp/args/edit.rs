use serde::Deserialize;
use serde_json::Value;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
pub struct EditBoard {
    /// The edits, made in order, all or none. Each is an object with `op`. `?`: may be left out.
    ///
    /// `items` says which: a list of numbers ([412, 413]), `"@1"` (what edit 1 of this list made or laid out), or what they
    /// are, with the filters of get_items: {page?, tag?, untagged?, kind?, text?, pattern?, under?, within?, all?}, e.g.
    /// {"page":"Takes","text":"S07"}. `expect`: how many that should be; if it's not, nothing is changed and the error lists them.
    ///
    /// `to` says where: {page?, zone?} a free spot there; {x, y, page?}; or {below: 412} / {right_of: 412} the first free spot
    /// beside an item. Without a page, x and y are on the first one, or for move and arrange on the page the items are on.
    /// gap?: px between things (24). `columns`: how many in a row (left out: as many as fit the zone, or a square).
    ///
    /// - `add_text` {text | texts: [...], to? | above?: items, columns?, width? (320), font_size? (28), tags?}
    ///   above: a name over each of these items, as wide as it, in their order (leave a gap of 60 or so when laying them out).
    /// - `update` {items, text?, caption?, width?, font_size?, add_tags?, remove_tags?, priority? (default | disabled), to_front?,
    ///   expect?}: only what's given changes. A tag that isn't there yet is made. caption is also a timeline's or character's name.
    ///   e.g. {"op":"update","items":{"page":"Notes","text":"overtime"},"add_tags":["Budget"]}
    /// - `replace_text` {items, find | pattern, with, expect?}: in texts and captions; find: as it's written; pattern: a regular
    ///   expression, `with` may use its groups ($1). The way to change a part of a long text.
    /// - `move` {items, by: [dx, dy] | to, expect?}: together, as they lie. Also to another page.
    /// - `arrange` {items, to?, columns?, sort? (name | added), width?, expect?}: in tidy rows, none on top of another, in the
    ///   order given, or read. Without `to` they start where they are now, and may cover other things there: `to` finds a free
    ///   spot. width makes them all as wide.
    /// - `show` {items, to, columns?, sort?, width?, expect?}: on one more page too. Not copies: texts, captions and tags are shared.
    /// - `delete` {items, expect?}: from that page; into the trash for 7 days. Needs `expect` unless they're said by number.
    /// - `restore` {items, expect?}: from the trash, where they were (get_items with trash lists it).
    /// - `add_page` {page}, `rename_page` {page, name}, `delete_page` {page} (with all that's on it)
    /// - `add_tag` {tag, color?, skip?}, `update_tag` {tag, name?, color?, skip?}, `merge_tag` {tag, into}, `delete_tag` {tag}
    ///   color: gray, red, orange, yellow, green, blue, purple, pink. skip: leave what has it out of what you read.
    /// - `add_zone` {tag, around: items | page, x, y, width, height}, `update_zone` {zone, page?, tag?, x?, y?, width?, height?,
    ///   move_items?}, `delete_zone` {zone, page?}: a zone is said by its tag, or by its id if several have that tag.
    /// - `dismiss` {generation}: take a failed image's or video's placeholder off.
    /// - `undo` {rev}: take back all that revision did (yours: the `rev` a reply gave). What was changed again since stays.
    #[schema(value_type = Vec<Object>)]
    pub ops: Vec<Value>,
}
