//! Timelines as an assistant edits them, measured: everyday editing tasks done over
//! MCP against a running app, each checked to make exactly the timeline asked for,
//! and counted in calls (reads and edits) against a target. And a set of wrong
//! edits, each of whose errors must say which edit it was, and what would work.
//! `cargo test --test agent_timeline -- --nocapture` prints every task next to its
//! target (and how many calls it took before handles, swap_clips, ripple, item,
//! revert_to and since); the test fails on any task done wrong or over its target.
//!
//! The media are made here by ffmpeg: five numbered shots of 8 s, an interview of
//! 6 s, music of 40 s, a click; and a title card (a text).

use moodboard::media::ffmpeg::Ffmpeg;
use serde_json::{Value, json};
use std::{fs, path::{Path, PathBuf}, process::{Child, Command}, time::Duration};

/// A folder of its own, gone afterwards.
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The app, running on a port of its own, stopped afterwards.
struct App(Child, String);
impl Drop for App {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(dir: &Path) -> App {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let child = Command::new(env!("CARGO_BIN_EXE_moodboard"))
        .args(["--no-open", "--port", &port.to_string(), "--library", dir.join("library").to_str().unwrap()])
        .env("XDG_CONFIG_HOME", dir.join("config")).env("OPENROUTER_API_KEY", "").env("OPENROUTER_BASE_URL", "http://127.0.0.1:9")
        .env_remove("MOODBOARD_LIBRARY").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
        .spawn().unwrap();
    App(child, format!("http://127.0.0.1:{port}"))
}

/// Talking to the app: its API (to set things up, or as the user in the page would), and MCP
/// (as the assistant: every call counted).
struct Agent {
    http: reqwest::Client,
    base: String,
    rpc: u64,
    reads: usize,
    edits: usize,
}

impl Agent {
    async fn api(&self, method: &str, url: &str, body: Option<Value>, raw: Option<Vec<u8>>) -> Value {
        let mut r = self.http.request(method.parse().unwrap(), format!("{}{url}", self.base));
        if let Some(b) = body { r = r.json(&b); }
        if let Some(b) = raw { r = r.body(b); }
        let r = r.send().await.unwrap();
        let ok = r.status().is_success();
        let v: Value = r.json().await.unwrap();
        assert!(ok, "{method} {url}: {v}");
        v
    }

    /// A tool called. -> its answer (the JSON it says), or its error.
    async fn tool(&mut self, name: &str, args: Value) -> Result<Value, String> {
        self.rpc += 1;
        if name == "get_timeline" { self.reads += 1 } else { self.edits += 1 }
        let msg = json!({ "jsonrpc": "2.0", "id": self.rpc, "method": "tools/call", "params": { "name": name, "arguments": args } });
        let r: Value = self.http.post(format!("{}/mcp", self.base)).json(&msg).send().await.unwrap().json().await.unwrap();
        let res = &r["result"];
        let text = |k: usize| res["content"][k]["text"].as_str().unwrap_or_default().to_string();
        if res["isError"] == json!(true) {
            return Err(text(0));
        }
        // (get_timeline: the summary, then the rest as JSON)
        match serde_json::from_str::<Value>(&text(0)) {
            Ok(v) => Ok(v),
            Err(_) => { let mut v: Value = serde_json::from_str(&text(1)).unwrap(); v["summary"] = json!(text(0)); Ok(v) }
        }
    }

    fn count(&mut self) -> (usize, usize) {
        let n = (self.reads, self.edits);
        (self.reads, self.edits) = (0, 0);
        n
    }

    /// A timeline as the API gives it (not counted: it's the eval looking).
    async fn timeline(&self, id: &str) -> Value {
        self.api("GET", &format!("/api/timelines/{id}"), None, None).await
    }

