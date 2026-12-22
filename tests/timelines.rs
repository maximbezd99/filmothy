//! Property tests of timelines (`cargo test props`): whatever edits are made, in
//! whatever order, a timeline stays one that can be played — clips on frames, in
//! order, never over each other, each on a track it fits — and an edit that's
//! refused changes nothing.

mod common;

mod props {
    use crate::common::tempdir;
    use moodboard::board::timeline::{Timeline, TrackKind, changes, read_ops};
    use moodboard::board::{Board, Kind, Place};
    use proptest::prelude::*;
    use serde_json::{Value, json};
    use std::collections::HashSet;

    /// The items clips are made of: a sound 4 s long, a picture, two texts.
    struct Things {
        sound: String,
        items: Vec<String>,
    }

    fn wav(secs: f64) -> Vec<u8> {
        let n = (secs * 8000.0) as u32;
        let mut b = vec![];
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + n * 2).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        for v in [16u32.to_le_bytes(), [1, 0, 1, 0], 8000u32.to_le_bytes(), 16000u32.to_le_bytes(), [2, 0, 16, 0]] {
            b.extend_from_slice(&v);
        }
        b.extend_from_slice(b"data");
        b.extend_from_slice(&(n * 2).to_le_bytes());
        b.resize(b.len() + n as usize * 2, 0);
        b
    }

    fn png() -> Vec<u8> {
        let mut out = vec![];
        image::RgbImage::new(8, 8).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }

    fn things(b: &mut Board) -> Things {
        let sound = b.add_media(&wav(4.0), "tone.wav", Place::default(), None).unwrap();
        b.set_sound(&sound.file, Some(4.0), vec![1; 96]);
        let pic = b.add_media(&png(), "sq.png", Place::default(), None).unwrap().id;
        let a = b.add_text("Title", Place::default()).unwrap().id;
        let c = b.add_text("The end", Place::default()).unwrap().id;
        Things { items: vec![sound.id.clone(), pic, a, c], sound: sound.id }
    }

    /// An edit, with its numbers left to pick: which item, track or clip is said by
    /// its place among them (wrapping), so most name something that's there.
    #[derive(Debug, Clone)]
    enum Edit {
        AddClip { item: usize, track: Option<usize>, new: bool, start: Option<f64>, duration: Option<f64>, from: Option<f64>, mode: u8 },
        UpdateClip { clip: usize, track: Option<usize>, start: Option<f64>, duration: Option<f64>, from: Option<f64>, mode: u8, item: Option<usize>, ripple: bool },
        RemoveClip { clip: usize, ripple: bool },
        Split { clip: usize, at: f64 },
        AddTrack { video: bool, at: Option<usize> },
        UpdateTrack { track: usize, flag: u8, volume: f64 },
        MoveTrack { track: usize, to: usize },
        RemoveTrack { track: usize },
        Fps(u32),
        Aspect(usize),
        MoveClips { clips: Vec<usize>, by: f64, to: Option<f64>, tracks: i64, overwrite: bool },
        Swap { a: usize, b: usize, by_place: bool },
        Shift { at: f64, by: f64, track: Option<usize> },
        RemoveClips { clips: Vec<usize>, ripple: bool },
        CloseGap { track: usize, at: f64, all: bool },
        Bogus,
    }

    fn time() -> impl Strategy<Value = f64> {
        prop_oneof![(0u32..240).prop_map(|f| f as f64 / 30.0), 0.0..12.0, Just(-1.0)]
    }

    fn edit() -> impl Strategy<Value = Edit> {
        let mode = 0u8..4;
        prop_oneof![
            4 => (0usize..4, proptest::option::of(0usize..6), any::<bool>(), proptest::option::of(time()), proptest::option::of(time()), proptest::option::of(0.0..5.0f64), mode.clone())
                .prop_map(|(item, track, new, start, duration, from, mode)| Edit::AddClip { item, track, new, start, duration, from, mode }),
            3 => (0usize..12, proptest::option::of(0usize..6), proptest::option::of(time()), proptest::option::of(time()), proptest::option::of(0.0..5.0f64), mode, prop_oneof![3 => Just(None), 1 => (0usize..4).prop_map(Some)], any::<bool>())
                .prop_map(|(clip, track, start, duration, from, mode, item, ripple)| Edit::UpdateClip { clip, track, start, duration, from, mode, item, ripple }),
            1 => (0usize..12, any::<bool>()).prop_map(|(clip, ripple)| Edit::RemoveClip { clip, ripple }),
            2 => (0usize..12, time()).prop_map(|(clip, at)| Edit::Split { clip, at }),
            1 => (any::<bool>(), proptest::option::of(0usize..6)).prop_map(|(video, at)| Edit::AddTrack { video, at }),
            1 => (0usize..6, 0u8..4, 0.0..5.0f64).prop_map(|(track, flag, volume)| Edit::UpdateTrack { track, flag, volume }),
            1 => (0usize..6, 0usize..7).prop_map(|(track, to)| Edit::MoveTrack { track, to }),
            1 => (0usize..6).prop_map(|track| Edit::RemoveTrack { track }),
            1 => prop_oneof![Just(24u32), Just(25), Just(30), Just(60), Just(0)].prop_map(Edit::Fps),
            1 => (0usize..4).prop_map(Edit::Aspect),
            2 => (proptest::collection::vec(0usize..12, 1..4), -3.0..3.0f64, prop_oneof![3 => Just(None), 1 => proptest::option::of(time())], prop_oneof![4 => Just(0i64), 1 => -1i64..=1], any::<bool>())
                .prop_map(|(clips, by, to, tracks, overwrite)| Edit::MoveClips { clips, by, to, tracks, overwrite }),
            2 => (0usize..12, 0usize..12, any::<bool>()).prop_map(|(a, b, by_place)| Edit::Swap { a, b, by_place }),
            2 => (time(), -3.0..3.0f64, proptest::option::of(0usize..6)).prop_map(|(at, by, track)| Edit::Shift { at, by, track }),
            1 => (proptest::collection::vec(0usize..12, 1..4), any::<bool>()).prop_map(|(clips, ripple)| Edit::RemoveClips { clips, ripple }),
            1 => (0usize..6, time(), any::<bool>()).prop_map(|(track, at, all)| Edit::CloseGap { track, at, all }),
            1 => Just(Edit::Bogus),
        ]
    }

    /// The edit as it's sent, naming what's on `tl`.
    fn json_of(e: &Edit, tl: &Timeline, th: &Things) -> Value {
        let clips: Vec<&str> = tl.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.as_str())).collect();
        let clip = |n: usize| clips.get(n % clips.len().max(1)).map_or("c99".to_string(), |c| c.to_string());
        let track = |n: usize| tl.tracks.get(n % tl.tracks.len().max(1)).map_or("t99".to_string(), |t| t.id.clone());
        let modes = ["fail", "overwrite", "insert", "fail"];
        let mut v = match e {
            Edit::AddClip { item, track: t, new, start, duration, from, mode } => json!({
                "op": "add_clip", "item": th.items[*item], "track": if *new { Some("new".to_string()) } else { t.map(track) },
                "start": start, "duration": duration, "from": from, "mode": modes[*mode as usize],
            }),
            Edit::UpdateClip { clip: c, track: t, start, duration, from, mode, item, ripple } => json!({
                "op": "update_clip", "clip": clip(*c), "track": t.map(track), "start": start, "duration": duration, "from": from, "mode": modes[*mode as usize],
                "item": item.map(|i| th.items[i].clone()), "ripple": ripple,
            }),
            Edit::RemoveClip { clip: c, ripple } => json!({ "op": "remove_clip", "clip": clip(*c), "ripple": ripple }),
            Edit::Split { clip: c, at } => json!({ "op": "split_clip", "clip": clip(*c), "at": at }),
            Edit::AddTrack { video, at } => json!({ "op": "add_track", "kind": if *video { "video" } else { "audio" }, "at": at }),
            Edit::UpdateTrack { track: t, flag, volume } => {
                let key = ["muted", "hidden", "solo", "locked"][*flag as usize];
                json!({ "op": "update_track", "track": track(*t), key: true, "volume": volume })
            }
            Edit::MoveTrack { track: t, to } => json!({ "op": "move_track", "track": track(*t), "to": to }),
            Edit::RemoveTrack { track: t } => json!({ "op": "remove_track", "track": track(*t) }),
            Edit::Fps(fps) => json!({ "op": "set", "fps": fps }),
            Edit::Aspect(a) => { let shape = ["9:16", "1:1", "16:9", "4:5"][*a % 4]; json!({ "op": "set", "aspect": shape }) }
            Edit::MoveClips { clips: cs, by, to, tracks, overwrite } => json!({
                "op": "move_clips", "clips": cs.iter().map(|c| clip(*c)).collect::<Vec<_>>(), "by": if to.is_some() { None } else { Some(by) }, "to": to,
                "tracks": tracks, "mode": if *overwrite { "overwrite" } else { "fail" },
            }),
            Edit::Swap { a, b, by_place } => {
                let (a, b) = if *by_place { (place(tl, *a), place(tl, *b)) } else { (clip(*a), clip(*b)) };
                json!({ "op": "swap_clips", "a": a, "b": b })
            }
            Edit::Shift { at, by, track: t } => json!({ "op": "shift", "at": at, "by": by, "tracks": t.map(|t| vec![track(t)]) }),
            Edit::RemoveClips { clips: cs, ripple } => json!({ "op": "remove_clips", "clips": cs.iter().map(|c| clip(*c)).collect::<Vec<_>>(), "ripple": ripple }),
            Edit::CloseGap { track: t, at, all } => json!({ "op": "close_gap", "track": track(*t), "at": at, "all_tracks": all }),
            Edit::Bogus => json!({ "op": "add_clip", "item": "nope" }),
        };
        v.as_object_mut().unwrap().retain(|_, x| !x.is_null());
        v
    }

    /// The `n`th clip, said by its place on its track (`V1#2`, or from the end, `V1#-1`), or by a
    /// moment it's on at (`V1@1.5`).
    fn place(tl: &Timeline, n: usize) -> String {
        let all: Vec<(String, usize, usize, f64, f64)> = tl.tracks.iter().flat_map(|t| t.clips.iter().enumerate().map(|(k, c)| (t.name.clone(), k, t.clips.len(), c.start, c.duration))).collect();
        let Some((t, k, len, start, dur)) = all.get(n % all.len().max(1)).cloned() else { return "V1#1".into() };
        match n % 3 {
            0 => format!("{t}#{}", k + 1),
            1 => format!("{t}#-{}", len - k),
            _ => format!("{t}@{}", start + dur / 2.0),
        }
    }

    /// What must always hold of a timeline.
    fn check(tl: &Timeline, th: &Things, b: &Board) {
        let fps = tl.fps as f64;
        let on_frame = |v: f64| (v * fps - (v * fps).round()).abs() < 1e-4;
        let mut ids = HashSet::new();
        for t in &tl.tracks {
            assert!(ids.insert(t.id.clone()), "track ids are unique: {}", t.id);
            let mut end = 0i64;
            for c in &t.clips {
                assert!(ids.insert(c.id.clone()), "clip ids are unique: {}", c.id);
                assert!(on_frame(c.start) && on_frame(c.duration), "{} is on frames: {} + {} at {fps} fps", c.id, c.start, c.duration);
                assert!(c.start >= 0.0 && c.from >= 0.0 && c.duration * fps >= 1.0 - 1e-4, "{}: {} + {} from {}", c.id, c.start, c.duration, c.from);
                let (s, e) = ((c.start * fps).round() as i64, ((c.start + c.duration) * fps).round() as i64);
                assert!(s >= end, "clips on {} are in order and apart: {} starts at frame {s}, before {end}: {:?}", t.name, c.id, t.clips.iter().map(|c| (c.start, c.duration)).collect::<Vec<_>>());
                end = e;
                let kind = b.item(&c.item).map(|i| i.kind).unwrap();
                assert!(matches!((kind, t.kind), (Kind::Audio, TrackKind::Audio) | (Kind::Image | Kind::Text, TrackKind::Video)), "{:?} on a {:?} track", kind, t.kind);
                if c.item == th.sound {
                    assert!(c.from + c.duration <= 4.0 + 0.5 / fps + 1e-6, "{} plays past the sound's end: {} + {}", c.id, c.from, c.duration);
                }
            }
        }
    }

    /// What changed is said: nothing if nothing did, and a line naming each clip that did.
    fn said_changes(before: &Timeline, now: &Timeline) {
        let lines = changes(before, now, &|_| "x".into());
        let same = Timeline { rev: now.rev, ..before.clone() } == *now;
        assert_eq!(lines.is_empty(), same, "changes said: {lines:?}");
        let at = |tl: &Timeline, id: &str| tl.clip(id).map(|(t, c)| (tl.tracks[t].id.clone(), tl.tracks[t].clips[c].clone()));
        let ids: HashSet<String> = before.tracks.iter().chain(&now.tracks).flat_map(|t| t.clips.iter().map(|c| c.id.clone())).collect();
        for id in ids {
            if at(before, &id) != at(now, &id) {
                assert!(lines.iter().any(|l| l.starts_with(&format!("{id} ")) || l.starts_with(&format!("{id}:"))), "{id} changed, and is said to: {lines:?}");
            }
        }
    }

    fn run(edits: &[Vec<Edit>]) {
        let dir = tempdir::Dir::new();
        let mut b = Board::open(&dir.0).unwrap();
        let th = things(&mut b);
        let id = b.add_timeline("t", Timeline::new(1280, 720, 30), Place::default()).unwrap().id;
        for batch in edits {
            let (_, before) = b.timeline(&id).unwrap();
            let ops = read_ops(batch.iter().map(|e| json_of(e, &before, &th)).collect()).unwrap();
            match b.edit_timeline(&id, &ops, Some(before.rev)) {
                Ok((_, now, did)) => {
                    assert_eq!(did.len(), ops.len());
                    assert_eq!(now.rev, before.rev + 1);
                    assert_eq!(b.timeline(&id).unwrap().1, now, "what's kept is what was made");
                    said_changes(&before, &now);
                }
                Err(e) => {
                    assert!(e.msg.contains("Nothing was changed"), "{}", e.msg);
                    assert_eq!(b.timeline(&id).unwrap().1, before, "a refused edit changes nothing");
                }
            }
            let (_, now) = b.timeline(&id).unwrap();
            check(&now, &th, &b);
            // (and as a whole, it's a timeline that's accepted back as it is)
            let (_, back) = b.replace_timeline(&id, now.clone(), Some(now.rev)).unwrap();
            assert_eq!(back.tracks, now.tracks);
            b.timeline_plan(&id).unwrap();
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 96, failure_persistence: None, ..ProptestConfig::default() })]
        #[test]
        fn timeline_edits_keep_it_playable(edits in proptest::collection::vec(proptest::collection::vec(edit(), 1..4), 1..24)) {
            run(&edits);
        }
    }

    /// A timeline with clips here and there on three tracks (a video track of pictures and titles
    /// at `starts` there, another, and an audio track with the sound twice).
    fn spread(b: &mut Board, th: &Things, starts: &[f64]) -> String {
        let id = b.add_timeline("g", Timeline::new(1280, 720, 30), Place::default()).unwrap().id;
        let mut ops = vec![json!({ "op": "add_track", "kind": "video", "name": "V2" })];
        for (k, s) in starts.iter().enumerate() {
            ops.push(json!({ "op": "add_clip", "item": th.items[1 + k % 3], "track": if k % 2 == 0 { "V1" } else { "V2" }, "start": s, "duration": 1.0, "mode": "overwrite" }));
        }
        ops.push(json!({ "op": "add_clip", "item": th.sound, "track": "A1", "start": 0.5, "duration": 2.0 }));
        ops.push(json!({ "op": "add_clip", "item": th.sound, "track": "A1", "start": 4.0, "duration": 2.0 }));
        b.edit_timeline(&id, &read_ops(ops).unwrap(), None).unwrap();
        id
    }

    /// Every clip: (id, track, start, duration), in frames.
    fn layout(tl: &Timeline) -> Vec<(String, String, i64, i64)> {
        let f = |v: f64| (v * tl.fps as f64).round() as i64;
        let mut v: Vec<_> = tl.tracks.iter().flat_map(|t| t.clips.iter().map(|c| (c.id.clone(), t.id.clone(), f(c.start), f(c.duration)))).collect();
        v.sort();
        v
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]
        /// The group edits do what they say, and only that: moved clips keep their lengths and
        /// how they sit to one another; what's before a shift doesn't move; nothing's lost.
        #[test]
        fn group_edits_do_what_they_say(starts in proptest::collection::vec(0u32..300, 1..8), pick in proptest::collection::vec(0usize..12, 1..4), by in -90i64..90, at in 0u32..300) {
            let dir = tempdir::Dir::new();
            let mut b = Board::open(&dir.0).unwrap();
            let th = things(&mut b);
            let id = spread(&mut b, &th, &starts.iter().map(|f| *f as f64 / 30.0).collect::<Vec<_>>());
            let (_, before) = b.timeline(&id).unwrap();
            let old = layout(&before);
            let ids: Vec<String> = pick.iter().map(|k| old[k % old.len()].0.clone()).collect();
            let secs = by as f64 / 30.0;
            // (moved together)
            let op = read_ops(vec![json!({ "op": "move_clips", "clips": ids, "by": secs })]).unwrap();
            if let Ok((_, now, _)) = b.try_timeline_edit(&id, &op, None) {
                let new = layout(&now);
                prop_assert_eq!(new.len(), old.len());
                for (o, n) in old.iter().zip(&new) {
                    let moved = ids.contains(&o.0);
                    prop_assert_eq!(&o.1, &n.1);
                    prop_assert_eq!(o.3, n.3, "lengths kept");
                    prop_assert_eq!(n.2, if moved { o.2 + by } else { o.2 }, "{} moved by {} frames, or not at all", o.0, by);
                }
            } else {
                // (refused: then they'd have run into something, or gone before 0)
                let hits = old.iter().filter(|o| ids.contains(&o.0)).any(|o| o.2 + by < 0 || old.iter().any(|p| !ids.contains(&p.0) && p.1 == o.1 && p.2 < o.2 + by + o.3 && p.2 + p.3 > o.2 + by));
                prop_assert!(hits, "a move that fits is made");
            }
            // (everything from `at` on)
            let op = read_ops(vec![json!({ "op": "shift", "at": at as f64 / 30.0, "by": secs })]).unwrap();
            if let Ok((_, now, _)) = b.try_timeline_edit(&id, &op, None) {
                for (o, n) in old.iter().zip(&layout(&now)) {
                    prop_assert_eq!(n.2, if o.2 >= at as i64 { o.2 + by } else { o.2 }, "{} shifted if it starts from {}", o.0, at);
                    prop_assert_eq!(o.3, n.3);
                }
            } else {
                prop_assert!(by < 0, "making room never fails");
            }
            // (removed, the gaps closed: what's left keeps its length and order)
            let op = read_ops(vec![json!({ "op": "remove_clips", "clips": ids, "ripple": true })]).unwrap();
            let (_, now, _) = b.try_timeline_edit(&id, &op, None).unwrap();
            let left = layout(&now);
            let unique: HashSet<&String> = ids.iter().collect();
            prop_assert_eq!(left.len(), old.len() - unique.len());
            for n in &left {
                let o = old.iter().find(|o| o.0 == n.0).unwrap();
                let gone_before: i64 = old.iter().filter(|p| unique.contains(&p.0) && p.1 == o.1 && p.2 <= o.2).map(|p| p.3).sum();
                prop_assert_eq!(n.3, o.3);
                prop_assert_eq!(n.2, (o.2 - gone_before).max(0), "{} moved back by what was removed before it", o.0);
            }
            // (a dry run keeps nothing)
            prop_assert_eq!(b.timeline(&id).unwrap().1, before);
        }
    }

    /// Edit `op` tried (a dry run) on timeline `id`: its clips after, by (id, track, start, duration) in frames.
    fn tried(b: &Board, id: &str, op: Value) -> Option<Vec<(String, String, i64, i64)>> {
        b.try_timeline_edit(id, &read_ops(vec![op]).unwrap(), None).ok().map(|(_, now, _)| layout(&now))
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]
        /// A clip said by its place on its track or by a moment is that clip; a swap trades two
        /// clips' places and moves what's between by the difference in their lengths; a ripple
        /// trim moves what follows by as much as the clip's end; `to` puts the first clip there.
        #[test]
        fn handles_and_swaps_do_what_they_say(starts in proptest::collection::vec(0u32..300, 1..8), pick in 0usize..12, other in 0usize..12, frames in 1i64..60, to in 0u32..200) {
            let dir = tempdir::Dir::new();
            let mut b = Board::open(&dir.0).unwrap();
            let th = things(&mut b);
            let id = spread(&mut b, &th, &starts.iter().map(|f| *f as f64 / 30.0).collect::<Vec<_>>());
            let (_, tl) = b.timeline(&id).unwrap();
            let old = layout(&tl);
            // (each way of saying a clip changes that clip)
            let (t, k) = tl.tracks.iter().enumerate().flat_map(|(t, tr)| (0..tr.clips.len()).map(move |k| (t, k))).nth(pick % old.len()).unwrap();
            let (tr, c) = (&tl.tracks[t], &tl.tracks[t].clips[k]);
            for key in [c.id.clone(), format!("{}#{}", tr.name, k + 1), format!("{}#-{}", tr.name, tr.clips.len() - k), format!("{}@{}", tr.name, c.start + c.duration / 2.0), format!("{}@{}", t, c.start)] {
                let op = read_ops(vec![json!({ "op": "update_clip", "clip": key, "volume": 0.5 })]).unwrap();
                let (_, now, _) = b.try_timeline_edit(&id, &op, None).unwrap();
                let changed: Vec<&str> = now.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.volume == 0.5).map(|c| c.id.as_str()).collect();
                prop_assert_eq!(changed, vec![c.id.as_str()], "{} is {}", key, c.id);
            }
            // (a swap on one track)
            let mate = &tr.clips[other % tr.clips.len()];
            if let Some(new) = tried(&b, &id, json!({ "op": "swap_clips", "a": c.id, "b": mate.id })) {
                prop_assert!(mate.id != c.id, "a clip isn't swapped with itself");
                let (x, y) = if c.start < mate.start { (c, mate) } else { (mate, c) };
                let f = |v: f64| (v * 30.0).round() as i64;
                let at = |cid: &str| new.iter().find(|n| n.0 == cid).cloned().unwrap();
                prop_assert_eq!(at(&y.id).2, f(x.start), "the later one starts where the earlier one did");
                prop_assert_eq!(at(&x.id).2 + at(&x.id).3, f(y.end()), "the earlier one ends where the later one did");
                for o in &old {
                    let n = at(&o.0);
                    prop_assert_eq!((&o.1, o.3), (&n.1, n.3), "tracks and lengths kept");
                    let between = o.1 == tr.id && o.2 > f(x.start) && o.2 < f(y.start);
                    if o.0 != x.id && o.0 != y.id {
                        prop_assert_eq!(n.2, if between { o.2 + f(y.duration) - f(x.duration) } else { o.2 }, "{} moved by the difference, if it's between", o.0);
                    }
                }
            } else {
                prop_assert_eq!(&mate.id, &c.id, "a swap on one track is always made");
            }
            // (a ripple trim, shorter or longer)
            let len = (c.duration * 30.0).round() as i64;
            let want = if frames < len { frames } else { len + frames };
            if let Some(new) = tried(&b, &id, json!({ "op": "update_clip", "clip": c.id, "duration": want as f64 / 30.0, "ripple": true })) {
                let end = old.iter().find(|o| o.0 == c.id).map(|o| o.2 + o.3).unwrap();
                for (o, n) in old.iter().zip(&new) {
                    let after = o.1 == tr.id && o.2 >= end;
                    prop_assert_eq!(n.2, if after { o.2 + want - len } else { o.2 }, "{} moved by as much as the end, if it follows", o.0);
                }
            } else {
                prop_assert!(want > len, "shortening a clip, rippling, is always made");
            }
            // (moved to a moment)
            if let Some(new) = tried(&b, &id, json!({ "op": "move_clips", "clips": [c.id, mate.id], "to": to as f64 / 30.0 })) {
                let first = new.iter().filter(|n| n.0 == c.id || n.0 == mate.id).map(|n| n.2).min().unwrap();
                prop_assert_eq!(first, to as i64);
            }
        }
    }

    /// Edits whose clips and tracks are said in other ways: by place, by a moment, by a number.
    #[test]
    fn edits_say_clips_and_tracks_any_way() {
        let dir = tempdir::Dir::new();
        let mut b = Board::open(&dir.0).unwrap();
        let th = things(&mut b);
        let id = spread(&mut b, &th, &[0.0, 1.0, 2.0, 3.0]);
        // (a part made by a split, said by its moment in the same list; a track by its place)
        let ops = read_ops(vec![
            json!({ "op": "split_clip", "clip": "A1#1", "at": 1.0 }),
            json!({ "op": "split_clip", "clip": "A1@1.5", "at": 2.0 }),
            json!({ "op": "update_clip", "clip": "A1@1.5", "volume": 0.2 }),
            json!({ "op": "update_track", "track": 0, "name": "Top" }),
        ]).unwrap();
        let (_, now, _) = b.edit_timeline(&id, &ops, None).unwrap();
        let a1 = &now.tracks[now.track("A1").unwrap()].clips;
        assert_eq!(a1.iter().map(|c| (c.start, c.duration, c.volume)).collect::<Vec<_>>(), [(0.5, 0.5, 1.0), (1.0, 1.0, 0.2), (2.0, 0.5, 1.0), (4.0, 2.0, 1.0)]);
        assert_eq!(now.tracks[0].name, "Top");
        // (what isn't there is said, with what is)
        for (op, says) in [
            (json!({ "op": "remove_clip", "clip": "c99" }), "edit 1 (remove_clip): there's no clip \"c99\". The clips are: Top"),
            (json!({ "op": "remove_clip", "clip": "A1#9" }), "track A1 has 4 clips: #1 is the first, #-1 the last"),
            (json!({ "op": "remove_clip", "clip": "A1@3" }), "nothing is on track A1 at 3 s (the nearest is"),
            (json!({ "op": "update_track", "track": "Music", "muted": true }), "there's no track \"Music\": there are Top t3 (video, place 0), V1 t1 (video, place 1), A1 t2 (audio, place 2)"),
        ] {
            let e = b.edit_timeline(&id, &read_ops(vec![op]).unwrap(), None).unwrap_err();
            assert!(e.msg.contains(says), "{}", e.msg);
        }
    }

    /// Removing a clip and closing the gap moved what followed by a length that
    /// wasn't on the timeline's frames (it had been trimmed at another frame rate).
    #[test]
    fn regression_ripple_by_a_length_off_the_frames() {
        use Edit::*;
        run(&[
            vec![AddClip { item: 1, track: None, new: true, start: None, duration: None, from: None, mode: 0 }, Fps(60)],
            vec![AddClip { item: 1, track: None, new: false, start: None, duration: Some(6.666666666666667), from: None, mode: 0 }],
            vec![Split { clip: 0, at: 3.0 }],
            vec![AddTrack { video: false, at: None }],
            vec![
                AddClip { item: 0, track: None, new: false, start: None, duration: None, from: None, mode: 0 },
                AddClip { item: 1, track: None, new: false, start: Some(1.0 / 30.0), duration: None, from: None, mode: 2 },
                AddClip { item: 1, track: None, new: false, start: None, duration: None, from: None, mode: 0 },
            ],
            vec![UpdateClip { clip: 7, track: None, start: None, duration: Some(5.966666666666667), from: None, mode: 1, item: None, ripple: false }],
            vec![RemoveClip { clip: 5, ripple: true }],
        ]);
    }

    /// Clips that met at a moment between two frames at the new rate (24 to 60 fps)
    /// were moved to different frames.
    #[test]
    fn regression_frame_rate_change_keeps_clips_that_met_together() {
        use Edit::*;
        run(&[
            vec![
                AddClip { item: 1, track: None, new: true, start: None, duration: None, from: None, mode: 0 },
                AddClip { item: 0, track: None, new: false, start: Some(3.6333333333333333), duration: Some(1.3333333333333333), from: None, mode: 0 },
            ],
            vec![AddClip { item: 0, track: None, new: false, start: None, duration: None, from: None, mode: 0 }, MoveTrack { track: 3, to: 2 }],
            vec![Fps(24)],
            vec![Split { clip: 0, at: 4.4 }],
            vec![Fps(60)],
        ]);
    }
}
