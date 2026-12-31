//! Everyday timeline edits over MCP, each done right and in few calls, and wrong ones refused helpfully:
//! `cargo test --test agent_timeline -- --nocapture` prints each next to its target.

use filmothy::media::ffmpeg::Ffmpeg;
use serde_json::{Value, json};
use std::{fs, io::{BufRead, BufReader, Read}, path::{Path, PathBuf}, process::{Child, Command}, time::Duration};

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct App(Child, String);
impl Drop for App {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(dir: &Path) -> App {
    let mut child = Command::new(env!("CARGO_BIN_EXE_filmothy"))
        .args(["--no-open", "--port", "0", "--library", dir.join("library").to_str().unwrap()])
        .env("XDG_CONFIG_HOME", dir.join("config")).env("OPENROUTER_API_KEY", "").env("OPENROUTER_BASE_URL", "http://127.0.0.1:9")
        .env_remove("FILMOTHY_LIBRARY").stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped())
        .spawn().unwrap();
    let mut said = BufReader::new(child.stderr.take().unwrap());
    let base = said.by_ref().lines().map_while(Result::ok)
        .find_map(|l| l.strip_prefix("Filmothy running at ").map(String::from)).expect("the app starts");
    std::thread::spawn(move || std::io::copy(&mut said, &mut std::io::sink()));
    App(child, base)
}

struct Agent {
    http: reqwest::Client,
    base: String,
    /// Its id.
    board: String,
    rpc: u64,
    reads: usize,
    edits: usize,
}

impl Agent {
    async fn api(&self, method: &str, url: &str, body: Option<Value>, raw: Option<Vec<u8>>) -> Value {
        let on = if ["/api/", "/openapi", "/mcp"].iter().any(|p| url.starts_with(p)) { String::new() } else { format!("/api/boards/{}", self.board) };
        let mut r = self.http.request(method.parse().unwrap(), format!("{}{on}{url}", self.base));
        if let Some(b) = body { r = r.json(&b); }
        if let Some(b) = raw { r = r.body(b); }
        let r = r.send().await.unwrap();
        let ok = r.status().is_success();
        let v: Value = r.json().await.unwrap();
        assert!(ok, "{method} {url}: {v}");
        v
    }

    async fn tool(&mut self, name: &str, mut args: Value) -> Result<String, String> {
        args["board"] = json!(self.board);
        self.rpc += 1;
        if name == "get_timeline" { self.reads += 1 } else { self.edits += 1 }
        let msg = json!({ "jsonrpc": "2.0", "id": self.rpc, "method": "tools/call", "params": { "name": name, "arguments": args } });
        let r: Value = self.http.post(format!("{}/mcp", self.base)).json(&msg).send().await.unwrap().json().await.unwrap();
        let res = &r["result"];
        let said = res["content"][0]["text"].as_str().unwrap_or_default().to_string();
        if res["isError"] == json!(true) { Err(said) } else { Ok(said) }
    }

    fn count(&mut self) -> (usize, usize) {
        let n = (self.reads, self.edits);
        (self.reads, self.edits) = (0, 0);
        n
    }

    async fn timeline(&self, id: &str) -> Value {
        self.api("GET", &format!("/timelines/{id}"), None, None).await
    }

    async fn made(&self, ops: Value) -> String {
        self.api("POST", "/timelines", Some(json!({ "name": "task", "size": "640x360", "ops": ops })), None).await["id"].as_str().unwrap().to_string()
    }
}

/// A clip as get_timeline says it: `V1#2 c5 video #3 "shot2" 4–7 s`.
struct Said {
    id: String,
    name: String,
    start: f64,
    end: f64,
}

fn said_on(text: &str, track: &str) -> Vec<Said> {
    text.split("; ").filter_map(|part| {
        let (_, clip) = part.rsplit_once(&format!("{track}#"))?;
        let (_, after) = clip.rsplit_once("\" ")?;
        let (start, end) = after.split_once(" s")?.0.split_once('–')?;
        Some(Said {
            id: clip.split(' ').nth(1)?.into(), name: clip.split('"').nth(1)?.into(), start: start.parse().ok()?, end: end.parse().ok()?,
        })
    }).collect()
}

/// The revision an answer gives.
fn revision(text: &str) -> u64 {
    text.split("revision ").filter_map(|p| p.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()).last().unwrap_or(0)
}

/// (item, start, end, volume) of each clip.
fn track(v: &Value, name: &str) -> Vec<(String, f64, f64, f64)> {
    let t = v["timeline"]["tracks"].as_array().unwrap().iter().find(|t| t["name"] == name).unwrap_or_else(|| panic!("no track {name}: {v}"));
    t["clips"].as_array().unwrap().iter().map(|c| {
        let s = c["start"].as_f64().unwrap();
        (c["item"].as_str().unwrap().to_string(), s, ((s + c["duration"].as_f64().unwrap()) * 1000.0).round() / 1000.0, c["volume"].as_f64().unwrap_or(1.0))
    }).collect()
}

