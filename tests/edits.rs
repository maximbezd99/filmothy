//! Property tests of the edits assistants make (`edit_board`, `POST /api/edits`): `cargo test --test edits`.
//! A failure proptest finds isn't kept in a file: it becomes a `regression_` test here.

mod common;

use common::{Live, tempdir};
use filmothy::board::{Board, Item, Job, Kind, Past, Place, edit::{Done, read_edits}};
use filmothy::error::{Error, Result};
use proptest::prelude::*;
use serde_json::{Value, json};
use std::{collections::{BTreeMap, HashMap, HashSet}, sync::Arc};

const PNG: &[u8] = include_bytes!("files/tall.png");

struct Edited {
    live: Live,
    past: HashMap<u64, Arc<Past>>,
    /// Every number ever seen, and whose it is.
    numbers: HashMap<u32, String>,
    _dir: tempdir::Dir,
}

impl Edited {
    /// Three pages, two tags, a zone, texts and pictures.
    fn new() -> Edited {
        let dir = tempdir::Dir::new();
        let mut b = Board::open(&dir.0).unwrap();
        for p in ["Takes", "Notes"] { b.add_page(p).unwrap(); }
        for n in 0..6 {
            let at = |page: &str| Place { page: Some(page.into()), x: Some(n as f64 * 90.0), y: Some(n as f64 * 40.0), ..Default::default() };
            b.add_text(&format!("note {n} about the ferry"), at("Notes")).unwrap();
            b.add_media(PNG, &format!("S{n:02}a take 1.png"), at("Takes"), None).unwrap();
        }
        b.add_zone("Mess", Some("Takes"), [0.0, 0.0, 300.0, 300.0], None).unwrap();
        b.add_tag("Night", None).unwrap();
        let mut e = Edited { live: Live::new(b), past: HashMap::new(), numbers: HashMap::new(), _dir: dir };
        e.keep();
        e
    }

    /// As `AppState::commit` does. -> the revision, if it can be taken back.
    fn keep(&mut self) -> Option<u64> {
        let changes = self.live.b.take_changes();
        let past = Past::of(&self.live.b, &changes);
        if changes.index { self.live.b.save().unwrap(); }
        self.live.rev += 1;
        let made = (!past.is_empty()).then_some(self.live.rev);
        self.past.insert(self.live.rev, Arc::new(past));
        for i in self.live.b.items() {
            assert!(i.n > 0, "every item has a number");
            let whose = self.numbers.entry(i.n).or_insert_with(|| i.id.clone());
            assert_eq!(whose, &i.id, "a number is never given to another item");
        }
        assert_eq!(self.live.b.items().iter().map(|i| i.n).collect::<HashSet<_>>().len(), self.live.b.items().len(), "numbers are unique");
        made
    }

    fn edit(&mut self, ops: &[Value]) -> Result<(Option<u64>, Done)> {
        let ops = read_edits(ops.to_vec())?;
        let past = &self.past;
        let done = self.live.b.edit(&ops, &|rev| past.get(&rev).cloned().ok_or_else(|| Error::not_found("no such revision")))?;
        Ok((self.keep(), done))
    }
}

/// All a user can see of the board. The order of the items, their numbers and the trash are left out.
fn seen(b: &Board) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for i in b.items() {
        let text = if i.kind == Kind::Text { std::fs::read_to_string(b.root().join(&i.file)).unwrap() } else { String::new() };
        let mut tags = i.tags.clone();
        tags.sort();
        out.insert(format!("item {}", i.id), format!("{:?}", (&i.page, i.x, i.y, i.w, i.font, &i.caption, tags, i.priority, text)));
    }
    for t in b.tags() { out.insert(format!("tag {}", t.id), format!("{t:?}")); }
    for z in b.zones() { out.insert(format!("zone {}", z.id), format!("{z:?}")); }
    out.insert("pages".into(), format!("{:?}", b.pages().iter().map(|p| (&p.id, &p.name)).collect::<Vec<_>>()));
    out
}

fn same(now: &BTreeMap<String, String>, then: &BTreeMap<String, String>, what: &str) {
    let mut out = vec![];
    for k in then.keys().chain(now.keys()).collect::<std::collections::BTreeSet<_>>() {
        if now.get(k) != then.get(k) { out.push(format!("{k}\n   is {:?}\n  not {:?}", now.get(k), then.get(k))) }
    }
    assert!(out.is_empty(), "{what}:\n{}", out.join("\n"));
}

/// Every file in the board's folder, but for the index: what's in it is compared by `seen`.
fn files(b: &Board) -> Vec<String> {
    fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            if e.path().is_dir() { walk(&e.path(), out) } else { out.push(e.path().display().to_string()) }
        }
    }
    let mut out = vec![];
    walk(b.root(), &mut out);
    out.retain(|f| !f.contains(".json"));
    out.sort();
    out
}

fn size(b: &Board, i: &Item) -> (f64, f64) {
    let text = if i.kind == Kind::Text { std::fs::read_to_string(b.root().join(&i.file)).unwrap() } else { String::new() };
    (i.w, i.rough_height(&text))
}

