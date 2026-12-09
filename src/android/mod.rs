//! Android: the entry point, and what the app asks of Android through JNI (opening
//! links, the sign-in page, clearing the sign-in's cookies).
//!
//! The app is `libytm_rs.so`, loaded by `MainActivity` (a `NativeActivity`, see
//! android/java), which calls `android_main` on a thread of its own. Rust calls the
//! activity's own `ytm…` methods (a thread Rust started can't look up the app's classes
//! by name); the sign-in's answer is asked for the same way.

use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

pub mod hint;
pub mod media;

use android_activity::AndroidApp;
use jni::objects::{JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};

/// The activity the app runs in: the newest, if Android started it again in this process.
static APP: RwLock<Option<AndroidApp>> = RwLock::new(None);
/// The app runs (`android_main` hasn't returned).
static RUNNING: AtomicBool = AtomicBool::new(false);

/// The activity, for eframe's window.
pub fn app() -> Option<AndroidApp> {
    APP.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

#[unsafe(no_mangle)]
pub fn android_main(app: AndroidApp) {
    std::panic::set_hook(Box::new(|info| {
        log::error!("panic: {info}\n{}", std::backtrace::Backtrace::force_capture());
    }));
    // A second copy of the activity while the app runs (MainActivity closes it and brings
    // the first forward): the app isn't started twice in one process.
    if RUNNING.swap(true, Ordering::SeqCst) {
        log::warn!("a second copy of the app opened: the running one stays");
        return;
    }
    init(&app);
    *APP.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(app);
    if let Err(e) = crate::main() {
        log::error!("app ended with an error: {e}");
    }
    RUNNING.store(false, Ordering::SeqCst);
}

/// Where things go, set before anything reads them. Nothing else runs yet.
fn init(app: &AndroidApp) {
    let internal = app.internal_data_path().unwrap_or_else(|| PathBuf::from("/data/local/tmp"));
    let external = app.external_data_path();
    let cache = internal.parent().map(|p| p.join("cache")).unwrap_or_else(|| internal.join("cache"));
    let _ = std::fs::create_dir_all(&cache);
    let data = internal.join("ytm-rs");
    let _ = std::fs::create_dir_all(&data);
    // SAFETY: the process's only thread of ours; Android's own don't read these.
    unsafe {
        std::env::set_var("HOME", &internal);
        std::env::set_var("TMPDIR", &cache);
        std::env::set_var("YTM_DATA_DIR", &data);
        if let Some(ext) = &external {
            let music = ext.join("Music");
            let _ = std::fs::create_dir_all(&music);
            std::env::set_var("YTM_ANDROID_MUSIC_DIR", &music);
            // The log where a file manager or `adb pull` can reach it.
            std::env::set_var("YTM_LOG", ext.join("ytm-rs.log"));
        }
        if let Some(bundle) = ca_bundle(&cache) {
            std::env::set_var("SSL_CERT_FILE", bundle);
        }
    }
}

/// OpenSSL (built into the app) doesn't know Android's certificate store: its folder is
/// named by OpenSSL's old hash, which today's OpenSSL doesn't look up. One file with all
/// of them (the system's and any the user added) is read by name instead.
fn ca_bundle(cache: &Path) -> Option<PathBuf> {
    let mut pem = Vec::new();
    for dir in ["/system/etc/security/cacerts", "/apex/com.android.conscrypt/cacerts", "/data/misc/user/0/cacerts-added"] {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            if let Ok(bytes) = std::fs::read(entry.path()) {
                pem.extend_from_slice(&bytes);
                pem.push(b'\n');
            }
        }
    }
    if pem.is_empty() {
        return None;
    }
    let file = cache.join("cacert.pem");
    std::fs::write(&file, pem).ok()?;
    Some(file)
}

/// Run `f` with a JNI environment on this thread and the activity (`MainActivity`).
/// A Java exception comes back as an error that says what it was.
pub(crate) fn with_java<R>(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<R>) -> anyhow::Result<R> {
    // The activity itself: ndk-context's context is the Application, which has none of
    // MainActivity's methods (and can't open screens).
    let app = app().ok_or_else(|| anyhow::anyhow!("the app isn't up yet"))?;
    // SAFETY: the VM and the activity (a global reference) live as long as the process.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let mut env = vm.attach_current_thread()?;
    let res = f(&mut env, &activity);
    if env.exception_check().unwrap_or(false) {
        let thrown = env.exception_occurred().ok();
        let _ = env.exception_clear();
        let text = thrown
            .and_then(|t| env.call_method(&t, "toString", "()Ljava/lang/String;", &[]).ok())
            .and_then(|v| v.l().ok())
            .and_then(|s| env.get_string(&JString::from(s)).ok().map(String::from));
        if let Some(text) = text {
            log::warn!("java: {text}");
            anyhow::bail!("{text}");
        }
    }
    Ok(res?)
}

