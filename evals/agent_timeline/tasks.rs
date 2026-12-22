//! The tasks, each as an assistant would do it: its calls (counted), then the timeline checked.

use super::{Agent, Row, same, spans, track};
use serde_json::{Value, json};

pub async fn all(a: &mut Agent, ids: &[String]) -> Vec<Row> {
    vec![
        make_an_edit(a, ids).await,
        shift_later(a, ids).await,
        swap_shots(a, ids).await,
        trim_and_close(a, ids).await,
        duck_music(a, ids).await,
        replace_keeping_time(a, ids).await,
        vertical(a, ids).await,
        black_gap(a, ids).await,
        undo(a, ids).await,
        what_changed(a, ids).await,
        click_at_cuts(a, ids).await,
        stale_rev(a, ids).await,
        long_timeline(a, ids).await,
    ]
}

fn add(item: &str, track: &str, start: f64, duration: f64) -> Value {
    json!({ "op": "add_clip", "item": item, "track": track, "start": start, "duration": duration })
}

fn s(item: &str, a: f64, b: f64) -> (String, f64, f64) {
    (item.to_string(), a, b)
}

/// The id of a clip: `n`th on track `name`.
fn clip_id(v: &Value, name: &str, n: usize) -> String {
    let t = v["timeline"]["tracks"].as_array().unwrap().iter().find(|t| t["name"] == name).unwrap();
    t["clips"][n]["id"].as_str().unwrap().to_string()
}

async fn make_an_edit(a: &mut Agent, ids: &[String]) -> Row {
    let mut ops: Vec<Value> = ids[..5].iter().map(|i| json!({ "op": "add_clip", "item": i, "duration": 6 })).collect();
    ops.push(add(&ids[8], "new", 0.0, 3.0));
    ops.push(add(&ids[6], "A1", 0.0, 30.0));
    let r = a.tool("create_timeline", json!({ "name": "Summer", "ops": ops })).await;
    let calls = a.count();
    let mut wrong = vec![];
    match r {
        Ok(r) => {
            let v = a.timeline(r["id"].as_str().unwrap()).await;
            wrong.extend(same("V1", spans(&v, "V1"), (0..5).map(|k| s(&ids[k], k as f64 * 6.0, k as f64 * 6.0 + 6.0)).collect()));
            wrong.extend(same("V2 (title)", spans(&v, "V2"), vec![s(&ids[8], 0.0, 3.0)]));
            wrong.extend(same("A1 (music)", spans(&v, "A1"), vec![s(&ids[6], 0.0, 30.0)]));
            wrong.extend(same("warnings", r["warnings"].clone(), json!([])));
        }
        Err(e) => wrong.push(e),
    }
    Row { task: "a 30 s edit of 5 videos, a title card and music", calls, target: 1, before: "1", wrong }
}

async fn shift_later(a: &mut Agent, ids: &[String]) -> Row {
    let mut ops: Vec<Value> = (0..5).map(|k| add(&ids[k], "V1", k as f64 * 6.0, 6.0)).collect();
    ops.push(add(&ids[6], "A1", 0.0, 30.0));
    let id = a.made(json!(ops)).await;
    let r = a.tool("edit_timeline", json!({ "id": id, "ops": [{ "op": "shift", "at": 12, "by": 2 }] })).await;
    let calls = a.count();
    let v = a.timeline(&id).await;
    let mut wrong = same("V1", spans(&v, "V1"), vec![s(&ids[0], 0.0, 6.0), s(&ids[1], 6.0, 12.0), s(&ids[2], 14.0, 20.0), s(&ids[3], 20.0, 26.0), s(&ids[4], 26.0, 32.0)]);
    wrong.extend(same("A1 (it started before 0:12)", spans(&v, "A1"), vec![s(&ids[6], 0.0, 30.0)]));
    match r {
        Ok(r) => {
            let said = r.to_string();
            wrong.extend(same("the result says what moved", said.contains("V1 12–18 s → 14–20 s (2 s later)"), true));
            wrong.extend(same("and that it's black there now", said.contains("black from 12 to 14 s"), true));
        }
        Err(e) => wrong.push(e),
    }
    Row { task: "move everything after 0:12 two seconds later", calls, target: 1, before: "1", wrong }
}

