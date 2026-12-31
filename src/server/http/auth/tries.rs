//! How often a passcode may be tried, by where the tries come from.

use std::{collections::HashMap, sync::Mutex, time::{Duration, Instant}};
use tokio::sync::{Semaphore, SemaphorePermit};

const TRIES: u32 = 10;
const WITHIN: Duration = Duration::from_secs(15 * 60);
/// Checking one takes 19 MB.
const AT_ONCE: usize = 4;

pub(super) struct Tries {
    by: Mutex<HashMap<String, (u32, Instant)>>,
    turns: Semaphore,
}

impl Default for Tries {
    fn default() -> Tries {
        Tries { by: Default::default(), turns: Semaphore::new(AT_ONCE) }
    }
}

impl Tries {
    /// Counted before it's known whether it was right, or many at once would all be the first.
    pub fn may(&self, from: &str) -> bool {
        let mut by = self.by.lock().unwrap();
        by.retain(|_, (_, since)| since.elapsed() < WITHIN);
        let (n, _) = by.entry(from.to_string()).or_insert((0, Instant::now()));
        *n += 1;
        *n <= TRIES
    }

    pub fn forget(&self, from: &str) {
        self.by.lock().unwrap().remove(from);
    }

    pub async fn turn(&self) -> SemaphorePermit<'_> {
        self.turns.acquire().await.expect("it's never closed")
    }
}