fn overlap(b: &Board, x: &Item, y: &Item) -> bool {
    let ((xw, xh), (yw, yh)) = (size(b, x), size(b, y));
    x.page == y.page && x.x + 1.0 < y.x + yw && y.x + 1.0 < x.x + xw && x.y + 1.0 < y.y + yh && y.y + 1.0 < x.y + xh
}

fn items() -> impl Strategy<Value = Value> {
    prop_oneof![
        proptest::collection::vec(1u32..16, 1..5).prop_map(|v| json!(v)),
        Just(json!({ "page": "Takes" })),
        Just(json!({ "page": "Notes", "text": "ferry" })),
        Just(json!({ "tag": "Mess" })),
        Just(json!({ "tag": "Night" })),
        Just(json!({ "pattern": "^S0[0-2]" })),
        Just(json!("@1")),
    ]
}

fn to() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(json!({ "page": "Notes" })),
        Just(json!({ "page": "Takes", "zone": "Mess" })),
        (1u32..14).prop_map(|n| json!({ "below": n })),
        (1u32..14).prop_map(|n| json!({ "right_of": n, "gap": 10 })),
        (-500i32..500, -500i32..500).prop_map(|(x, y)| json!({ "x": x, "y": y, "page": "Takes" })),
        (-500i32..500, -500i32..500).prop_map(|(x, y)| json!({ "x": x, "y": y })),
        (-500i32..500).prop_map(|x| json!({ "x": x })),
    ]
}

fn op() -> impl Strategy<Value = Value> {
    let name = || prop_oneof![Just("Night"), Just("Mess"), Just("Fresh"), Just("Dawn")];
    let page = || prop_oneof![Just("Takes"), Just("Notes"), Just("Default"), Just("Extra")];
    prop_oneof![
        4 => (proptest::collection::vec("[a-z ]{0,40}", 1..5), to(), 1usize..4)
            .prop_map(|(t, to, c)| json!({ "op": "add_text", "texts": t, "to": to, "columns": c })),
        4 => (items(), name(), name()).prop_map(|(i, a, r)| json!({ "op": "update", "items": i, "add_tags": [a], "remove_tags": [r] })),
        2 => (items(), 20u32..500).prop_map(|(i, w)| json!({ "op": "update", "items": i, "width": w, "priority": "disabled", "to_front": true })),
        2 => (1u32..14, "[a-z]{1,9}").prop_map(|(n, t)| json!({ "op": "update", "items": [n], "caption": t })),
        2 => items().prop_map(|i| json!({ "op": "replace_text", "items": i, "find": "ferry", "with": "barge" })),
        3 => (items(), to()).prop_map(|(i, to)| json!({ "op": "move", "items": i, "to": to })),
        2 => (items(), -300i32..300).prop_map(|(i, d)| json!({ "op": "move", "items": i, "by": [d, -d] })),
        4 => (items(), to(), 1usize..4).prop_map(|(i, to, c)| json!({ "op": "arrange", "items": i, "to": to, "columns": c, "sort": "name" })),
        2 => items().prop_map(|i| json!({ "op": "arrange", "items": i })),
        2 => (items(), page()).prop_map(|(i, p)| json!({ "op": "show", "items": i, "to": { "page": p } })),
        3 => proptest::collection::vec(1u32..16, 1..4).prop_map(|n| json!({ "op": "delete", "items": n })),
        1 => proptest::collection::vec(1u32..16, 1..3).prop_map(|n| json!({ "op": "restore", "items": n })),
        1 => page().prop_map(|p| json!({ "op": "add_page", "page": p })),
        1 => page().prop_map(|p| json!({ "op": "delete_page", "page": p })),
        1 => (page(), "[a-z]{1,6}").prop_map(|(p, n)| json!({ "op": "rename_page", "page": p, "name": n })),
        1 => name().prop_map(|t| json!({ "op": "add_tag", "tag": t, "color": "red" })),
        1 => (name(), name()).prop_map(|(t, i)| json!({ "op": "merge_tag", "tag": t, "into": i })),
        1 => name().prop_map(|t| json!({ "op": "delete_tag", "tag": t })),
        1 => (name(), items()).prop_map(|(t, i)| json!({ "op": "add_zone", "tag": t, "around": i })),
        1 => (name(), any::<bool>()).prop_map(|(t, m)| json!({ "op": "update_zone", "zone": t, "x": 40, "move_items": m })),
        1 => name().prop_map(|t| json!({ "op": "delete_zone", "zone": t })),
    ]
}

/// Moving things without saying which page leaves them on theirs.
fn stays(ops: &[Value], was: &BTreeMap<String, String>, now: &BTreeMap<String, String>) {
    let bare = |to: &Value| ["page", "zone", "below", "right_of"].iter().all(|k| to[k].is_null());
    let lay = |o: &Value| ["move", "arrange"].contains(&o["op"].as_str().unwrap()) && bare(&o["to"]);
    if !ops.iter().all(lay) { return }
    let page = |v: &String| v.split(',').next().map(String::from);
    for (k, v) in now.iter().filter(|(k, _)| k.starts_with("item ")) {
        assert_eq!(page(v), was.get(k).and_then(page), "{k} left its page after {ops:?}");
    }
}

