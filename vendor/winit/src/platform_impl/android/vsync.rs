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
    s.fired.store((frame_time_nanos as i64).max(1), Ordering::Release);
    s.waker.wake();
}

/// Longest a frame waits for a vsync that doesn't come (the display off, say) before it
/// goes out anyway.
const GIVE_UP: Duration = Duration::from_millis(50);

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
        if fired != 0 && self.posted.is_some() {
            self.posted = None;
            return Some(fired);
        }
        match self.posted {
            Some(at) if at.elapsed() > GIVE_UP => {
                // Asked again next time: the one outstanding may never come.
                self.posted = None;
                Some(super::resample::now_ns())
            },
            Some(_) => None,
            None => {
                if self.choreographer.is_null() {
                    // SAFETY: on the app's thread, which has a looper.
                    self.choreographer = unsafe { AChoreographer_getInstance() };
                }
                if self.choreographer.is_null() {
                    return Some(super::resample::now_ns());
                }
                // SAFETY: a live choreographer; the data outlives every callback.
                unsafe {
                    AChoreographer_postFrameCallback(self.choreographer, on_vsync, self.shared as *const Shared as *mut c_void)
                };
                self.posted = Some(Instant::now());
                None
            },
        }
    }

    /// Waiting on a vsync: the event loop sleeps until it comes (it wakes the loop), at
    /// most until waiting would give up.
    pub fn waiting(&self) -> Option<Duration> {
        self.posted.map(|at| GIVE_UP.saturating_sub(at.elapsed()))
    }
}
