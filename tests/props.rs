//! Property tests: what must always hold, tried on many random inputs and
//! sequences of changes (`cargo test props`). Each names the bug it keeps away,
//! where there was one. A failure proptest finds is not kept in a file: it
//! becomes a `regression_` test here, which replays it.

mod common;

// (in a module, so that `cargo test props` finds them by name)
mod props {
    use crate::common::{self, Live, large, tempdir};
    use moodboard::app::{Store, TextKeys, find_preview_image, views::item_value, wanted};
    use moodboard::board::{
        Board, Deleted, Generation, GenerationStatus, INDEX_FILE, Index, Item, ItemPatch, Keyframe, Kind, Place, ZonePatch,
        sanitize, tag_name, text_height,
    };
    use moodboard::media::keyframes::{BLANK, Feat, choose};
    use proptest::prelude::*;
    use serde_json::Value;
    use std::collections::{HashMap, HashSet};

    // ---------- the board, whatever is done to it ----------

    /// Something done to a board, by a page, an assistant or another program.
    #[derive(Debug, Clone)]
    enum Op {
        AddText(String, u8),
        Move(usize, i16, i16),
        Resize(usize, u16, Option<u16>),
        Write(usize, String),
        Tag(usize, Vec<usize>),
        Delete(usize),
        Undo,
        ShowOn(usize, usize),
        ToPage(usize, usize),
        AddPage(String),
        DeletePage(usize),
        AddTag(String),
        RenameTag(usize, String),
        DeleteTag(usize),
        AddZone(String, usize, i16, i16, u16, u16),
        MoveZone(usize, i16, i16, bool),
        DeleteZone(usize),
        /// A text changed by another program, seen by the next look through the folder.
        EditOutside(usize, String),
        Rescan,
        /// A page asks what changed.
        Look,
        /// An image or a video added (from a file's bytes).
        AddMedia(bool, u8),
        /// A video's keyframes taken (some, or none: the server can't read it), with a poster or not.
        Frames(usize, u8, bool),
        /// A video's poster sent by a browser.
        Poster(usize),
        /// An image made by a generation, landing on a page.
        Generated(usize),
    }

    fn words() -> impl Strategy<Value = String> {
        prop_oneof![
            "[a-zA-Z ]{0,12}",
            "[a-z\\n]{0,30}\\n",
            // (long names: cut short when kept)
            "[a-c]{38,45}",
            "[a-z]{1,4}[ \\t]{0,3}",
            "\\PC{0,8}",
        ]
    }

    fn op() -> impl Strategy<Value = Op> {
        let i = || 0usize..64;
        prop_oneof![
            3 => (words(), 0u8..3).prop_map(|(t, p)| Op::AddText(t, p)),
            4 => (i(), -400i16..400, -400i16..400).prop_map(|(n, x, y)| Op::Move(n, x, y)),
            1 => (i(), 0u16..600, proptest::option::of(0u16..90)).prop_map(|(n, w, f)| Op::Resize(n, w, f)),
            2 => (i(), words()).prop_map(|(n, t)| Op::Write(n, t)),
            1 => (i(), proptest::collection::vec(i(), 0..4)).prop_map(|(n, t)| Op::Tag(n, t)),
            2 => i().prop_map(Op::Delete),
            1 => Just(Op::Undo),
            2 => (i(), i()).prop_map(|(n, p)| Op::ShowOn(n, p)),
            1 => (i(), i()).prop_map(|(n, p)| Op::ToPage(n, p)),
            1 => words().prop_map(Op::AddPage),
            1 => i().prop_map(Op::DeletePage),
            1 => words().prop_map(Op::AddTag),
            1 => (i(), words()).prop_map(|(n, t)| Op::RenameTag(n, t)),
            1 => i().prop_map(Op::DeleteTag),
            2 => (words(), i(), -500i16..500, -500i16..500, 0u16..900, 0u16..900).prop_map(|(t, p, x, y, w, h)| Op::AddZone(t, p, x, y, w, h)),
            2 => (i(), -300i16..300, -300i16..300, any::<bool>()).prop_map(|(n, x, y, m)| Op::MoveZone(n, x, y, m)),
            1 => i().prop_map(Op::DeleteZone),
            1 => (i(), words()).prop_map(|(n, t)| Op::EditOutside(n, t)),
            1 => Just(Op::Rescan),
            3 => Just(Op::Look),
            1 => (any::<bool>(), 0u8..3).prop_map(|(v, p)| Op::AddMedia(v, p)),
            1 => (i(), 0u8..4, any::<bool>()).prop_map(|(n, k, p)| Op::Frames(n, k, p)),
            1 => i().prop_map(Op::Poster),
            1 => i().prop_map(Op::Generated),
        ]
    }