async fn swap_shots(a: &mut Agent, ids: &[String]) -> Row {
    let id = a.made(json!([add(&ids[0], "V1", 0.0, 4.0), add(&ids[1], "V1", 4.0, 3.0), add(&ids[2], "V1", 7.0, 5.0), add(&ids[3], "V1", 12.0, 4.0)])).await;
    let r = a.tool("edit_timeline", json!({ "id": id, "ops": [{ "op": "swap_clips", "a": "V1#2", "b": "V1#3" }] })).await;
    let calls = a.count();
    let v = a.timeline(&id).await;
    let mut wrong = same("V1", spans(&v, "V1"), vec![s(&ids[0], 0.0, 4.0), s(&ids[2], 4.0, 9.0), s(&ids[1], 9.0, 12.0), s(&ids[3], 12.0, 16.0)]);
    wrong.extend(r.err());
    Row { task: "swap the 2nd and 3rd shots (no read first)", calls, target: 1, before: "2 (read; 3 update_clips, parking one)", wrong }
}

async fn trim_and_close(a: &mut Agent, ids: &[String]) -> Row {
    let id = a.made(json!([add(&ids[0], "V1", 0.0, 5.0), add(&ids[1], "V1", 5.0, 2.0), add(&ids[2], "V1", 7.0, 4.0), add(&ids[3], "V1", 11.0, 3.0), add(&ids[4], "V1", 14.0, 4.0)])).await;
    let read = a.tool("get_timeline", json!({ "id": id })).await.unwrap();
    let ops: Vec<Value> = read["timeline"]["tracks"][0]["clips"].as_array().unwrap().iter().filter(|c| c["duration"].as_f64().unwrap() > 3.0)
        .map(|c| json!({ "op": "update_clip", "clip": c["id"], "duration": 3, "ripple": true })).collect();
    let r = a.tool("edit_timeline", json!({ "id": id, "ops": ops })).await;
    let calls = a.count();
    let v = a.timeline(&id).await;
    let mut wrong = same("V1", spans(&v, "V1"), vec![s(&ids[0], 0.0, 3.0), s(&ids[1], 3.0, 5.0), s(&ids[2], 5.0, 8.0), s(&ids[3], 8.0, 11.0), s(&ids[4], 11.0, 14.0)]);
    wrong.extend(r.err());
    Row { task: "trim every clip to at most 3 s and close the gaps", calls, target: 2, before: "4 (read, trim, read again, close each gap)", wrong }
}

async fn duck_music(a: &mut Agent, ids: &[String]) -> Row {
    let id = a.made(json!([add(&ids[0], "V1", 0.0, 4.0), add(&ids[5], "V1", 4.0, 6.0), add(&ids[1], "V1", 10.0, 4.0), add(&ids[6], "A1", 0.0, 14.0)])).await;
    let read = a.tool("get_timeline", json!({ "id": id })).await.unwrap();
    let talk = read["timeline"]["tracks"][0]["clips"].as_array().unwrap().iter().find(|c| c["item"] == ids[5].as_str()).unwrap().clone();
    let (from, to) = (talk["start"].as_f64().unwrap(), talk["start"].as_f64().unwrap() + talk["duration"].as_f64().unwrap());
    let r = a.tool("edit_timeline", json!({ "id": id, "ops": [
        { "op": "split_clip", "clip": "A1#1", "at": from },
        { "op": "split_clip", "clip": format!("A1@{}", from + 0.5), "at": to },
        { "op": "update_clip", "clip": format!("A1@{}", from + 0.5), "volume": 0 },
    ] })).await;
    let calls = a.count();
    let v = a.timeline(&id).await;
    let m = &ids[6];
    let mut wrong = same("A1", track(&v, "A1"), vec![(m.clone(), 0.0, 4.0, 1.0), (m.clone(), 4.0, 10.0, 0.0), (m.clone(), 10.0, 14.0, 1.0)]);
    wrong.extend(r.err());
    Row { task: "mute the music under the interview", calls, target: 2, before: "4 (read, split, read the part's id, split + mute)", wrong }
}

async fn replace_keeping_time(a: &mut Agent, ids: &[String]) -> Row {
    let id = a.made(json!([add(&ids[0], "V1", 0.0, 4.0), { "op": "add_clip", "item": ids[1], "track": "V1", "start": 4, "duration": 5, "from": 1 }, add(&ids[2], "V1", 9.0, 3.0)])).await;
    let r = a.tool("edit_timeline", json!({ "id": id, "ops": [{ "op": "update_clip", "clip": "V1#2", "item": ids[4] }] })).await;
    let calls = a.count();
    let v = a.timeline(&id).await;
    let mut wrong = same("V1", spans(&v, "V1"), vec![s(&ids[0], 0.0, 4.0), s(&ids[4], 4.0, 9.0), s(&ids[2], 9.0, 12.0)]);
    wrong.extend(same("from (the new item from its start)", v["timeline"]["tracks"][0]["clips"][1]["from"].as_f64().unwrap_or(0.0), 0.0));
    wrong.extend(r.err());
    Row { task: "replace the 2nd clip with another item, keeping its timing", calls, target: 1, before: "2 (read its place; remove_clip + add_clip)", wrong }
}