/// Open a link (or a file) with whatever handles it.
pub fn open_url(url: &str) -> std::io::Result<()> {
    with_java(|env, activity| {
        let url = env.new_string(url)?;
        env.call_method(activity, "ytmOpenUrl", "(Ljava/lang/String;)V", &[JValue::Object(&url)])?;
        Ok(())
    })
    .map_err(std::io::Error::other)
}

/// Hand a downloaded update's APK to the system's installer, which asks to install it
/// over this copy (the first time, after letting ytm-rs install apps).
pub fn install_apk(path: &std::path::Path) -> anyhow::Result<()> {
    with_java(|env, activity| {
        let path = env.new_string(path.to_string_lossy())?;
        env.call_method(activity, "ytmInstallApk", "(Ljava/lang/String;)V", &[JValue::Object(&path)])?;
        Ok(())
    })
}

/// Forget the sign-in page's cookies (signing out).
pub fn clear_web_cookies() {
    if let Err(e) = with_java(|env, activity| {
        env.call_method(activity, "ytmClearCookies", "()V", &[])?;
        Ok(())
    }) {
        log::warn!("couldn't clear the sign-in cookies: {e}");
    }
}

/// Open the sign-in page (`LoginActivity`) and wait until it's done. The answer is
/// asked for from the activity until there is one.
pub fn sign_in(site: crate::login::Site) -> crate::login::Outcome {
    use crate::login::Outcome;
    let google = matches!(site, crate::login::Site::Google);
    let started = with_java(|env, activity| {
        let start = env.new_string(site.start())?;
        let home = env.new_string(site.home())?;
        let cookie = env.new_string(site.session_cookie())?;
        env.call_method(
            activity,
            "ytmStartSignIn",
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)V",
            &[JValue::Object(&start), JValue::Object(&home), JValue::Object(&cookie), JValue::Bool(google.into())],
        )?;
        Ok(())
    });
    if let Err(e) = started {
        log::warn!("sign-in: couldn't open the page: {e:#}");
        return Outcome::Failed(format!("could not open the sign-in page: {e:#}"));
    }
    let outcome = loop {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let answer = with_java(|env, activity| {
            let value = env.call_method(activity, "ytmTakeSignInResult", "()Ljava/lang/String;", &[])?.l()?;
            if value.is_null() {
                return Ok(None);
            }
            let text: String = env.get_string(&JString::from(value))?.into();
            Ok(Some(text))
        });
        match answer {
            Ok(None) => continue,
            Ok(Some(text)) => {
                let (status, value) = text.split_once('\n').unwrap_or((text.as_str(), ""));
                break match status {
                    "0" => Outcome::Cookie(value.to_owned()),
                    "1" => Outcome::Cancelled,
                    _ => Outcome::Failed(value.to_owned()),
                };
            }
            Err(e) => break Outcome::Failed(format!("sign-in: {e:#}")),
        }
    };
    match &outcome {
        Outcome::Cookie(c) => log::info!("sign-in: signed in ({} cookies)", c.split(';').count()),
        Outcome::Cancelled => log::info!("sign-in: closed without signing in"),
        Outcome::Failed(e) => log::warn!("sign-in failed: {e}"),
    }
    outcome
}

/// Android's file picker, from a thread of the app's own (it waits for the answer): the
/// picked file, copied into the app's cache, or `None` when nothing was picked.
pub fn pick_file() -> Option<PathBuf> {
    if let Err(e) = with_java(|env, activity| env.call_method(activity, "ytmPickFile", "()V", &[]).map(|_| ())) {
        log::warn!("couldn't open the file picker: {e:#}");
        return None;
    }
    loop {
        std::thread::sleep(std::time::Duration::from_millis(200));
        let answer = with_java(|env, activity| {
            let value = env.call_method(activity, "ytmTakePickedFile", "()Ljava/lang/String;", &[])?.l()?;
            if value.is_null() {
                return Ok(None);
            }
            Ok(Some(String::from(env.get_string(&JString::from(value))?)))
        });
        match answer {
            Ok(None) => continue,
            Ok(Some(path)) => return (!path.is_empty()).then(|| PathBuf::from(path)),
            Err(e) => {
                log::warn!("file picker: {e:#}");
                return None;
            }
        }
    }
}

