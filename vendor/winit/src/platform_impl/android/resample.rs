//! ytm-rs: touch resampling, as Android's own views have it (`InputConsumer`'s).
//!
//! A touch screen samples the finger at its own rate (often 240 Hz), the display shows
//! frames at another (60–144 Hz), and the samples a frame gets are as old as they happen
//! to be: content dragged under the finger moves on unevenly and looks jagged, at any
//! frame rate. So where the finger is goes out as where it was a fixed 5 ms before now
//! (just before each frame), found between the samples (Android hands over the ones
//! between events too), or a little ahead of the last one. Each frame's move is then even.

use std::collections::VecDeque;

/// How far behind now the position is taken: Android's `RESAMPLE_LATENCY`.
const LATENCY_NS: i64 = 5_000_000;
/// The furthest ahead of the last sample it's guessed: Android's `RESAMPLE_MAX_PREDICTION`.
const MAX_PREDICTION_NS: i64 = 8_000_000;
/// Samples closer than this aren't told apart: Android's `RESAMPLE_MIN_DELTA`.
const MIN_DELTA_NS: i64 = 2_000_000;
/// Samples further apart than this say nothing of the speed: Android's `RESAMPLE_MAX_DELTA`.
const MAX_DELTA_NS: i64 = 20_000_000;
/// How many samples a finger keeps.
const KEEP: usize = 8;

/// `System.nanoTime()`'s clock, which touch events are stamped with.
pub fn now_ns() -> i64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: a valid timespec to fill.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as i64 * 1_000_000_000 + ts.tv_nsec as i64
}

#[derive(Default)]
pub struct Finger {
    /// (time ns, x, y), oldest first.
    samples: VecDeque<(i64, f32, f32)>,
    /// The position last sent.
    pub sent: (f32, f32),
}

impl Finger {
    pub fn push(&mut self, t: i64, x: f32, y: f32) {
        if self.samples.back().is_some_and(|&(last, ..)| t <= last) {
            return;
        }
        self.samples.push_back((t, x, y));
        while self.samples.len() > KEEP {
            self.samples.pop_front();
        }
    }

    /// Where the finger was at `now - LATENCY` (or the last sample, if that's all there is).
    pub fn at(&self, now: i64) -> Option<(f32, f32)> {
        let target = now - LATENCY_NS;
        let n = self.samples.len();
        let &(t1, x1, y1) = self.samples.back()?;
        if n == 1 {
            return Some((x1, y1));
        }
        let lerp = |(ta, xa, ya): (i64, f32, f32), (tb, xb, yb): (i64, f32, f32), t: i64| {
            let a = (t - ta) as f32 / (tb - ta) as f32;
            (xa + (xb - xa) * a, ya + (yb - ya) * a)
        };
        if target <= t1 {
            // Between two samples.
            for i in (1..n).rev() {
                let (a, b) = (self.samples[i - 1], self.samples[i]);
                if target >= a.0 {
                    if b.0 - a.0 < MIN_DELTA_NS {
                        return Some((b.1, b.2));
                    }
                    return Some(lerp(a, b, target));
                }
            }
            let &(_, x0, y0) = self.samples.front()?;
            return Some((x0, y0));
        }
        // After the last: a little further along the way it was going.
        let prev = self.samples[n - 2];
        let dt = t1 - prev.0;
        if !(MIN_DELTA_NS..=MAX_DELTA_NS).contains(&dt) {
            return Some((x1, y1));
        }
        let t = target.min(t1 + (dt / 2).min(MAX_PREDICTION_NS));
        Some(lerp(prev, (t1, x1, y1), t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evens_out_uneven_samples() {
        let mut f = Finger::default();
        // 240 Hz samples of a finger moving 1 px per ms.
        for i in 0..8 {
            let t = i * 4_166_667;
            f.push(t, (t / 1_000_000) as f32, 0.0);
        }
        // 5 ms back from now lands between samples, at the finger's place then.
        let now = 7 * 4_166_667 + 2_000_000;
        let (x, _) = f.at(now).unwrap();
        assert!((x - (now - LATENCY_NS) as f32 / 1e6).abs() < 1.0, "{x}");
    }
}
