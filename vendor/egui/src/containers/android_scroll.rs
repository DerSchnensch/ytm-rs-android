//! ytm-rs: touch scrolling the way Android's own lists do it.
//!
//! Two pieces, both ported from AOSP rather than approximated:
//!
//! * [`pointer_velocity`]: the release speed of a swipe, as `VelocityTracker`'s default
//!   strategy (`LSQ2`) works it out: a least-squares quadratic through the last 100 ms of
//!   the finger's positions, its slope at the newest one. A finger that rested 40 ms or
//!   more before letting go has no speed (`ASSUME_POINTER_STOPPED_TIME`).
//! * [`Fling`]: the glide after it, as `OverScroller` (`SplineOverScroller`) runs it: its
//!   distance and duration follow from the release speed, and its position is read off a
//!   fixed curve at the time since release. Being a function of time, not a sum of steps,
//!   a frame that comes late shows the page where it belongs at that moment, and an uneven
//!   frame rate can't speed it up or slow it down.
//!
//! Units: ui points are taken for Android's dp (160 per inch), times in seconds.
//! The math is plain so it is tested on every platform; only Android uses it.

use emath::{Pos2, Vec2};

/// `ViewConfiguration.MINIMUM_FLING_VELOCITY`, dp/s: slower than this, a swipe doesn't glide.
pub const MIN_FLING_VELOCITY: f32 = 50.0;

/// `ViewConfiguration.MAXIMUM_FLING_VELOCITY`, dp/s: the fastest a glide starts.
pub const MAX_FLING_VELOCITY: f32 = 8000.0;

/// `VelocityTracker`'s horizon: only positions this recent (s) before the newest count.
const HORIZON: f64 = 0.100;

/// `VelocityTracker`'s `HISTORY_SIZE`: at most this many positions.
pub const HISTORY: usize = 20;

/// `VelocityTracker`'s `ASSUME_POINTER_STOPPED_TIME` (s): a gap this long means the finger
/// stopped, and what came before it no longer counts.
pub const STOPPED: f64 = 0.040;

/// Adds a finger position at `time` to `samples`, as `VelocityTracker.addMovement` does:
/// after a gap of [`STOPPED`] the older ones are dropped, and only [`HISTORY`] are kept.
pub fn push_sample(samples: &mut Vec<(f64, Pos2)>, time: f64, pos: Pos2) {
    if let Some(&(last, last_pos)) = samples.last() {
        if time <= last {
            // A second look in the same frame: keep the newer position.
            if time == last && pos != last_pos {
                samples.pop();
            } else {
                return;
            }
        } else if time - last >= STOPPED {
            samples.clear();
        }
    }
    samples.push((time, pos));
    if samples.len() > HISTORY {
        samples.remove(0);
    }
}

/// The finger's speed (points/s) at `now`, from `samples` (oldest first), as
/// `VelocityTracker` computes it. Zero once the newest sample is [`STOPPED`] old.
pub fn pointer_velocity(samples: &[(f64, Pos2)], now: f64) -> Vec2 {
    let Some(&(newest, _)) = samples.last() else {
        return Vec2::ZERO;
    };
    if now - newest >= STOPPED {
        return Vec2::ZERO;
    }
    let recent: Vec<(f64, Pos2)> = samples
        .iter()
        .copied()
        .filter(|&(t, _)| newest - t <= HORIZON)
        .collect();
    let times: Vec<f64> = recent.iter().map(|&(t, _)| t - newest).collect();
    let xs: Vec<f64> = recent.iter().map(|&(_, p)| p.x as f64).collect();
    let ys: Vec<f64> = recent.iter().map(|&(_, p)| p.y as f64).collect();
    Vec2::new(slope(&times, &xs) as f32, slope(&times, &ys) as f32)
}

/// The slope at `t = 0` of the least-squares polynomial through `(t, x)`: quadratic with
/// three points or more (`LSQ2`), else a line, as `VelocityTracker` falls back.
fn slope(t: &[f64], x: &[f64]) -> f64 {
    let n = t.len();
    if n < 2 {
        return 0.0;
    }
    let sum = |f: &dyn Fn(usize) -> f64| (0..n).map(f).sum::<f64>();
    let (s0, s1, s2) = (n as f64, sum(&|i| t[i]), sum(&|i| t[i] * t[i]));
    let (sx, stx) = (sum(&|i| x[i]), sum(&|i| t[i] * x[i]));
    if n == 2 {
        let den = s0 * s2 - s1 * s1;
        return if den.abs() < 1e-18 { 0.0 } else { (s0 * stx - s1 * sx) / den };
    }
    let (s3, s4, st2x) = (sum(&|i| t[i].powi(3)), sum(&|i| t[i].powi(4)), sum(&|i| t[i] * t[i] * x[i]));
    // Normal equations for x = b0 + b1·t + b2·t²; b1 by Cramer's rule.
    let det3 = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let a = [[s0, s1, s2], [s1, s2, s3], [s2, s3, s4]];
    let den = det3(a);
    if den.abs() < 1e-24 {
        // The times are too close together for a curve: fall back to a line.
        let den = s0 * s2 - s1 * s1;
        return if den.abs() < 1e-18 { 0.0 } else { (s0 * stx - s1 * sx) / den };
    }
    let b = [sx, stx, st2x];
    det3([[a[0][0], b[0], a[0][2]], [a[1][0], b[1], a[1][2]], [a[2][0], b[2], a[2][2]]]) / den
}

