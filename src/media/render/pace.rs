//! How fast a live stream is made. A page plays it in real time, so making it much faster
//! only makes the CPU spike while the page fills its buffer (and each seek starts a stream
//! again); but it mustn't fall behind. So: a head start, made a few times faster than it
//! plays, then a little faster than it plays. Waiting (when nobody takes what's made)
//! saves up a head start again, never more than the first.

use std::time::{Duration, Instant};

/// A head start of `head` seconds (of the timeline), made at `rush` times real time at
/// most, then `speed` times real time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    pub head: f64,
    pub rush: f64,
    pub speed: f64,
}

impl Pace {
    /// For a page playing it: 3 s at three times real time (a second's work, on a core or
    /// two), then a tenth faster than it plays (so it gets further ahead slowly; fallen
    /// behind, it catches up at once).
    pub const PLAY: Pace = Pace { head: 3.0, rush: 3.0, speed: 1.1 };
    /// As fast as it's taken.
    pub const FULL: Pace = Pace { head: f64::INFINITY, rush: f64::INFINITY, speed: f64::INFINITY };
}

impl Default for Pace {
    fn default() -> Pace {
        Pace::PLAY
    }
}

/// Seconds that may be made now (at most `head`; less than none: owed), saved up as time
/// goes by; and when the next may be made at the soonest (at `rush`).
pub struct Paced {
    pace: Pace,
    may: f64,
    at: Instant,
    next: Instant,
}

impl Paced {
    pub fn new(pace: Pace) -> Paced {
        let now = Instant::now();
        Paced { pace, may: pace.head, at: now, next: now }
    }

    /// Wait till `secs` more of the timeline may be made.
    pub fn wait(&mut self, secs: f64) {
        let Pace { head, rush, speed } = self.pace;
        let mut now = Instant::now();
        if rush.is_finite() && rush > 0.0 {
            if self.next > now {
                std::thread::sleep(self.next - now);
                now = Instant::now();
            }
            // (late, it doesn't go faster than `rush` to make up for it)
            let gap = Duration::from_secs_f64(secs / rush);
            self.next = self.next.max(now.checked_sub(gap).unwrap_or(now)) + gap;
        }
        if !head.is_finite() || !speed.is_finite() || speed <= 0.0 {
            return;
        }
        // (owing, it sleeps that off: the time slept is counted next time, as all time is)
        self.may = (self.may + (now - self.at).as_secs_f64() * speed).min(head) - secs;
        self.at = now;
        if self.may < 0.0 {
            std::thread::sleep(Duration::from_secs_f64(-self.may / speed));
        }
    }
}