/// (item, start, end) of each clip.
fn spans(v: &Value, name: &str) -> Vec<(String, f64, f64)> {
    track(v, name).into_iter().map(|(i, s, e, _)| (i, s, e)).collect()
}

fn make_media(ff: &Ffmpeg, dir: &Path) {
    let run = |args: &[&str]| {
        let o = ff.command().args(args).output().unwrap();
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    };
    let film = |picture: &str, tone: &str, name: &str| {
        let inputs = ["-f", "lavfi", "-i", picture, "-f", "lavfi", "-i", tone, "-shortest"];
        let coded = ["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"];
        run(&[&inputs[..], &coded, &[dir.join(name).to_str().unwrap()]].concat());
    };
    for i in 1..=5 {
        film("testsrc=s=160x90:r=30:d=8", &format!("sine=f={}:d=8", 200 * i), &format!("shot{i}.mp4"));
    }
    film("testsrc2=s=160x90:r=30:d=6", "sine=f=150:d=6", "interview.mp4");
    run(&["-f", "lavfi", "-i", "sine=f=330:d=40", dir.join("music.wav").to_str().unwrap()]);
    run(&["-f", "lavfi", "-i", "sine=f=1000:d=0.3", dir.join("click.wav").to_str().unwrap()]);
}

/// In order: shot1 to shot5, interview, music, click, title.
async fn add_media(a: &Agent, dir: &Path) -> Vec<String> {
    let mut ids = vec![];
    for name in ["shot1.mp4", "shot2.mp4", "shot3.mp4", "shot4.mp4", "shot5.mp4", "interview.mp4", "music.wav", "click.wav"] {
        let it = a.api("POST", &format!("/images?name={name}"), None, Some(fs::read(dir.join(name)).unwrap())).await;
        let id = it["id"].as_str().unwrap().to_string();
        for _ in 0..300 {
            if a.api("GET", &format!("/items/{id}"), None, None).await["seconds"].is_number() { break; }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        ids.push(id);
    }
    ids.push(a.api("POST", "/texts", Some(json!({ "text": "Summer, cut short" })), None).await["id"].as_str().unwrap().to_string());
    ids
}

/// `calls`: (reads, edits).
struct Row {
    task: &'static str,
    calls: (usize, usize),
    target: usize,
    wrong: Vec<String>,
}

fn same<T: PartialEq + std::fmt::Debug>(what: &str, got: T, want: T) -> Vec<String> {
    if got == want { vec![] } else { vec![format!("{what}: got {got:?}, want {want:?}")] }
}

#[path = "agent_timeline/tasks.rs"]
mod tasks;
#[path = "agent_timeline/errors.rs"]
mod errors;

#[test]
fn agent_edits() {
    let Ok(ff) = Ffmpeg::find() else { panic!("no ffmpeg: build with it (see build.rs)") };
    let dir = Dir(std::env::temp_dir().join(format!("filmothy-agent-eval-{}", std::process::id())));
    let media = dir.0.join("media");
    fs::create_dir_all(&media).unwrap();
    make_media(&ff, &media);
    let app = start(&dir.0);
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let mut a = Agent { http: reqwest::Client::new(), base: app.1.clone(), board: String::new(), rpc: 0, reads: 0, edits: 0 };
        for _ in 0..200 {
            if a.http.get(format!("{}/api/state", a.base)).send().await.is_ok_and(|r| r.status().is_success()) { break; }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let made = a.api("POST", "/api/boards", Some(json!({ "name": "Agent eval" })), None).await;
        a.board = made["id"].as_str().unwrap().to_string();
        let ids = add_media(&a, &media).await;
        let rows = tasks::all(&mut a, &ids).await;
        let errors = errors::all(&mut a, &ids).await;
        println!("\n{:<58} {:>13} {:>7} result", "task", "calls (r+e)", "target");
        for r in &rows {
            let n = r.calls.0 + r.calls.1;
            let ok = r.wrong.is_empty() && n <= r.target;
            let (calls, target) = (format!("{n} ({}+{})", r.calls.0, r.calls.1), format!("<= {}", r.target));
            println!("{:<58} {calls:>13} {target:>7} {}", r.task, if ok { "pass" } else { "FAIL" });
            for w in &r.wrong { println!("    {w}"); }
        }
        let clear = errors.iter().filter(|e| e.is_none()).count();
        println!("\nwrong edits whose error says which edit and what would work: {clear} of {}", errors.len());
        for e in errors.iter().flatten() { println!("    {e}"); }
        let failed: Vec<&str> = rows.iter().filter(|r| !r.wrong.is_empty() || r.calls.0 + r.calls.1 > r.target).map(|r| r.task).collect();
        assert!(failed.is_empty() && errors.iter().all(Option::is_none), "missed: {failed:?}; errors not actionable: {}", errors.iter().flatten().count());
    });
}