async fn vertical(a: &mut Agent, ids: &[String]) -> Row {
    let id = a.made(json!([add(&ids[0], "V1", 0.0, 4.0), add(&ids[1], "V1", 4.0, 4.0)])).await;
    let r = a.tool("edit_timeline", json!({ "id": id, "ops": [{ "op": "set", "aspect": "9:16" }] })).await;
    let calls = a.count();
    let v = a.timeline(&id).await;
    let mut wrong = same("size", (v["timeline"]["width"].as_u64(), v["timeline"]["height"].as_u64()), (Some(1080), Some(1920)));
    match r {
        Ok(r) => wrong.extend(same("warned of bars, saying how to fill the frame", r["warnings"].to_string().contains("with bars above and below: to fill it, give them fit cover"), true)),
        Err(e) => wrong.push(e),
    }
    Row { task: "make it 9:16", calls, target: 1, before: "1 (width and height; no word of bars)", wrong }
}

async fn black_gap(a: &mut Agent, ids: &[String]) -> Row {
    let id = a.made(json!([add(&ids[0], "V1", 0.0, 4.0), add(&ids[1], "V1", 6.0, 3.0), add(&ids[2], "V1", 9.0, 3.0), add(&ids[6], "A1", 0.0, 12.0)])).await;
    let read = a.tool("get_timeline", json!({ "id": id })).await.unwrap();
    // (the warning says where, and the edit that fixes it)
    let warning = read["warnings"].as_array().unwrap().iter().filter_map(Value::as_str).find(|w| w.starts_with("black from")).unwrap_or_default().to_string();
    let fix: Option<Value> = warning.find('{').and_then(|i| serde_json::from_str(&warning[i..warning.rfind('}')? + 1]).ok());
    let r = match fix {
        Some(op) => a.tool("edit_timeline", json!({ "id": id, "ops": [op] })).await,
        None => Err(format!("no fix in the warning: {warning:?}")),
    };
    let calls = a.count();
    let v = a.timeline(&id).await;
    let mut wrong = same("V1", spans(&v, "V1"), vec![s(&ids[0], 0.0, 4.0), s(&ids[1], 4.0, 7.0), s(&ids[2], 7.0, 10.0)]);
    wrong.extend(same("the gap's warning", warning.starts_with("black from 4 to 6 s"), true));
    wrong.extend(same("black at 4–6 s after", v["warnings"].to_string().contains("black from 4"), false));
    wrong.extend(r.err());
    Row { task: "find the black gap and fix it", calls, target: 2, before: "2 (gaps listed; the fix worked out by hand)", wrong }
}

async fn undo(a: &mut Agent, ids: &[String]) -> Row {
    let id = a.made(json!([add(&ids[0], "V1", 0.0, 4.0), add(&ids[1], "V1", 4.0, 4.0), add(&ids[2], "V1", 8.0, 4.0)])).await;
    let was = a.timeline(&id).await;
    let done = a.tool("edit_timeline", json!({ "id": id, "ops": [{ "op": "remove_clip", "clip": "V1#2", "ripple": true }] })).await.unwrap();
    a.count();
    let rev = done["rev"].as_u64().unwrap();
    let r = a.tool("edit_timeline", json!({ "id": id, "revert_to": rev - 1 })).await;
    let calls = a.count();
    let v = a.timeline(&id).await;
    let mut wrong = same("tracks", &v["timeline"]["tracks"], &was["timeline"]["tracks"]);
    wrong.extend(same("rev", v["timeline"]["rev"].as_u64(), Some(rev + 1)));
    wrong.extend(r.err());
    Row { task: "undo my last change", calls, target: 1, before: "not over MCP (no history)", wrong }
}

async fn what_changed(a: &mut Agent, ids: &[String]) -> Row {
    let id = a.made(json!([add(&ids[0], "V1", 0.0, 4.0), add(&ids[1], "V1", 4.0, 4.0), add(&ids[6], "A1", 0.0, 8.0)])).await;
    let v = a.timeline(&id).await;
    let (rev, moved) = (v["timeline"]["rev"].as_u64().unwrap(), clip_id(&v, "V1", 1));
    // (the user, in the page)
    a.api("POST", &format!("/api/timelines/{id}/edit"), Some(json!({ "ops": [{ "op": "move_clips", "clips": [moved], "by": 2 }] })), None).await;
    a.api("POST", &format!("/api/timelines/{id}/edit"), Some(json!({ "ops": [{ "op": "update_track", "track": "A1", "muted": true }] })), None).await;
    let r = a.tool("get_timeline", json!({ "id": id, "since": rev })).await;
    let calls = a.count();
    let mut wrong = vec![];
    match r {
        Ok(r) => {
            let changes = r["since"]["changes"].to_string();
            wrong.extend(same("says the clip moved", changes.contains(&format!("{moved}: V1 4–8 s → 6–10 s (2 s later)")), true));
            wrong.extend(same("says the music's muted", changes.contains("(A1): muted"), true));
            wrong.extend(same("edits since", r["since"]["edits"].as_array().map(Vec::len), Some(2)));
        }
        Err(e) => wrong.push(e),
    }
    Row { task: "what changed since rev N (the user edited too)", calls, target: 1, before: "not possible (diff an old copy by hand)", wrong }
}