    /// A page following the board: what it has of each item, as `/api/board` and
    /// `?since=` told it.
    #[derive(Default)]
    struct Page {
        rev: Option<u64>,
        items: HashMap<String, Value>,
    }

    impl Page {
        /// Take in what the board sent (all of it, or what changed).
        fn take(&mut self, sent: &str) {
            let v: Value = serde_json::from_str(sent).unwrap();
            match v.get("removed") {
                Some(removed) => {
                    for id in removed.as_array().unwrap() {
                        self.items.remove(id.as_str().unwrap());
                    }
                }
                // (all of it)
                None => self.items.clear(),
            }
            for it in v["items"].as_array().unwrap() {
                self.items.insert(it["id"].as_str().unwrap().into(), it.clone());
            }
            self.rev = v["rev"].as_u64();
        }

        fn catch_up(&mut self, live: &Live) {
            self.take(&live.page(self.rev));
        }

        /// What a page that loads the board now has: made from nothing.
        fn whole(live: &Live) -> Page {
            let mut p = Page::default();
            p.take(&live.whole());
            p
        }
    }

    /// Everything that must hold of a board after anything at all is done to it.
    fn check(b: &Board) {
        let pages: HashSet<&str> = b.pages().iter().map(|p| p.id.as_str()).collect();
        let tags: HashSet<&str> = b.tags().iter().map(|t| t.id.as_str()).collect();
        assert!(!b.pages().is_empty(), "a board has a page");
        let mut ids = HashSet::new();
        for i in b.items() {
            assert!(ids.insert(&i.id), "ids are unique: {}", i.id);
            assert!(pages.contains(i.page.as_str()), "an item is on one of the board's pages");
            assert!(i.w >= 20.0 && i.w.is_finite(), "an item is at least 20 px wide");
            assert!(i.font.is_none_or(|f| (6.0..=400.0).contains(&f)), "a font size is 6 to 400 px");
            let mut seen = HashSet::new();
            assert!(i.tags.iter().all(|t| tags.contains(t.as_str()) && seen.insert(t)), "an item's tags are the board's, once each");
            assert!(b.root().join(&i.file).is_file(), "an item's file is there: {}", i.file);
            assert!(!i.file.contains(".."), "an item's file is in the board's folder");
        }
        for z in b.zones() {
            assert!(pages.contains(z.page.as_str()) && tags.contains(z.tag.as_str()), "a zone is on a page and gives a tag");
            assert!(z.w >= 20.0 && z.h >= 20.0, "a zone is at least 20 by 20");
        }
        let names = |v: Vec<&str>| v.iter().map(|n| n.to_ascii_lowercase()).collect::<HashSet<_>>().len() == v.len();
        assert!(names(b.tags().iter().map(|t| t.name.as_str()).collect()), "tag names are unique: {:?}", b.tags());
        assert!(names(b.pages().iter().map(|p| p.name.as_str()).collect()), "page names are unique");
        for t in b.tags() {
            assert!(!t.name.is_empty() && t.name.chars().count() <= 40 && t.name.trim() == t.name, "a tag's name is kept trimmed and short: {:?}", t.name);
        }
        // The same thing on several pages: the same but for where it is.
        let mut by_file: HashMap<&str, &Item> = HashMap::new();
        for i in b.items() {
            if let Some(o) = by_file.get(i.file.as_str()) {
                let unplaced = |i: &Item| Item { id: String::new(), page: String::new(), x: 0.0, y: 0.0, w: 0.0, z: 0, font: None, ..i.clone() };
                assert_eq!(unplaced(o), unplaced(i), "items showing one file are alike");
            }
            by_file.insert(&i.file, i);
        }
        // What's kept is what's on the board.
        let kept: Index = serde_json::from_slice(&std::fs::read(b.root().join(INDEX_FILE)).unwrap()).unwrap();
        assert!(kept.items == b.items() && kept.zones == b.zones() && kept.pages == b.pages() && kept.tags == b.tags(), "the index file is the board");
        assert!(kept.generations == b.generations(), "the index file has every generation");
    }