/// Each list is made; then taken back; then made again, to go on from.
fn run(lists: &[Vec<Value>]) {
    let mut e = Edited::new();
    for ops in lists {
        let (was, had) = (seen(&e.live.b), files(&e.live.b));
        let (rev, _) = match e.edit(ops) {
            Ok(done) => done,
            Err(_) => {
                same(&seen(&e.live.b), &was, "a list that's refused changes nothing");
                assert_eq!(files(&e.live.b), had, "nor any file");
                continue;
            }
        };
        let after = seen(&e.live.b);
        stays(ops, &was, &after);
        let Some(rev) = rev else {
            same(&after, &was, &format!("nothing to take back is nothing changed, after {ops:?}"));
            continue;
        };
        let (undone, said) = e.edit(&[json!({ "op": "undo", "rev": rev })]).unwrap_or_else(|x| panic!("undoing {ops:?}: {}", x.msg));
        same(&seen(&e.live.b), &was, &format!("undo puts back what was there, after {ops:?}, and said {:?}", said.did));
        e.edit(&[json!({ "op": "undo", "rev": undone })]).unwrap();
        same(&seen(&e.live.b), &after, &format!("undoing that does it again, after {ops:?}"));
    }
    let kept = seen(&e.live.b);
    same(&seen(&Board::open(e.live.b.root()).unwrap()), &kept, "it's all in the folder");
}

/// What `arrange` and `add_text` lay out lies apart from the rest of it, and (without x and y) from all else.
fn apart(before: &[Vec<Value>], lay: &Value) {
    let mut e = Edited::new();
    for ops in before { let _ = e.edit(ops); }
    let Ok((_, done)) = e.edit(std::slice::from_ref(lay)) else { return };
    let b = &e.live.b;
    let laid: Vec<&Item> = done.made[0].iter().filter_map(|id| b.item(id)).collect();
    for (k, x) in laid.iter().enumerate() {
        for y in &laid[k + 1..] {
            assert!(!overlap(b, x, y), "#{} and #{} lie on each other after {lay}", x.n, y.n);
        }
        if lay["to"].is_object() && lay["to"]["x"].is_null() {
            for y in b.items().iter().filter(|y| !laid.iter().any(|l| l.id == y.id)) {
                assert!(!overlap(b, x, y), "#{} was put on #{} by {lay}", x.n, y.n);
            }
        }
    }
}

#[test]
fn regression_moved_to_a_spot_stays_on_its_page() {
    run(&[vec![json!({ "op": "move", "items": [1], "to": { "x": 700, "y": 20 } })], vec![json!({ "op": "arrange", "items": [1, 3], "to": { "y": 900 } })]]);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 160, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn what_was_made_covers_nothing_its_spot_left_free(
        others in proptest::collection::vec((-500.0..900.0f64, -500.0..1500.0f64, 20.0..600.0f64), 0..12),
        (w, h, shape) in (20.0..800.0f64, 20.0..800.0f64, 0.2..5.0f64), captioned in any::<bool>(),
    ) {
        let dir = tempdir::Dir::new();
        let mut b = Board::open(&dir.0).unwrap();
        let page = b.pages()[0].id.clone();
        for (x, y, w) in others {
            b.add_media(PNG, "a.png", Place { x: Some(x), y: Some(y), w: Some(w), ..Default::default() }, None).unwrap();
        }
        let caption = if captioned { "a pier".to_string() } else { String::new() };
        let held = Job { polling_url: String::new(), x: 0.0, y: 0.0, w, h, page, caption, title: None };
        let is = b.width_in(&held, shape);
        prop_assert!(is <= w && is >= 20.0f64.min(w), "{is} wide, of {w}");
        for i in b.items() {
            let high = size(&b, i).1;
            let meets = |w: f64, h: f64| i.x < w - 1.0 && i.x + i.w > 1.0 && i.y < h - 1.0 && i.y + high > 1.0;
            prop_assert!(!meets(is, is / shape) || meets(w, h.max(20.0 / shape)), "covers {}", i.n);
        }
        // Not smaller than it has to be.
        prop_assert!(is == w || is / shape >= h - 1.0 / shape || is == 20.0, "{is} wide, though {h} was free");
    }

    #[test]
    fn all_or_none_and_back(lists in proptest::collection::vec(proptest::collection::vec(op(), 1..5), 1..8)) {
        run(&lists);
    }

    #[test]
    fn laid_out_apart(
        before in proptest::collection::vec(proptest::collection::vec(op(), 1..3), 0..4),
        i in items(), t in to(), c in proptest::option::of(1usize..5), texts in any::<bool>(),
    ) {
        let lay = match texts {
            true => json!({ "op": "add_text", "texts": ["one", "a longer one, that wraps to more than a line of it", "three"], "to": t, "columns": c }),
            false => json!({ "op": "arrange", "items": i, "to": t, "columns": c }),
        };
        apart(&before, &lay);
    }
}