async fn click_at_cuts(a: &mut Agent, ids: &[String]) -> Row {
    let id = a.made(json!([add(&ids[0], "V1", 0.0, 3.0), add(&ids[1], "V1", 3.0, 4.0), add(&ids[2], "V1", 7.0, 1.5), add(&ids[3], "V1", 8.5, 3.5), add(&ids[4], "V1", 12.0, 3.0)])).await;
    let read = a.tool("get_timeline", json!({ "id": id })).await.unwrap();
    let cuts: Vec<f64> = read["timeline"]["tracks"][0]["clips"].as_array().unwrap().iter().skip(1).map(|c| c["start"].as_f64().unwrap()).collect();
    let mut ops = vec![json!({ "op": "add_track", "kind": "audio", "name": "SFX" })];
    ops.extend(cuts.iter().map(|t| json!({ "op": "add_clip", "item": ids[7], "track": "SFX", "start": t })));
    let r = a.tool("edit_timeline", json!({ "id": id, "ops": ops })).await;
    let calls = a.count();
    let v = a.timeline(&id).await;
    let mut wrong = same("SFX", spans(&v, "SFX").iter().map(|c| c.1).collect::<Vec<_>>(), vec![3.0, 7.0, 8.5, 12.0]);
    wrong.extend(r.err());
    Row { task: "put a sound effect at every cut", calls, target: 2, before: "2", wrong }
}

async fn stale_rev(a: &mut Agent, ids: &[String]) -> Row {
    let id = a.made(json!([add(&ids[0], "V1", 0.0, 4.0), add(&ids[1], "V1", 4.0, 4.0)])).await;
    let rev = a.timeline(&id).await["timeline"]["rev"].as_u64().unwrap();
    a.api("POST", &format!("/api/timelines/{id}/edit"), Some(json!({ "ops": [{ "op": "update_track", "track": "V1", "name": "Pictures" }] })), None).await;
    let edit = |rev: u64| json!({ "id": id, "rev": rev, "ops": [{ "op": "update_clip", "clip": "Pictures#2", "duration": 2 }] });
    let mut wrong = vec![];
    // (refused: it says what changed, and the revision it's at)
    if let Err(e) = a.tool("edit_timeline", edit(rev)).await {
        wrong.extend(same("says what changed", e.contains("renamed V1 → Pictures"), true));
        let now = e.split("again with rev ").nth(1).and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()).and_then(|r| r.parse().ok()).unwrap_or(0);
        wrong.extend(a.tool("edit_timeline", edit(now)).await.err());
    } else {
        wrong.push("an edit at an old revision was made".into());
    }
    let calls = a.count();
    let v = a.timeline(&id).await;
    wrong.extend(same("Pictures", spans(&v, "Pictures"), vec![s(&ids[0], 0.0, 4.0), s(&ids[1], 4.0, 6.0)]));
    Row { task: "edit after the user changed it (an old rev)", calls, target: 2, before: "3 (refused, read again, edit)", wrong }
}

async fn long_timeline(a: &mut Agent, ids: &[String]) -> Row {
    let ops: Vec<Value> = (0..600).map(|_| json!({ "op": "add_clip", "item": ids[8], "duration": 0.5 })).collect();
    let id = a.made(json!(ops)).await;
    let r = a.tool("edit_timeline", json!({ "id": id, "ops": [{ "op": "shift", "at": 0, "by": 1 }] })).await;
    let calls = a.count();
    let mut wrong = vec![];
    match r {
        Ok(r) => {
            let size = r.to_string().len();
            wrong.extend(same("the answer is at most 16 KB", size <= 16_000, true));
            wrong.extend(same("the summary says what it leaves out", r["summary"].as_str().unwrap_or_default().contains("… 560 more, #36–#595"), true));
            wrong.extend(same("changes are cut short", r["changes"].as_array().map(Vec::len), Some(61)));
        }
        Err(e) => wrong.push(e),
    }
    Row { task: "edit a 600-clip timeline (the answer stays small)", calls, target: 1, before: "1 (a summary of every clip, ~26 KB)", wrong }
}