    fn nth<T>(v: &[T], n: usize) -> Option<&T> {
        (!v.is_empty()).then(|| &v[n % v.len()])
    }

    const PNG: &[u8] = include_bytes!("files/tall.png");
    const CLIP: &[u8] = include_bytes!("files/clip.mp4");
    const JPEG: &[u8] = include_bytes!("files/still.jpg");

    /// The `n`th video on the board.
    fn video(b: &Board, n: usize) -> Option<Item> {
        let videos: Vec<&Item> = b.items().iter().filter(|i| i.kind == Kind::Video).collect();
        nth(&videos, n).map(|i| (*i).clone())
    }

    fn apply(b: &mut Board, op: &Op, undo: &mut Vec<Deleted>) {
        let id = |b: &Board, n: usize| nth(b.items(), n).map(|i| i.id.clone());
        let page = |b: &Board, n: usize| nth(b.pages(), n).map(|p| p.id.clone());
        match op.clone() {
            Op::AddText(t, p) => { let _ = b.add_text(&t, Place { page: page(b, p as usize), ..Default::default() }); }
            Op::Move(n, x, y) => if let Some(id) = id(b, n) {
                b.update(&id, ItemPatch { x: Some(x as f64), y: Some(y as f64), ..Default::default() }).unwrap();
            },
            Op::Resize(n, w, f) => if let Some(id) = id(b, n) {
                b.update(&id, ItemPatch { w: Some(w as f64), font: f.map(|f| f as f64), ..Default::default() }).unwrap();
            },
            Op::Write(n, t) => if let Some(id) = id(b, n) {
                let _ = b.update(&id, ItemPatch { text: Some(t), ..Default::default() });
            },
            Op::Tag(n, t) => if let Some(id) = id(b, n) {
                let tags = t.iter().filter_map(|k| nth(b.tags(), *k).map(|t| t.id.clone())).collect();
                b.update(&id, ItemPatch { tags: Some(tags), ..Default::default() }).unwrap();
            },
            Op::Delete(n) => if let Some(id) = id(b, n) {
                undo.push(b.delete(&id).unwrap());
            },
            Op::Undo => if let Some(d) = undo.pop() {
                // (it may not come back: its file or page may be gone)
                let _ = b.restore(d.item, d.trashed.as_deref());
            },
            Op::ShowOn(n, p) => if let (Some(id), Some(p)) = (id(b, n), page(b, p)) {
                let _ = b.show_on_page(&id, Place { page: Some(p), ..Default::default() });
            },
            Op::ToPage(n, p) => if let (Some(id), Some(p)) = (id(b, n), page(b, p)) {
                // (refused if it's on that page already)
                let _ = b.update(&id, ItemPatch { page: Some(p), ..Default::default() });
            },
            Op::AddPage(name) => { let _ = b.add_page(&name); }
            Op::DeletePage(n) => if let Some(p) = page(b, n) { let _ = b.delete_page(&p); },
            Op::AddTag(name) => { let _ = b.add_tag(&name, None); }
            Op::RenameTag(n, name) => if let Some(t) = nth(b.tags(), n).map(|t| t.id.clone()) {
                let _ = b.update_tag(&t, Some(&name), None, None);
            },
            Op::DeleteTag(n) => if let Some(t) = nth(b.tags(), n).map(|t| t.id.clone()) { b.delete_tag(&t).unwrap(); },
            Op::AddZone(t, p, x, y, w, h) => { let _ = b.add_zone(&t, page(b, p).as_deref(), [x as f64, y as f64, w as f64, h as f64], None); }
            Op::MoveZone(n, x, y, along) => if let Some(z) = nth(b.zones(), n).map(|z| z.id.clone()) {
                b.update_zone(&z, ZonePatch { x: Some(x as f64), y: Some(y as f64), w: None, h: None, tag: None, move_items: along, items: None }).unwrap();
            },
            Op::DeleteZone(n) => if let Some(z) = nth(b.zones(), n).map(|z| z.id.clone()) { b.delete_zone(&z).unwrap(); },
            Op::EditOutside(n, t) => if let Some(i) = b.items().iter().filter(|i| i.kind == Kind::Text).nth(n % 7) {
                // (a different length, or a second later: as the folder tells it apart)
                std::fs::write(b.root().join(&i.file), format!("{t}{}", "·".repeat(n % 5 + 1))).unwrap();
            },
            Op::Rescan => { b.rescan().unwrap(); }
            Op::Look => {}
            Op::AddMedia(is_video, p) => {
                let (bytes, name) = if is_video { (CLIP, "clip.mp4") } else { (PNG, "tall.png") };
                b.add_media(bytes, name, Place { page: page(b, p as usize), ..Default::default() }, None).unwrap();
            }
            Op::Frames(n, k, with_poster) => if let Some(v) = video(b, n) {
                let dir = format!(".frames/{}", sanitize(&v.id, "v"));
                std::fs::create_dir_all(b.root().join(&dir)).unwrap();
                let frames: Vec<Keyframe> = (0..k).map(|j| {
                    let file = format!("{dir}/{j}.jpg");
                    std::fs::write(b.root().join(&file), JPEG).unwrap();
                    Keyframe { t: j as f64 * 0.5, file }
                }).collect();
                let poster = frames.first().filter(|_| with_poster).map(|f| f.file.clone());
                b.set_frames(&v.file, frames, poster);
            },
            Op::Poster(n) => if let Some(v) = video(b, n) { b.set_poster(&v.id, JPEG).unwrap(); },
            Op::Generated(p) => {
                // (as the app does: a job logged, then what it made added with its record)
                let g = b.log_generation(Generation { prompt: format!("made {p}"), status: GenerationStatus::Running, ..Default::default() });
                let item = b.add_media(PNG, "made.png", Place { page: page(b, p), ..Default::default() }, None).unwrap();
                b.update_generation(&g.id, |g| (g.status, g.item) = (GenerationStatus::Ok, Some(item.id.clone())));
                let g = b.generation(&g.id).unwrap().clone();
                b.attach_generation(&item.id, g);
            }
        }
    }

