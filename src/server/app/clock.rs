//! The revision: a number that goes up whenever anything shown changes, on any board.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Notify;

pub struct Clock {
    rev: AtomicU64,
    ticked: Notify,
}

impl Default for Clock {
    /// Starts at the time, to be higher than any revision from before a restart.
    fn default() -> Clock {
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        Clock { rev: AtomicU64::new(ms.max(1) * 1000), ticked: Notify::new() }
    }
}

impl Clock {
    pub fn now(&self) -> u64 {
        self.rev.load(Ordering::SeqCst)
    }

    pub fn tick(&self) -> u64 {
        let rev = self.rev.fetch_add(1, Ordering::SeqCst) + 1;
        self.ticked.notify_waiters();
        rev
    }

    pub async fn changed(&self, since: u64, max: Duration) {
        let wait = self.ticked.notified();
        if self.now() != since {
            return;
        }
        let _ = tokio::time::timeout(max, wait).await;
    }
}