/// Stand-in for the desktop's file dialogs: a file is picked with Android's own picker;
/// a folder can't be (the download folder stays as it is).
pub mod rfd {
    use std::path::{Path, PathBuf};

    pub struct FileDialog;

    #[allow(dead_code)]
    impl FileDialog {
        pub fn new() -> Self {
            FileDialog
        }
        pub fn set_title(self, _title: impl Into<String>) -> Self {
            self
        }
        pub fn add_filter(self, _name: impl Into<String>, _extensions: &[impl ToString]) -> Self {
            self
        }
        pub fn set_directory(self, _dir: impl AsRef<Path>) -> Self {
            self
        }
        pub fn pick_file(self) -> Option<PathBuf> {
            super::pick_file()
        }
        /// One file: Android's picker is asked for a single one.
        pub fn pick_files(self) -> Option<Vec<PathBuf>> {
            super::pick_file().map(|f| vec![f])
        }
        pub fn pick_folder(self) -> Option<PathBuf> {
            None
        }
    }
}

/// The pages are laid out for a desktop window (760×480 points at least); a phone's
/// screen is narrower, so the whole interface is drawn smaller until it fits, down to
/// 60% (landscape fits best). Only when the screen's size changes (a turn), so Settings ›
/// Appearance › Zoom still sets it otherwise.
pub fn fit_zoom(ctx: &egui::Context) {
    static LAST: std::sync::Mutex<Option<egui::Vec2>> = std::sync::Mutex::new(None);
    let zoom = ctx.zoom_factor();
    let size = ctx.content_rect().size() * zoom;
    if size.x <= 0.0 || size.y <= 0.0 {
        return;
    }
    let mut last = LAST.lock().unwrap();
    if last.is_some_and(|l| (l - size).length() < 2.0) {
        return;
    }
    *last = Some(size);
    // A phone upright has its own layout (`ui::phone`), made for its width: full size.
    let want = if size.x < 600.0 && size.y > size.x { 1.0 } else { (size.x / 640.0).min(size.y / 440.0).clamp(0.6, 1.0) };
    if (want - zoom).abs() > 0.01 {
        ctx.set_zoom_factor(want);
    }
}

/// The mini player: a floating window over other apps (`FloatingPlayer`), or not. Its
/// first time, Android asks for "Display over other apps" first.
pub fn floating_player(on: bool) {
    if let Err(e) = with_java(|env, activity| {
        env.call_method(activity, "ytmFloatingPlayer", "(Z)V", &[JValue::Bool(on.into())])?;
        Ok(())
    }) {
        log::warn!("couldn't {} the floating player: {e:#}", if on { "open" } else { "close" });
    }
}

/// Whether the floating player's ♡ was pressed since last asked. Asked of the activity
/// every frame, a tenth of a second apart at most.
pub fn like_pressed() -> bool {
    use std::time::{Duration, Instant};
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if last.is_some_and(|t| t.elapsed() < Duration::from_millis(100)) {
        return false;
    }
    *last = Some(Instant::now());
    with_java(|env, activity| env.call_method(activity, "ytmTakeLike", "()Z", &[])?.z()).unwrap_or(false)
}

/// The floating player's heart: whether the song playing is liked. Sent when it changes.
pub fn show_liked(liked: bool) {
    static SENT: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);
    let mut sent = SENT.lock().unwrap();
    if *sent == Some(liked) {
        return;
    }
    if with_java(|env, activity| {
        env.call_method(activity, "ytmSetLiked", "(Z)V", &[JValue::Bool(liked.into())])?;
        Ok(())
    })
    .is_ok()
    {
        *sent = Some(liked);
    }
}

/// 0 not asked yet, 1 off (60 Hz), 2 on (the screen's fastest).
static HIGH_HZ: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Settings › Appearance › High refresh rate, as `MainActivity` keeps it.
pub fn high_refresh_rate() -> bool {
    use std::sync::atomic::Ordering;
    match HIGH_HZ.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let on = with_java(|env, activity| env.call_method(activity, "ytmHighRefreshRate", "()Z", &[])?.z()).unwrap_or(true);
            HIGH_HZ.store(if on { 2 } else { 1 }, Ordering::Relaxed);
            on
        }
    }
}