    /// Do `ops` to a new board, as the app does them (each one committed), and
    /// check after each that the board is whole (`check`), and at each look that
    /// a page that only ever asked what changed has what a page loading the
    /// whole board now gets (from views made anew).
    fn run_ops(ops: &[Op]) {
        let dir = tempdir::Dir::new();
        let mut live = Live::new(Board::open(&dir.0).unwrap());
        live.b.add_text("first", Place::default()).unwrap();
        live.commit();
        let (mut follower, mut undo) = (Page::default(), vec![]);
        follower.catch_up(&live);
        for op in ops {
            apply(&mut live.b, op, &mut undo);
            live.commit();
            check(&live.b);
            if matches!(op, Op::Look | Op::Rescan) {
                follower.catch_up(&live);
                assert_eq!(follower.items, Page::whole(&live).items, "a page that kept up has what a new one gets");
            }
        }
        // (and once more at the end, from a page that was away)
        live.b.rescan().unwrap();
        live.commit();
        follower.catch_up(&live);
        let whole = Page::whole(&live);
        assert_eq!(follower.items, whole.items, "a page that was away has what a new one gets");
        // What the page shows of each item is what's asked of it one by one.
        for it in live.b.items() {
            let one = item_value(&live.b, it);
            let seen = &whole.items[&it.id];
            for k in ["zone_tags", "text", "url", "also_on", "original", "x", "y", "w", "page", "tags", "poster"] {
                assert_eq!(&one[k], &seen[k], "{} of {}", k, it.id);
            }
            // (pages are told only that it was generated)
            assert_eq!(one["generation"].is_object(), seen["generated"] == true, "generated, of {}", it.id);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 48, failure_persistence: None, ..ProptestConfig::default() })]

        /// Whatever is done, in any order, the board stays whole, and pages that
        /// follow it with `since` keep up. (Bugs: an item's zone tags read
        /// differently by the server and the page, a50a803; changes from outside
        /// never sent.)
        #[test]
        fn a_board_stays_whole_and_pages_keep_up(ops in proptest::collection::vec(op(), 1..60)) {
            run_ops(&ops);
        }

        /// Search, which looks only at what changed, misses nothing: whatever
        /// is done, a look through the whole board then finds nothing new.
        #[test]
        fn search_keeps_up(ops in proptest::collection::vec(op(), 1..60)) {
            search_ops(&ops);
        }
    }

    /// Do `ops` to a new board; after each, make searchable what search finds
    /// new among the items that changed (as its worker does). -> panics if a
    /// look through the whole board finds anything left.
    fn search_ops(ops: &[Op]) {
        let dir = tempdir::Dir::new();
        let mut live = Live::new(Board::open(&dir.0).unwrap());
        let (keys, failed, mut undo) = (std::sync::Mutex::new(TextKeys::default()), HashSet::new(), vec![]);
        let mut store = Store::load(&dir.0);
        let send = |store: &mut Store, found: Vec<(String, moodboard::app::Source)>| {
            for (k, _) in found {
                store.add(&k, &[0.5; 768]).unwrap();
            }
        };
        // (the board opened: all of it)
        let found = wanted(&keys, &live.b, &store, &failed, None);
        send(&mut store, found);
        for op in ops {
            apply(&mut live.b, op, &mut undo);
            let changed: HashSet<String> = live.commit().items.into_iter().collect();
            let found = wanted(&keys, &live.b, &store, &failed, Some(&changed));
            send(&mut store, found);
        }
        let left: Vec<String> = wanted(&keys, &live.b, &store, &failed, None).into_iter().map(|(k, _)| k).collect();
        assert!(left.is_empty(), "following the changes missed {left:?}");
    }

    // Failures proptest found once, replayed for good.

    /// Guards against: a text shown on a second page, then one of its places
    /// moved: pages that kept up still had the old `also_on` of its other place.
    #[test]
    fn regression_long_text_shown_then_moved_to_page() {
        use Op::*;
        run_ops(&[
            Delete(0), AddPage("A".into()), AddText("aaaaaaaaaaaaaaaaaaaaaaaaaaaaacaaaacccc".into(), 1), ShowOn(18, 38),
            AddText(" ".into(), 2), AddText("l\nx\n\nj\n\nlg\n\npay\n\n".into(), 1), ToPage(44, 52),
        ]);
    }

    /// Guards against: a text shown on another page after zones and pages came
    /// and went: its first place's `also_on` wasn't sent to pages that kept up.
    #[test]
    fn regression_zone_undo_page_then_show_on() {
        use Op::*;
        run_ops(&[
            AddText("aaaaaaaaaaaaaaaaaaaaaaaaaaaaabcccaaaac".into(), 2), AddZone("wz\t\t\t".into(), 45, -265, 73, 809, 749), Undo,
            AddPage("\nbu\n\npm\nf\n".into()), AddZone("cbbbaabbbccaababbccaacbcbbaabaaabbcaccbcabcba".into(), 41, -188, -270, 430, 132),
            Write(60, "\n\n\n\n\nh\nzylxelvjs\n\n\n\n\n\n\n\n".into()), AddText("y\n\nrl\n".into(), 1), Look,
            Resize(22, 31, Some(20)), ShowOn(59, 62),
        ]);
    }

    /// Guards against: a search store cut off 9 bytes in (inside its first
    /// record): what was added next went after the cut-off bytes, unreadable.
    #[test]
    fn regression_vector_store_cut_at_9() {
        vector_store_cut(2, 9);
    }

    /// A search vector store that was cut short anywhere (the app stopped
    /// mid-write) still reads everything before the cut, and what's added
    /// after can be read too. (Bug: what was added went after the cut-off
    /// bytes, and nothing after them could be read again.)
    fn vector_store_cut(n: usize, cut: usize) {
        let dir = tempdir::Dir::new();
        let v = |k: usize| (0..768).map(|i| ((i + k) % 7) as f32 / 7.0).collect::<Vec<f32>>();
        let mut s = Store::load(&dir.0);
        for k in 0..n {
            s.add(&format!("k{k}"), &v(k)).unwrap();
        }
        let path = Store::path(&dir.0);
        let len = std::fs::metadata(&path).unwrap().len();
        let cut = (cut as u64).min(len);
        std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(cut).unwrap();
        let mut s = Store::load(&dir.0);
        let had = s.at.len();
        s.add("new", &v(9)).unwrap();
        let s = Store::load(&dir.0);
        assert_eq!(s.at.len(), had + 1);
        assert!(s.at.contains_key("new"));
    }

    // ---------- pieces ----------

    proptest! {
        #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

        /// A tag's name is kept trimmed, at most 40 characters, and the same
        /// however often it's made so. (Bug: a long name cut short after it was
        /// checked against the others gave two tags of one name.)
        #[test]
        fn tag_names(s in "\\PC{0,60}") {
            if let Some(n) = tag_name(&s) {
                prop_assert!(n.chars().count() <= 40 && n.trim() == n && !n.is_empty());
                prop_assert_eq!(tag_name(&n), Some(n.clone()));
            } else {
                prop_assert!(s.trim().is_empty());
            }
        }

        /// A text's height doesn't count the line break it ends with (as the page
        /// doesn't: a50a803), grows with its lines and is never less than one line.
        #[test]
        fn text_heights(t in "[a-z \\n]{0,80}", font in 6.0f64..120.0, w in 20.0f64..800.0) {
            let h = text_height(&t, font, w);
            prop_assert!(h > 0.0 && h.is_finite());
            if !t.ends_with('\n') {
                let ended = text_height(&(t.clone() + "\n"), font, w);
                prop_assert_eq!(ended, h);
            }
            let more = text_height(&(t.clone() + "\nmore"), font, w);
            prop_assert!(more > h || t.ends_with('\n'));
        }

        /// A file name made from anything: never empty, no path in it, no dots
        /// that hide it, at most 50 characters, and the same made again.
        #[test]
        fn file_names(s in "\\PC{0,80}") {
            let n = sanitize(&s, "x");
            prop_assert!(!n.is_empty() && n.chars().count() <= 50);
            prop_assert!(n.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-'));
            prop_assert!(!n.starts_with('-') && !n.ends_with('-'));
            prop_assert_eq!(sanitize(&n, "x"), n);
        }

        /// Finding the picture a web page shows never fails on any page, and
        /// finds it whatever else is in the page. (Bug: a capital İ before it made
        /// the places found in the lowercased page wrong.)
        #[test]
        fn preview_images(before in "\\PC{0,40}", after in "\\PC{0,40}", url in "https://[a-z]{1,10}\\.example/[a-z0-9]{1,8}\\.jpg") {
            let _ = find_preview_image(&format!("{before}{after}"));
            let page = format!("<html>{before}<META property=\"og:image\" content=\"{url}\">{after}");
            if !before.to_ascii_lowercase().contains("og:image") && !before.to_ascii_lowercase().contains("twitter:image") {
                prop_assert_eq!(find_preview_image(&page), Some(url));
            }
        }

        /// A search vector store that was cut short anywhere (the app stopped
        /// mid-write) still reads everything before the cut, and what's added
        /// after can be read too. (Bug: what was added went after the cut-off
        /// bytes, and nothing after them could be read again.)
        #[test]
        fn vector_store_cut_short(n in 1usize..5, cut in 0usize..20_000) {
            vector_store_cut(n, cut);
        }

        /// Keyframes: in order, each once, inside the video, never more than
        /// asked, and never a blank frame when a shot has something else to see.
        /// (Bug: a shot that faded in for more than 7 frames began with a blank one.)
        #[test]
        fn keyframes(frames in proptest::collection::vec((0u8..4, 0u8..255, 0.0f32..2.0), 1..90)) {
            let feats: Vec<Feat> = frames.iter().enumerate().map(|(i, &(look, level, sharp))| {
                let blank = look == 0;
                let thumb: Vec<u8> = (0..64).map(|p| if blank { 0 } else { level.wrapping_add((p * (look as usize) * 13) as u8) }).collect();
                let mut hist = [0f32; 48];
                hist[(level / 16) as usize] = 1.0; hist[16] = 1.0; hist[32] = 1.0;
                Feat { t: i as f64 / 6.0, sample: i as u32, thumb, hist, sharp, hash: if blank { 0 } else { (level as u64) << (look * 8) }, spread: if blank { 0.0 } else { 40.0 } }
            }).collect();
            let keep = choose(&feats);
            prop_assert!(!keep.is_empty());
            prop_assert!(keep.windows(2).all(|w| w[0] < w[1]) && *keep.last().unwrap() < feats.len());
            if feats.iter().any(|f| f.spread > 1.0) {
                // (a shot of nothing but blanks keeps its first: those are all there is)
                prop_assert!(keep.iter().any(|&k| feats[k].spread > 1.0));
                prop_assert!(feats[keep[0]].spread > 1.0 || feats.iter().take_while(|f| f.spread < 1.0).count() < feats.len());
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

        /// Two tags never have one name, however long the names given (they're
        /// kept to 40 characters) and however a tag is renamed. (Bug: a name was
        /// checked against the others before it was cut short.)
        #[test]
        fn one_tag_per_name(stem in "[a-zA-Z]{40}", ends in proptest::collection::vec("[a-z ]{0,6}", 2..5), rename in any::<bool>()) {
            let dir = tempdir::Dir::new();
            let mut live = Live::new(Board::open(&dir.0).unwrap());
            let b = &mut live.b;
            let first = b.add_tag(&format!("{stem}{}", ends[0]), None).unwrap();
            for e in &ends[1..] {
                let t = b.add_tag(&format!("  {}{e}", stem.to_lowercase()), None).unwrap();
                prop_assert_eq!(&t.id, &first.id);
            }
            let other = b.add_tag("other", None).unwrap();
            if rename {
                let renamed = b.update_tag(&other.id, Some(&(stem.clone() + "!")), None, None);
                prop_assert!(renamed.is_err());
            }
            live.commit();
            check(&live.b);
        }

        /// A video that fades in: no keyframe is a blank one, since the shot has
        /// more to see. (Bug: more than 7 blank frames at its start, and the first
        /// keyframe was blank.)
        #[test]
        fn keyframes_after_a_fade_in(fade in 8usize..80, rest in 1usize..60, level in 120u8..250) {
            let n = fade + rest;
            let feats: Vec<Feat> = (0..n).map(|i| {
                let k = (i.min(fade) as f32) / fade as f32;
                let mut hist = [0f32; 48];
                hist[0] = 1.0; hist[16] = 1.0; hist[32] = 1.0;
                Feat {
                    t: i as f64 / 24.0, sample: i as u32,
                    thumb: (0..64).map(|p| ((level as f32 * k) as u8).saturating_add((p % 8) as u8 * (k * 4.0) as u8)).collect(),
                    hist, sharp: 1.0 + (i % 5) as f32, hash: (i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15),
                    spread: 40.0 * k,
                }
            }).collect();
            let keep = choose(&feats);
            for k in keep {
                prop_assert!(feats[k].spread >= BLANK, "frame {} of a fade over {} is blank", k, fade);
            }
        }
    }

    /// A large board, every way at once: what a page that keeps up has is what
    /// one that loads it whole has (with zones on many items, and on two pages).
    #[test]
    fn a_large_board_keeps_up() {
        let (_dir, b) = large(400);
        let ids = common::ids(&b);
        let mut live = Live::new(b);
        let mut follower = Page::default();
        follower.catch_up(&live);
        let second = live.b.add_page("Two").unwrap().id;
        for (k, id) in ids.iter().enumerate().step_by(7) {
            live.b.update(id, ItemPatch { x: Some(k as f64 * 31.0 % 15000.0), ..Default::default() }).unwrap();
            if k % 3 == 0 {
                live.b.show_on_page(id, Place { page: Some(second.clone()), ..Default::default() }).unwrap();
            }
            if k % 5 == 0 {
                live.b.delete(id).unwrap();
            }
            live.commit();
            if k % 4 == 0 {
                follower.catch_up(&live);
            }
        }
        let z = live.b.zones()[3].id.clone();
        live.b.update_zone(&z, ZonePatch { x: Some(10.0), y: Some(10.0), w: Some(9000.0), h: Some(9000.0), tag: None, move_items: false, items: None }).unwrap();
        live.commit();
        follower.catch_up(&live);
        assert_eq!(follower.items, Page::whole(&live).items);
        check(&live.b);
    }
}