// --- OverScroller ------------------------------------------------------------------------

/// `SplineOverScroller.DECELERATION_RATE`.
const DECELERATION_RATE: f64 = 2.358_201_815_928_673_5; // ln(0.78) / ln(0.9)
const INFLEXION: f64 = 0.35;
const START_TENSION: f64 = 0.5;
const END_TENSION: f64 = 1.0;
const P1: f64 = START_TENSION * INFLEXION;
const P2: f64 = 1.0 - END_TENSION * (1.0 - INFLEXION);
const NB_SAMPLES: usize = 100;
/// `ViewConfiguration.getScrollFriction()`.
const FRICTION: f64 = 0.015;
/// `SplineOverScroller.mPhysicalCoeff` at 160 dpi: gravity (m/s²) · inches per meter · dpi ·
/// friction factor, so distances come out in dp.
const PHYSICAL_COEFF: f64 = 9.80665 * 39.37 * 160.0 * 0.84;

/// `SplineOverScroller.SPLINE_POSITION`: the distance covered (0–1) at each hundredth of
/// the duration.
fn spline_position() -> &'static [f64; NB_SAMPLES + 1] {
    static TABLE: std::sync::OnceLock<[f64; NB_SAMPLES + 1]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut pos = [1.0; NB_SAMPLES + 1];
        let mut x_min = 0.0;
        for (i, p) in pos.iter_mut().take(NB_SAMPLES).enumerate() {
            let alpha = i as f64 / NB_SAMPLES as f64;
            let mut x_max = 1.0;
            let (mut x, mut coef);
            loop {
                x = x_min + (x_max - x_min) / 2.0;
                coef = 3.0 * x * (1.0 - x);
                let tx = coef * ((1.0 - x) * P1 + x * P2) + x * x * x;
                if (tx - alpha).abs() < 1e-5 {
                    break;
                }
                if tx > alpha {
                    x_max = x;
                } else {
                    x_min = x;
                }
            }
            *p = coef * ((1.0 - x) * START_TENSION + x) + x * x * x;
        }
        pos
    })
}

fn spline_deceleration(velocity: f64) -> f64 {
    (INFLEXION * velocity.abs() / (FRICTION * PHYSICAL_COEFF)).ln()
}

/// A glide along one axis, from a release.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fling {
    start_time: f64,
    start_offset: f32,
    /// Signed: how far it goes in all, in the offset's direction.
    distance: f64,
    /// Seconds.
    duration: f64,
}

impl Fling {
    /// A glide for `velocity` (offset points/s) from `offset` at `time`, or `None` when the
    /// swipe is too slow to glide. The speed is capped as Android caps it.
    pub fn new(time: f64, offset: f32, velocity: f32) -> Option<Self> {
        if !velocity.is_finite() || velocity.abs() < MIN_FLING_VELOCITY {
            return None;
        }
        let v = velocity.clamp(-MAX_FLING_VELOCITY, MAX_FLING_VELOCITY) as f64;
        let l = spline_deceleration(v);
        let duration = (l / (DECELERATION_RATE - 1.0)).exp();
        let distance = FRICTION * PHYSICAL_COEFF * (DECELERATION_RATE / (DECELERATION_RATE - 1.0) * l).exp();
        // OverScroller works in whole milliseconds and pixels; a glide under one of either
        // is none.
        (duration >= 0.001 && distance >= 0.5).then_some(Self {
            start_time: time,
            start_offset: offset,
            distance: distance.copysign(v),
            duration,
        })
    }