pub fn set_high_refresh_rate(on: bool) {
    HIGH_HZ.store(if on { 2 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
    if let Err(e) = with_java(|env, activity| {
        env.call_method(activity, "ytmSetHighRefreshRate", "(Z)V", &[JValue::Bool(on.into())])?;
        Ok(())
    }) {
        log::warn!("couldn't set the refresh rate: {e:#}");
    }
}

/// The part of the window the system bars (status bar, navigation bar, a camera cutout)
/// leave free: egui's whole area, so every page and panel stays inside it. (egui's
/// safe area isn't enough: the app's panels are laid out from the full window.) The bars'
/// size is asked of the activity twice a second; it changes on a turn, or when they
/// show or hide.
/// The whole window, in points, as last seen by `free_area`: backdrops paint all of it,
/// under the camera's cutout and the system bars too.
static WINDOW: std::sync::Mutex<Option<egui::Rect>> = std::sync::Mutex::new(None);

pub fn window_rect() -> Option<egui::Rect> {
    *WINDOW.lock().unwrap()
}

pub fn free_area(ctx: &egui::Context, window: egui::Rect) -> egui::Rect {
    use std::time::{Duration, Instant};
    *WINDOW.lock().unwrap() = Some(window);
    static LAST: std::sync::Mutex<Option<(Instant, [i32; 4])>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    let px = match *last {
        Some((at, px)) if at.elapsed() < Duration::from_millis(500) => px,
        _ => {
            let px = with_java(|env, activity| {
                let arr = jni::objects::JIntArray::from(env.call_method(activity, "ytmInsets", "()[I", &[])?.l()?);
                let mut px = [0i32; 4];
                env.get_int_array_region(&arr, 0, &mut px)?;
                Ok(px)
            })
            .unwrap_or_else(|e| {
                log::warn!("couldn't read the system bars' size: {e:#}");
                last.map_or([0; 4], |(_, px)| px)
            });
            *last = Some((Instant::now(), px));
            px
        }
    };
    let ppp = ctx.pixels_per_point();
    let [l, t, r, b] = px.map(|v| v.max(0) as f32 / ppp);
    let free = egui::Rect::from_min_max(window.min + egui::vec2(l, t), window.max - egui::vec2(r, b));
    if free.width() < 100.0 || free.height() < 100.0 { window } else { free }
}

/// Back with nowhere to go back to: the app goes to the background, as other apps do,
/// and keeps playing.
pub fn to_background() {
    if let Err(e) = with_java(|env, activity| {
        env.call_method(activity, "ytmToBackground", "()V", &[])?;
        Ok(())
    }) {
        log::warn!("couldn't move to the background: {e:#}");
    }
}

/// Settings › Mini player › Show when leaving the app, as `MainActivity` keeps it.
pub fn auto_floating() -> bool {
    static CACHED: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);
    let mut c = CACHED.lock().unwrap();
    if c.is_none() || AUTO_CHANGED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        *c = Some(with_java(|env, activity| env.call_method(activity, "ytmAutoFloating", "()Z", &[])?.z()).unwrap_or(false));
    }
    c.unwrap_or(false)
}

