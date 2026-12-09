//! ytm-rs: frames start on the display's vsync, as Android's own views' do (Choreographer).
//!
//! Without it a frame starts as soon as the last one is handed over. Android queues a few
//! frames ahead, so two can be drawn a millisecond apart and then shown a whole refresh
//! apart: anything that moves by the clock (scrolling, its momentum, sliding sheets) moves
//! next to nothing in one frame and twice as far in the next. Started on vsync, each frame
//! is one refresh after the last, and moves by one refresh's worth.

use std::ffi::c_void;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

use android_activity::AndroidAppWaker;

#[repr(C)]
struct AChoreographer {
    _private: [u8; 0],
}

type FrameCallback = extern "C" fn(frame_time_nanos: std::ffi::c_long, data: *mut c_void);

#[link(name = "android")]
extern "C" {
    fn AChoreographer_getInstance() -> *mut AChoreographer;
    fn AChoreographer_postFrameCallback(c: *mut AChoreographer, cb: FrameCallback, data: *mut c_void);
}

/// What the callback reaches: when the vsync came (0 until it has), and the event loop to wake.
struct Shared {
    fired: AtomicI64,
    waker: AndroidAppWaker,
}

extern "C" fn on_vsync(frame_time_nanos: std::ffi::c_long, data: *mut c_void) {
    // SAFETY: `data` is the leaked `Shared` below, alive for the whole process.
    let s = unsafe { &*(data as *const Shared) };
    // On 32-bit Android (many TVs) `long` is 32 bits, too few for the time in ns: it wraps,
    // every vsync looked long past, and no frame ever started. There the time the callback
    // runs, just after the vsync, stands in for it.
    let at = if std::mem::size_of::<std::ffi::c_long>() < 8 {
        super::resample::now_ns()
    } else {
        frame_time_nanos as i64
    };
    s.fired.store(at.max(1), Ordering::Release);
    s.waker.wake();
}

/// Longest a frame waits for a vsync that doesn't come (the display off, say) before it
/// goes out anyway.
const GIVE_UP: Duration = Duration::from_millis(50);

/// How old (ns) a vsync that came while the last frame was still being drawn may be for
/// the next frame to start at once as its frame, instead of waiting a whole refresh for the
/// one after. Past this nothing was waiting on it, and the next one is waited for.
const FRESH: i64 = 20_000_000;

/// The vsync (ns, `CLOCK_MONOTONIC`) the frame being drawn started on, for the app's clock
/// (see `frame_vsync_age`).
static FRAME_VSYNC: AtomicI64 = AtomicI64::new(0);

/// The frame about to be drawn is the one of the vsync at `ns`.
pub fn set_frame_vsync(ns: i64) {
    FRAME_VSYNC.store(ns, Ordering::Release);
}

/// ytm-rs: how long ago the vsync came that the frame being drawn started on, so the app
/// can move things by that vsync's time rather than by when its code got to run, as
/// Android's own views do (`Choreographer`'s frame time). `None` before the first frame,
/// or when it is too old to be this frame's.
pub fn frame_vsync_age() -> Option<Duration> {
    let at = FRAME_VSYNC.load(Ordering::Acquire);
    if at == 0 {
        return None;
    }
    let age = super::resample::now_ns() - at;
    (0..GIVE_UP.as_nanos() as i64).contains(&age).then(|| Duration::from_nanos(age as u64))
}

pub struct Vsync {
    shared: &'static Shared,
    choreographer: *mut AChoreographer,
    /// When the callback waited on was asked for.
    posted: Option<Instant>,
}

impl Vsync {
    pub fn new(waker: AndroidAppWaker) -> Self {
        let shared = Box::leak(Box::new(Shared { fired: AtomicI64::new(0), waker }));
        Self { shared, choreographer: std::ptr::null_mut(), posted: None }
    }

    /// Whether a frame wanted now may start: `Some(the vsync's time, ns)` once one has come
    /// since it was asked for (or waiting gave up, with now's time); `None` while it's
    /// still to come, the callback asked for.
    pub fn ready(&mut self) -> Option<i64> {
        let fired = self.shared.fired.swap(0, Ordering::AcqRel);
        if fired != 0 {
            self.posted = None;
            // ytm-rs: a vsync that came while the last frame was still being drawn (see
            // `arm`): this frame starts now, a little late, as that vsync's frame, rather
            // than skipping a whole refresh to wait for the next one.
            if super::resample::now_ns() - fired < FRESH {
                return Some(fired);
            }
        }
        match self.posted {
            Some(at) if at.elapsed() > GIVE_UP => {
                // Asked again next time: the one outstanding may never come.
                self.posted = None;
                Some(super::resample::now_ns())
            },
            Some(_) => None,
            None => {
                if self.post() {
                    None
                } else {
                    Some(super::resample::now_ns())
                }
            },
        }
    }

    /// ytm-rs: asks for the next vsync as soon as a frame has gone out, as Android's own
    /// views do, so that one comes for the next frame however long this one takes to draw.
    /// (Asked only once the next frame is wanted, a frame a little over the refresh made
    /// the next wait for the vsync after: every other refresh lost at 120 Hz.)
    pub fn arm(&mut self) {
        if self.posted.is_none() && self.shared.fired.load(Ordering::Acquire) == 0 {
            self.post();
        }
    }

    /// Asks the choreographer for the next vsync; `false` when there is none to ask.
    fn post(&mut self) -> bool {
        if self.choreographer.is_null() {
            // SAFETY: on the app's thread, which has a looper.
            self.choreographer = unsafe { AChoreographer_getInstance() };
        }
        if self.choreographer.is_null() {
            return false;
        }
        // SAFETY: a live choreographer; the data outlives every callback.
        unsafe {
            AChoreographer_postFrameCallback(self.choreographer, on_vsync, self.shared as *const Shared as *mut c_void)
        };
        self.posted = Some(Instant::now());
        true
    }

    /// Waiting on a vsync: the event loop sleeps until it comes (it wakes the loop), at
    /// most until waiting would give up.
    pub fn waiting(&self) -> Option<Duration> {
        // ytm-rs: one that already came (asked for by `arm`) needs no waiting.
        if self.shared.fired.load(Ordering::Acquire) != 0 {
            return Some(Duration::ZERO);
        }
        self.posted.map(|at| GIVE_UP.saturating_sub(at.elapsed()))
    }
}