    /// A timeline made for a task (not counted). -> its id.
    async fn made(&self, ops: Value) -> String {
        self.api("POST", "/api/timelines", Some(json!({ "name": "task", "size": "640x360", "ops": ops })), None).await["id"].as_str().unwrap().to_string()
    }
}

/// A track's clips, as (item, start, end, volume): what the eval checks.
fn track(v: &Value, name: &str) -> Vec<(String, f64, f64, f64)> {
    let t = v["timeline"]["tracks"].as_array().unwrap().iter().find(|t| t["name"] == name).unwrap_or_else(|| panic!("no track {name}: {v}"));
    t["clips"].as_array().unwrap().iter().map(|c| {
        let s = c["start"].as_f64().unwrap();
        (c["item"].as_str().unwrap().to_string(), s, ((s + c["duration"].as_f64().unwrap()) * 1000.0).round() / 1000.0, c["volume"].as_f64().unwrap_or(1.0))
    }).collect()
}

/// Times and items of a track, briefly.
fn spans(v: &Value, name: &str) -> Vec<(String, f64, f64)> {
    track(v, name).into_iter().map(|(i, s, e, _)| (i, s, e)).collect()
}

fn make_media(ff: &Ffmpeg, dir: &Path) {
    let run = |args: &[&str]| { let o = ff.command().args(args).output().unwrap(); assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr)); };
    for i in 1..=5 {
        let p = dir.join(format!("shot{i}.mp4"));
        let tone = format!("sine=f={}:d=8", 200 * i);
        run(&["-f", "lavfi", "-i", "testsrc=s=160x90:r=30:d=8", "-f", "lavfi", "-i", &tone, "-shortest", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", p.to_str().unwrap()]);
    }
    let p = dir.join("interview.mp4");
    run(&["-f", "lavfi", "-i", "testsrc2=s=160x90:r=30:d=6", "-f", "lavfi", "-i", "sine=f=150:d=6", "-shortest", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", p.to_str().unwrap()]);
    run(&["-f", "lavfi", "-i", "sine=f=330:d=40", dir.join("music.wav").to_str().unwrap()]);
    run(&["-f", "lavfi", "-i", "sine=f=1000:d=0.3", dir.join("click.wav").to_str().unwrap()]);
}

/// The items: shot1…shot5, interview, music, click, title.
async fn add_media(a: &Agent, dir: &Path) -> Vec<String> {
    let mut ids = vec![];
    for name in ["shot1.mp4", "shot2.mp4", "shot3.mp4", "shot4.mp4", "shot5.mp4", "interview.mp4", "music.wav", "click.wav"] {
        let it = a.api("POST", &format!("/api/images?name={name}"), None, Some(fs::read(dir.join(name)).unwrap())).await;
        let id = it["id"].as_str().unwrap().to_string();
        for _ in 0..300 {
            if a.api("GET", &format!("/api/items/{id}"), None, None).await["seconds"].is_number() { break; }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        ids.push(id);
    }
    ids.push(a.api("POST", "/api/texts", Some(json!({ "text": "Summer, cut short" })), None).await["id"].as_str().unwrap().to_string());
    ids
}

/// A task's result: what it was, calls taken (reads, edits), its target, before, and what went wrong.
struct Row {
    task: &'static str,
    calls: (usize, usize),
    target: usize,
    before: &'static str,
    wrong: Vec<String>,
}

/// What's wrong, if `got` isn't `want`.
fn same<T: PartialEq + std::fmt::Debug>(what: &str, got: T, want: T) -> Vec<String> {
    if got == want { vec![] } else { vec![format!("{what}: got {got:?}, want {want:?}")] }
}

#[path = "agent_timeline/tasks.rs"]
mod tasks;
#[path = "agent_timeline/errors.rs"]
mod errors;

#[test]
fn agent_edits() {
    let Ok(ff) = Ffmpeg::find() else { panic!("no ffmpeg: build with it (see build/ffmpeg.rs)") };
    let dir = Dir(std::env::temp_dir().join(format!("moodboard-agent-eval-{}", std::process::id())));
    let media = dir.0.join("media");
    fs::create_dir_all(&media).unwrap();
    make_media(&ff, &media);
    let app = start(&dir.0);
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let mut a = Agent { http: reqwest::Client::new(), base: app.1.clone(), rpc: 0, reads: 0, edits: 0 };
        for _ in 0..200 {
            if a.http.get(format!("{}/api/state", a.base)).send().await.is_ok_and(|r| r.status().is_success()) { break; }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        a.api("POST", "/api/create", Some(json!({ "name": "Agent eval" })), None).await;
        let ids = add_media(&a, &media).await;
        let rows = tasks::all(&mut a, &ids).await;
        let errors = errors::all(&mut a, &ids).await;
        println!("\n{:<58} {:>13} {:>7} {:<44} result", "task", "calls (r+e)", "target", "before");
        for r in &rows {
            let n = r.calls.0 + r.calls.1;
            let ok = r.wrong.is_empty() && n <= r.target;
            println!("{:<58} {:>13} {:>7} {:<44} {}", r.task, format!("{n} ({}+{})", r.calls.0, r.calls.1), format!("<= {}", r.target), r.before, if ok { "pass" } else { "FAIL" });
            for w in &r.wrong { println!("    {w}"); }
        }
        println!("\nwrong edits whose error says which edit and what would work: {} of {}", errors.len() - errors.iter().filter(|e| e.is_some()).count(), errors.len());
        for e in errors.iter().flatten() { println!("    {e}"); }
        let failed: Vec<&str> = rows.iter().filter(|r| !r.wrong.is_empty() || r.calls.0 + r.calls.1 > r.target).map(|r| r.task).collect();
        assert!(failed.is_empty() && errors.iter().all(Option::is_none), "missed: {failed:?}; errors not actionable: {}", errors.iter().flatten().count());
    });
}