static AUTO_CHANGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_auto_floating(on: bool) {
    if let Err(e) = with_java(|env, activity| {
        env.call_method(activity, "ytmSetAutoFloating", "(Z)V", &[JValue::Bool(on.into())])?;
        Ok(())
    }) {
        log::warn!("couldn't save the mini player setting: {e:#}");
    }
    AUTO_CHANGED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The name people know this device by (Settings › About phone), else its model.
pub fn device_name() -> String {
    with_java(|env, activity| {
        let value = env.call_method(activity, "ytmDeviceName", "()Ljava/lang/String;", &[])?.l()?;
        Ok(String::from(env.get_string(&JString::from(value))?))
    })
    .unwrap_or_else(|e| {
        log::warn!("couldn't read the device's name: {e:#}");
        "Android".to_owned()
    })
}

/// Hear other devices on the Wi-Fi announce themselves (mDNS), or stop: Android drops
/// multicast for apps that don't ask for it.
pub fn multicast(on: bool) {
    if let Err(e) = with_java(|env, activity| {
        env.call_method(activity, "ytmMulticast", "(Z)V", &[JValue::Bool(on.into())])?;
        Ok(())
    }) {
        log::warn!("couldn't turn multicast {}: {e:#}", if on { "on" } else { "off" });
    }
}

/// Settings › App icon: the launcher shows icon `id` (one of `ids`).
pub fn set_app_icon(id: &str, ids: &[&str]) {
    if let Err(e) = with_java(|env, activity| {
        let id = env.new_string(id)?;
        let all = env.new_string(ids.join(","))?;
        env.call_method(activity, "ytmSetIcon", "(Ljava/lang/String;Ljava/lang/String;)V", &[JValue::Object(&id), JValue::Object(&all)])?;
        Ok(())
    }) {
        log::warn!("couldn't change the app icon: {e:#}");
    }
}

/// Settings › App icon › Your own picture: asks the launcher for a home-screen icon
/// showing `png` (square) that opens the app.
pub fn pin_icon(png: &[u8]) {
    if let Err(e) = with_java(|env, activity| {
        let bytes = env.byte_array_from_slice(png)?;
        env.call_method(activity, "ytmPinIcon", "([B)V", &[JValue::Object(&bytes)])?;
        Ok(())
    }) {
        log::warn!("couldn't add the home-screen icon: {e:#}");
    }
}

/// The rate Android's own mixer runs at: audio opened at it isn't resampled on the way.
/// Asked once the activity is up, then kept.
pub fn output_rate() -> Option<u32> {
    static RATE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    if let Some(r) = RATE.get() {
        return Some(*r).filter(|&r| r > 0);
    }
    let r = with_java(|env, activity| env.call_method(activity, "ytmOutputRate", "()I", &[])?.i()).ok()?;
    let r = *RATE.get_or_init(|| u32::try_from(r).unwrap_or(0));
    Some(r).filter(|&r| r > 0)
}

/// Whether the app runs on a TV (Android TV / Google TV): driven with a remote's D-pad,
/// no touchscreen. Asked once the activity is up, then kept.
pub fn is_tv() -> bool {
    static TV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if let Some(tv) = TV.get() {
        return *tv;
    }
    match with_java(|env, activity| env.call_method(activity, "ytmIsTv", "()Z", &[])?.z()) {
        Ok(tv) => *TV.get_or_init(|| tv),
        Err(_) => false,
    }
}

/// Settings › Mini player › Stop music when closed, as the floating player keeps it.
pub fn stop_on_close() -> bool {
    static CACHED: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);
    let mut c = CACHED.lock().unwrap();
    if c.is_none() || STOP_CHANGED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        *c = Some(with_java(|env, activity| env.call_method(activity, "ytmStopOnClose", "()Z", &[])?.z()).unwrap_or(true));
    }
    c.unwrap_or(true)
}

static STOP_CHANGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_stop_on_close(on: bool) {
    if let Err(e) = with_java(|env, activity| {
        env.call_method(activity, "ytmSetStopOnClose", "(Z)V", &[JValue::Bool(on.into())])?;
        Ok(())
    }) {
        log::warn!("couldn't save the mini player setting: {e:#}");
    }
    STOP_CHANGED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Settings › Appearance › Show status bar, as `MainActivity` keeps it (off: full screen).
pub fn status_bar_shown() -> bool {
    use std::sync::atomic::Ordering;
    match STATUS_BAR.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let on = with_java(|env, activity| env.call_method(activity, "ytmStatusBarShown", "()Z", &[])?.z()).unwrap_or(false);
            STATUS_BAR.store(if on { 2 } else { 1 }, Ordering::Relaxed);
            on
        }
    }
}

/// 0 not asked yet, 1 hidden, 2 shown.
static STATUS_BAR: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_status_bar_shown(on: bool) {
    STATUS_BAR.store(if on { 2 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
    if let Err(e) = with_java(|env, activity| {
        env.call_method(activity, "ytmSetStatusBarShown", "(Z)V", &[JValue::Bool(on.into())])?;
        Ok(())
    }) {
        log::warn!("couldn't set the status bar: {e:#}");
    }
}

/// The floating mini player's colour (its play button, heart, shuffle and repeat). Sent
/// when it changes.
pub fn show_mini_color(c: egui::Color32) {
    static SENT: std::sync::Mutex<Option<egui::Color32>> = std::sync::Mutex::new(None);
    let mut sent = SENT.lock().unwrap();
    if *sent == Some(c) {
        return;
    }
    let argb = i32::from_be_bytes([0xFF, c.r(), c.g(), c.b()]);
    if with_java(|env, activity| {
        env.call_method(activity, "ytmSetMiniColor", "(I)V", &[JValue::Int(argb)])?;
        Ok(())
    })
    .is_ok()
    {
        *sent = Some(c);
    }
}
