//! Wrong edits, as assistants make them: each must be refused, saying which edit it
//! was (its place in the list and its op), and naming what would work instead. And
//! the edit tool's manual must name every op there is.

use super::Agent;
use serde_json::{Value, json};

/// What's wrong with each error: None if it's actionable.
pub async fn all(a: &mut Agent, ids: &[String]) -> Vec<Option<String>> {
    let (s1, s2, s3, music) = (&ids[0], &ids[1], &ids[2], &ids[6]);
    let id = a.made(json!([
        { "op": "add_clip", "item": s1, "track": "V1", "start": 0, "duration": 4 },
        { "op": "add_clip", "item": s2, "track": "V1", "start": 6, "duration": 4 },
        { "op": "add_clip", "item": music, "track": "A1", "start": 0, "duration": 10 },
    ])).await;
    let wrong: Vec<(Value, &str, Vec<&str>)> = vec![
        (json!({ "op": "remove_clip", "clip": "c99" }), "remove_clip", vec!["there's no clip \"c99\"", "V1 (t1): c1 c2", "V1#1"]),
        (json!({ "op": "update_track", "track": "Music", "muted": true }), "update_track", vec!["there are V1 t1 (video, place 0), A1 t2 (audio, place 1)"]),
        (json!({ "op": "add_clip", "item": music, "track": "V1" }), "add_clip", vec!["put it on an audio track (A1)"]),
        (json!({ "op": "add_clip", "item": s3, "track": "V1", "start": 2 }), "add_clip", vec!["overlap c1", "free from 10 s", "\"overwrite\""]),
        (json!({ "op": "move_clips", "clips": ["c2"], "by": -3 }), "move_clips", vec!["at most 2 s earlier"]),
        (json!({ "op": "split_clip", "clip": "c1", "at": 7 }), "split_clip", vec!["isn't inside clip c1", "V1 has clip c2", "V1@7"]),
        (json!({ "op": "close_gap", "track": "V1", "at": 2 }), "close_gap", vec!["has clip c1", "the gaps on V1 are at 4–6 s"]),
        (json!({ "op": "update_clip", "clip": "c1", "duration": 9 }), "update_clip", vec!["can be at most 8"]),
        (json!({ "op": "remove_clip", "clip": "V1#9" }), "remove_clip", vec!["track V1 has 2 clips", "#-1 the last"]),
        (json!({ "op": "set", "aspect": "2:1" }), "set", vec!["16:9, 9:16"]),
        (json!({ "op": "trim", "clip": "c1" }), "trim", vec!["expected one of", "`update_clip`"]),
        (json!({ "op": "update_clip", "clip": "c1", "length": 3 }), "update_clip", vec!["unknown field `length`", "`duration`"]),
        (json!({ "op": "swap_clips", "a": "c1", "b": "V1#1" }), "swap_clips", vec!["two different clips"]),
        (json!({ "op": "shift", "at": 5, "by": -3, "tracks": ["V1"] }), "shift", vec!["move at most 2 s earlier"]),
        (json!({ "op": "add_clip", "item": "nope" }), "add_clip", vec!["no item \"nope\"", "search or get_page"]),
        (json!({ "op": "update_clip", "clip": "A1@20", "volume": 0 }), "update_clip", vec!["nothing is on track A1 at 20 s", "the nearest is c3"]),
    ];
    let mut out = vec![];
    for (op, name, says) in wrong {
        // (second in the list, after one that's fine)
        let ops = json!([{ "op": "update_track", "track": "V1", "volume": 1 }, op]);
        out.push(check(a.tool("edit_timeline", json!({ "id": id, "ops": ops })).await, &[&format!("edit 2 ({name})"), "Nothing was changed"], &says));
    }
    // (not an op: going back too far, an old revision)
    out.push(check(a.tool("edit_timeline", json!({ "id": id, "revert_to": 999 })).await, &[], &["revision 999 of this timeline isn't kept", "are kept"]));
    let rev = a.timeline(&id).await["timeline"]["rev"].as_u64().unwrap();
    a.api("POST", &format!("/api/timelines/{id}/edit"), Some(json!({ "ops": [{ "op": "move_clips", "clips": ["c2"], "by": 1 }] })), None).await;
    let stale = a.tool("edit_timeline", json!({ "id": id, "rev": rev, "ops": [{ "op": "remove_clip", "clip": "c1" }] })).await;
    out.push(check(stale, &[], &["changed since revision", "What changed since: c2: V1 6–10 s → 7–11 s (1 s later)", &format!("again with rev {}", rev + 1)]));
    out.push(manual(a).await);
    out
}

/// None if `r` is an error saying all of `which` and `says`, else what's missing.
fn check(r: Result<Value, String>, which: &[&str], says: &[&str]) -> Option<String> {
    let e = match r {
        Ok(_) => return Some(format!("not refused, though it should say {says:?}")),
        Err(e) => e,
    };
    let missing: Vec<&&str> = which.iter().chain(says).filter(|s| !e.contains(**s)).collect();
    (!missing.is_empty()).then(|| format!("{e}\n      lacks {missing:?}"))
}

/// None if edit_timeline's manual names every op the API has, with an example of each new one.
async fn manual(a: &mut Agent) -> Option<String> {
    let doc = a.api("GET", "/openapi.json", None, None).await;
    let ops: Vec<String> = doc["components"]["schemas"]["Op"]["oneOf"].as_array()?.iter()
        .filter_map(|o| Some(o["properties"]["op"]["enum"][0].as_str()?.to_string())).collect();
    let tools = a.api("POST", "/mcp", Some(json!({ "jsonrpc": "2.0", "id": 0, "method": "tools/list" })), None).await;
    let edit = tools["result"]["tools"].as_array()?.iter().find(|t| t["name"] == "edit_timeline")?.to_string();
    let missing: Vec<&String> = ops.iter().filter(|o| !edit.contains(&format!("`{o}`"))).collect();
    let examples = ["{\\\"op\\\":\\\"swap_clips\\\"", "{\\\"op\\\":\\\"shift\\\"", "{\\\"op\\\":\\\"set\\\",\\\"aspect\\\""];
    let no_example: Vec<&&str> = examples.iter().filter(|x| !edit.contains(**x)).collect();
    (ops.len() < 14 || !missing.is_empty() || !no_example.is_empty()).then(|| format!("the edit tool's manual lacks ops {missing:?} (of {}), examples {no_example:?}", ops.len()))
}
