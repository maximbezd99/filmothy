use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[derive(Default, Debug)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
}

impl Progress {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RenderError {
    Stopped,
    Failed(String),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::Stopped => f.write_str("stopped"),
            RenderError::Failed(why) => f.write_str(why),
        }
    }
}

impl From<String> for RenderError {
    fn from(why: String) -> RenderError {
        RenderError::Failed(why)
    }
}

impl From<&str> for RenderError {
    fn from(why: &str) -> RenderError {
        RenderError::Failed(why.to_string())
    }
}
