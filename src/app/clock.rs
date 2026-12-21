//! The revision: a number that changes whenever anything shown changes, so
//! pages and assistants can tell cheaply whether to look again, and wait for
//! the next change.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Notify;

pub struct Clock {
    rev: AtomicU64,
    /// Wakes everyone waiting for a change (see `changed`).
    ticked: Notify,
}

impl Default for Clock {
    /// Starts at the time (in ms, times 1000), so it's higher than any from
    /// before the app was restarted.
    fn default() -> Clock {
        let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        Clock { rev: AtomicU64::new(ms.max(1) * 1000), ticked: Notify::new() }
    }
}

impl Clock {
    pub fn now(&self) -> u64 {
        self.rev.load(Ordering::SeqCst)
    }

    /// Something changed: the next revision, and everyone waiting is told.
    pub fn tick(&self) -> u64 {
        let rev = self.rev.fetch_add(1, Ordering::SeqCst) + 1;
        self.ticked.notify_waiters();
        rev
    }

    /// Wait until the revision is no longer `since`, or until `max` has passed.
    pub async fn changed(&self, since: u64, max: Duration) {
        let wait = self.ticked.notified();
        if self.now() != since {
            return;
        }
        let _ = tokio::time::timeout(max, wait).await;
    }
}
