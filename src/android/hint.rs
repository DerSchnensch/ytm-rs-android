//! Android's performance hints (Android 13 and up), as games use them to hold 120 Hz.
//!
//! Each frame, the app tells Android how long its work took against the time one refresh
//! allows. Android then keeps the CPU at the speed a frame needs. Without it, Android raises
//! the speed only while a finger is on the screen, and lets it fall once the finger lifts:
//! right when a fling starts gliding, so the glide's frames come late and drop to 60 Hz.
//!
//! Looked up in `libandroid.so` while running, so older Androids (the app runs from 8.0)
//! just go without.

use std::ffi::c_void;
use std::sync::Mutex;
use std::time::{Duration, Instant};

type GetManager = unsafe extern "C" fn() -> *mut c_void;
type CreateSession = unsafe extern "C" fn(*mut c_void, *const i32, usize, i64) -> *mut c_void;
type SetTarget = unsafe extern "C" fn(*mut c_void, i64) -> i32;
type Report = unsafe extern "C" fn(*mut c_void, i64) -> i32;

struct Session {
    ptr: *mut c_void,
    set_target: SetTarget,
    report: Report,
    /// One refresh, in nanoseconds.
    target: i64,
    /// When the refresh rate was last asked for.
    checked: Instant,
}

// SAFETY: a session is only used under `STATE`'s lock; Android's calls on it are thread-safe.
unsafe impl Send for Session {}

enum State {
    Untried,
    Unavailable,
    On(Session),
}

static STATE: Mutex<State> = Mutex::new(State::Untried);

/// Whether Android is taking the hints (for the frame meter).
pub fn active() -> bool {
    matches!(*STATE.lock().unwrap(), State::On(_))
}

/// After each frame, on the thread that draws: how long its work took the CPU (swapping
/// the frame to the screen not counted), as eframe's `cpu_usage` gives it.
pub fn frame(work_secs: Option<f32>) {
    let Some(work) = work_secs.filter(|w| w.is_finite() && *w > 0.0) else { return };
    let mut state = STATE.lock().unwrap();
    if matches!(*state, State::Untried) {
        *state = start().map_or(State::Unavailable, State::On);
    }
    let State::On(s) = &mut *state else { return };
    // The refresh rate changes with Settings › High refresh rate, and when Android picks a
    // mode of its own (battery saver).
    if s.checked.elapsed() >= Duration::from_secs(1) {
        s.checked = Instant::now();
        let target = refresh_period();
        if target != s.target {
            // SAFETY: a live session, and the function `start` looked up for it.
            unsafe { (s.set_target)(s.ptr, target) };
            s.target = target;
        }
    }
    // SAFETY: as above.
    unsafe { (s.report)(s.ptr, (f64::from(work) * 1e9) as i64) };
}

fn start() -> Option<Session> {
    // SAFETY: libandroid.so is always loaded in an app; the names and signatures are the
    // NDK's (android/performance_hint.h, API 33).
    unsafe {
        let lib = libc::dlopen(c"libandroid.so".as_ptr(), libc::RTLD_NOW | libc::RTLD_NOLOAD);
        let lib = if lib.is_null() { libc::dlopen(c"libandroid.so".as_ptr(), libc::RTLD_NOW) } else { lib };
        if lib.is_null() {
            return None;
        }
        let sym = |name: &std::ffi::CStr| {
            let p = libc::dlsym(lib, name.as_ptr());
            (!p.is_null()).then_some(p)
        };
        let get_manager: GetManager = std::mem::transmute(sym(c"APerformanceHint_getManager")?);
        let create: CreateSession = std::mem::transmute(sym(c"APerformanceHint_createSession")?);
        let set_target: SetTarget = std::mem::transmute(sym(c"APerformanceHint_updateTargetWorkDuration")?);
        let report: Report = std::mem::transmute(sym(c"APerformanceHint_reportActualWorkDuration")?);
        let manager = get_manager();
        if manager.is_null() {
            return None;
        }
        let target = refresh_period();
        let tid = libc::gettid();
        let ptr = create(manager, &tid, 1, target);
        if ptr.is_null() {
            log::info!("performance hints: not supported on this device");
            return None;
        }
        log::info!("performance hints: on, {:.2} ms a frame", target as f64 / 1e6);
        Some(Session { ptr, set_target, report, target, checked: Instant::now() })
    }
}

/// One refresh of the screen the app is on, in nanoseconds (60 Hz if it can't be asked).
fn refresh_period() -> i64 {
    let hz = super::with_java(|env, activity| {
        let wm = env.call_method(activity, "getWindowManager", "()Landroid/view/WindowManager;", &[])?.l()?;
        let display = env.call_method(&wm, "getDefaultDisplay", "()Landroid/view/Display;", &[])?.l()?;
        env.call_method(&display, "getRefreshRate", "()F", &[])?.f()
    })
    .unwrap_or(60.0);
    let hz = if (24.0..=480.0).contains(&hz) { hz } else { 60.0 };
    (1e9 / f64::from(hz)) as i64
}
