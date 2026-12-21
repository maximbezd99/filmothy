//! Property tests of timelines (`cargo test props`): whatever edits are made, in
//! whatever order, a timeline stays one that can be played — clips on frames, in
//! order, never over each other, each on a track it fits — and an edit that's
//! refused changes nothing.

mod common;

mod props {
    use crate::common::tempdir;
    use moodboard::board::timeline::{Timeline, TrackKind, read_ops};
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
        UpdateClip { clip: usize, track: Option<usize>, start: Option<f64>, duration: Option<f64>, from: Option<f64>, mode: u8 },
        RemoveClip { clip: usize, ripple: bool },
        Split { clip: usize, at: f64 },
        AddTrack { video: bool, at: Option<usize> },
        UpdateTrack { track: usize, flag: u8, volume: f64 },
        MoveTrack { track: usize, to: usize },
        RemoveTrack { track: usize },
        Fps(u32),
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
            3 => (0usize..12, proptest::option::of(0usize..6), proptest::option::of(time()), proptest::option::of(time()), proptest::option::of(0.0..5.0f64), mode)
                .prop_map(|(clip, track, start, duration, from, mode)| Edit::UpdateClip { clip, track, start, duration, from, mode }),
            1 => (0usize..12, any::<bool>()).prop_map(|(clip, ripple)| Edit::RemoveClip { clip, ripple }),
            2 => (0usize..12, time()).prop_map(|(clip, at)| Edit::Split { clip, at }),
            1 => (any::<bool>(), proptest::option::of(0usize..6)).prop_map(|(video, at)| Edit::AddTrack { video, at }),
            1 => (0usize..6, 0u8..4, 0.0..5.0f64).prop_map(|(track, flag, volume)| Edit::UpdateTrack { track, flag, volume }),
            1 => (0usize..6, 0usize..7).prop_map(|(track, to)| Edit::MoveTrack { track, to }),
            1 => (0usize..6).prop_map(|track| Edit::RemoveTrack { track }),
            1 => prop_oneof![Just(24u32), Just(25), Just(30), Just(60), Just(0)].prop_map(Edit::Fps),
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
            Edit::UpdateClip { clip: c, track: t, start, duration, from, mode } => json!({
                "op": "update_clip", "clip": clip(*c), "track": t.map(track), "start": start, "duration": duration, "from": from, "mode": modes[*mode as usize],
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
            Edit::Bogus => json!({ "op": "add_clip", "item": "nope" }),
        };
        v.as_object_mut().unwrap().retain(|_, x| !x.is_null());
        v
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
            vec![UpdateClip { clip: 7, track: None, start: None, duration: Some(5.966666666666667), from: None, mode: 1 }],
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
