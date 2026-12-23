//! How fast a live stream is made. Much faster than it plays only makes the CPU spike, as each seek
//! starts a stream again, but it mustn't fall behind: so a head start, then a little faster than it plays.

use std::time::{Duration, Instant};

/// `head` seconds of the timeline at up to `rush` times real time, then `speed` times real time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    pub head: f64,
    pub rush: f64,
    pub speed: f64,
}

impl Pace {
    pub const PLAY: Pace = Pace { head: 3.0, rush: 3.0, speed: 1.1 };
    pub const FULL: Pace = Pace { head: f64::INFINITY, rush: f64::INFINITY, speed: f64::INFINITY };
}

impl Default for Pace {
    fn default() -> Pace {
        Pace::PLAY
    }
}

pub struct Paced {
    pace: Pace,
    /// Seconds of the timeline that may be made now, saved up as time goes by; below 0 is owed.
    may: f64,
    at: Instant,
    next: Instant,
}

impl Paced {
    pub fn new(pace: Pace) -> Paced {
        let now = Instant::now();
        Paced { pace, may: pace.head, at: now, next: now }
    }

    pub fn wait(&mut self, secs: f64) {
        let Pace { head, rush, speed } = self.pace;
        let mut now = Instant::now();
        if rush.is_finite() && rush > 0.0 {
            if self.next > now {
                std::thread::sleep(self.next - now);
                now = Instant::now();
            }
            // Late, it doesn't go faster than `rush` to make up for it.
            let gap = Duration::from_secs_f64(secs / rush);
            self.next = self.next.max(now.checked_sub(gap).unwrap_or(now)) + gap;
        }
        if !head.is_finite() || !speed.is_finite() || speed <= 0.0 {
            return;
        }
        self.may = (self.may + (now - self.at).as_secs_f64() * speed).min(head) - secs;
        // From before the sleep, so that the next call counts the time slept.
        self.at = now;
        if self.may < 0.0 {
            std::thread::sleep(Duration::from_secs_f64(-self.may / speed));
        }
    }
}