    /// Where the glide is at `time`: the offset, its speed (points/s), and whether it is over.
    pub fn at(&self, time: f64) -> (f32, f32, bool) {
        let t = ((time - self.start_time) / self.duration).max(0.0);
        let table = spline_position();
        let index = (NB_SAMPLES as f64 * t) as usize;
        let (distance_coef, velocity_coef) = if index < NB_SAMPLES {
            let t_inf = index as f64 / NB_SAMPLES as f64;
            let t_sup = (index + 1) as f64 / NB_SAMPLES as f64;
            let (d_inf, d_sup) = (table[index], table[index + 1]);
            let velocity_coef = (d_sup - d_inf) / (t_sup - t_inf);
            (d_inf + (t - t_inf) * velocity_coef, velocity_coef)
        } else {
            (1.0, 0.0)
        };
        let offset = self.start_offset as f64 + distance_coef * self.distance;
        let velocity = velocity_coef * self.distance / self.duration;
        (offset as f32, velocity as f32, index >= NB_SAMPLES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spline_runs_from_zero_to_one_and_never_back() {
        let t = spline_position();
        // AOSP bisects to 1e-5, so its first entry is a few 1e-5, not exactly 0.
        assert!(t[0].abs() < 1e-4, "{}", t[0]);
        assert_eq!(t[NB_SAMPLES], 1.0);
        assert!(t.windows(2).all(|w| w[1] >= w[0]));
    }

    #[test]
    fn a_fling_matches_overscrollers_distance_and_duration() {
        // OverScroller at 160 dpi, 1000 dp/s: ln(0.35·1000 / (0.015·51890.2)) = -0.7992,
        // so exp(-0.7992 / 1.3582) = 555 ms and 778.35·exp(1.7363·-0.7992) = 194.3 dp.
        let f = Fling::new(0.0, 0.0, 1000.0).unwrap();
        assert!((f.duration - 0.555).abs() < 0.002, "{}", f.duration);
        assert!((f.distance - 194.3).abs() < 0.5, "{}", f.distance);
        // And it starts at the speed it was given, give or take the curve's first step.
        let (_, v, _) = f.at(0.0);
        assert!((v - 1000.0).abs() < 60.0, "{v}");
    }

    #[test]
    fn a_fling_only_slows_down_and_ends_where_it_said() {
        let f = Fling::new(10.0, 100.0, -3000.0).unwrap();
        let mut last_speed = f32::INFINITY;
        let mut last_offset = 100.0;
        for i in 0..=400 {
            let (offset, v, _) = f.at(10.0 + i as f64 * f.duration / 400.0);
            assert!(v.abs() <= last_speed + 1e-3, "sped up at step {i}");
            assert!(offset <= last_offset + 1e-3, "went back at step {i}");
            last_speed = v.abs();
            last_offset = offset;
        }
        let (end, v, done) = f.at(10.0 + f.duration + 0.01);
        assert!(done);
        assert_eq!(v, 0.0);
        assert!((end as f64 - (100.0 + f.distance)).abs() < 1e-3);
    }

    #[test]
    fn uneven_frames_see_the_same_glide() {
        // Frames alternating between one and two 120 Hz refreshes show the page exactly
        // where a steady frame rate would: position is a function of time alone.
        let f = Fling::new(0.0, 0.0, 2000.0).unwrap();
        let steady = f.at(0.25).0;
        let mut t = 0.0;
        let mut uneven = 0.0;
        for i in 0.. {
            t += if i % 2 == 0 { 1.0 / 120.0 } else { 2.0 / 120.0 };
            if t >= 0.25 {
                uneven = f.at(0.25).0;
                break;
            }
            let _ = f.at(t);
        }
        assert_eq!(steady, uneven);
    }

    #[test]
    fn slow_swipes_dont_glide() {
        assert!(Fling::new(0.0, 0.0, 20.0).is_none());
        assert!(Fling::new(0.0, 0.0, f32::NAN).is_none());
    }

    #[test]
    fn a_steady_swipe_has_its_speed() {
        let mut s = Vec::new();
        for i in 0..12 {
            let t = i as f64 / 120.0;
            push_sample(&mut s, t, Pos2::new(0.0, 500.0 - 1200.0 * t as f32));
        }
        let v = pointer_velocity(&s, 11.0 / 120.0);
        assert!((v.y + 1200.0).abs() < 1.0, "{v:?}");
        assert!(v.x.abs() < 1e-3);
    }

    #[test]
    fn a_speeding_swipe_reads_its_speed_at_the_end_not_its_average() {
        // y = -a·t²: speed at the newest sample is -2a·t_end, above the average.
        let mut s = Vec::new();
        let a = 20_000.0;
        for i in 0..12 {
            let t = i as f64 / 120.0;
            push_sample(&mut s, t, Pos2::new(0.0, -(a * t * t) as f32));
        }
        let t_end = 11.0 / 120.0;
        let v = pointer_velocity(&s, t_end);
        assert!((v.y as f64 + 2.0 * a * t_end).abs() < 5.0, "{v:?}");
    }

    #[test]
    fn a_finger_that_rested_before_lifting_has_no_speed() {
        let mut s = Vec::new();
        for i in 0..6 {
            push_sample(&mut s, i as f64 / 120.0, Pos2::new(0.0, i as f32 * 10.0));
        }
        assert_eq!(pointer_velocity(&s, 5.0 / 120.0 + 0.05), Vec2::ZERO);
    }

    #[test]
    fn a_pause_mid_swipe_forgets_what_came_before() {
        let mut s = Vec::new();
        push_sample(&mut s, 0.0, Pos2::ZERO);
        push_sample(&mut s, 0.01, Pos2::new(0.0, 50.0));
        push_sample(&mut s, 0.2, Pos2::new(0.0, 50.0));
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn history_keeps_the_newest_twenty() {
        let mut s = Vec::new();
        for i in 0..30 {
            push_sample(&mut s, i as f64 / 1000.0, Pos2::new(0.0, i as f32));
        }
        assert_eq!(s.len(), HISTORY);
        assert_eq!(s[0].1.y, 10.0);
    }
}
