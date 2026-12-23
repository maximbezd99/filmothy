use super::Client;
use serde_json::{Value, json};
use std::time::Duration;

pub const MODEL: &str = "google/gemini-embedding-2";
/// Of the model's 3,072: searches are as good with these (measured), at a quarter of the room.
pub const DIMS: usize = 768;

/// `stop`: no other will come either, as the key was turned down or there's no credit left.
pub struct Failed {
    pub stop: bool,
    pub msg: String,
}

enum Try {
    Got(Vec<Vec<f32>>),
    No(Failed),
    Again(String),
}

impl Client {
    /// Each vector has length 1. 16 pictures in one request take hardly longer than one.
    pub async fn embed(&self, key: &str, inputs: Vec<Value>) -> Result<Vec<Vec<f32>>, Failed> {
        let n = inputs.len();
        let body = json!({ "model": MODEL, "input": inputs });
        let mut wait = 2;
        for attempt in 0..4 {
            match self.embed_once(key, &body, n).await {
                Try::Got(v) => return Ok(v),
                Try::No(f) => return Err(f),
                Try::Again(msg) if attempt == 3 => return Err(Failed { stop: false, msg }),
                Try::Again(_) => {}
            }
            tokio::time::sleep(Duration::from_secs(wait)).await;
            wait *= 3;
        }
        unreachable!()
    }

    async fn embed_once(&self, key: &str, body: &Value, n: usize) -> Try {
        let resp = self.http.post(self.url("/embeddings")).bearer_auth(key).json(body)
            .timeout(Duration::from_secs(120)).send().await;
        let r = match resp {
            Ok(r) => r,
            Err(e) => return Try::Again(format!("couldn't reach OpenRouter: {e}")),
        };
        let code = r.status().as_u16();
        let v: Value = r.json().await.unwrap_or(Value::Null);
        if !(200..300).contains(&code) {
            let msg = v["error"]["message"].as_str().map(str::to_string).unwrap_or_else(|| format!("OpenRouter answered {code}"));
            return match code {
                401 | 403 => Try::No(Failed { stop: true, msg: "OpenRouter didn't accept the key".into() }),
                402 => Try::No(Failed { stop: true, msg: "no OpenRouter credit left".into() }),
                400 | 404 | 413 | 422 => Try::No(Failed { stop: false, msg }),
                _ => Try::Again(msg),
            };
        }
        let mut out = vec![vec![]; n];
        for (k, d) in v["data"].as_array().into_iter().flatten().enumerate() {
            let i = d["index"].as_u64().map_or(k, |i| i as usize);
            let mut e: Vec<f32> = d["embedding"].as_array().into_iter().flatten().take(DIMS).map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
            let len = e.iter().map(|x| x * x).sum::<f32>().sqrt();
            if i < n && e.len() == DIMS && len > 0.0 {
                e.iter_mut().for_each(|x| *x /= len);
                out[i] = e;
            }
        }
        if out.iter().all(|e| !e.is_empty()) {
            Try::Got(out)
        } else {
            Try::Again(format!("OpenRouter sent no vectors: {}", v.to_string().chars().take(200).collect::<String>()))
        }
    }
}
