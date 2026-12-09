//! Settings kept in step across your devices through your account (see
//! `crate::settings_sync`): what's changed here goes up, what's changed elsewhere comes
//! down and takes effect at once.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};

use super::{AccentSource, App, CROSSFADE_MAX, START_PAGES, VIDEO_QUALITIES, dev_var, lyric_prefs, parse_gains, ratings, shell, start_choice};
use crate::settings_sync::{self, Stamped};
use crate::theme;

/// After a round that failed (offline, say), it's tried once more this much later.
const RETRY: Duration = Duration::from_secs(60);

type Round = anyhow::Result<(String, Stamped)>;

pub struct Session {
    /// Each setting as last known here, and when it changed.
    state: Stamped,
    /// The settings playlist, once found.
    playlist: Option<String>,
    /// The account's settings were asked for since the app opened.
    opened: bool,
    /// A change here waits to go up, after the round under way.
    pending: bool,
    busy: bool,
    retry_at: Option<Instant>,
    tx: Sender<Round>,
    rx: Receiver<Round>,
}

impl Session {
    pub fn load(get: &dyn Fn(&str) -> Option<String>) -> Self {
        let (tx, rx) = unbounded();
        Self {
            state: get("settings_sync").and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default(),
            playlist: get("settings_sync_id").filter(|id| !id.is_empty()),
            opened: false,
            pending: false,
            busy: false,
            retry_at: None,
            tx,
            rx,
        }
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        storage.set_string("settings_sync", serde_json::to_string(&self.state).unwrap_or_default());
        storage.set_string("settings_sync_id", self.playlist.clone().unwrap_or_default());
    }
}

/// Settings as they're saved, gathered instead of written.
#[derive(Default)]
struct Gather(BTreeMap<String, String>);

impl eframe::Storage for Gather {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }
    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.to_owned(), value);
    }
    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }
    fn flush(&mut self) {}
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Every frame while signed in, and nothing more than a look at a channel most of the
/// time: the account's settings are asked for once, as the app opens (again a minute
/// later if that failed), and changes made here go up as the app saves its settings.
pub fn tick(app: &mut App) {
    if !app.logged_in || std::env::var_os("YTM_SMOKE").is_some() {
        return;
    }
    while let Ok(r) = app.settings_sync.rx.try_recv() {
        app.settings_sync.busy = false;
        match r {
            Ok((id, account)) => take(app, id, account),
            Err(e) => {
                log::info!("settings sync: {e:#}");
                app.settings_sync.retry_at = Some(Instant::now() + RETRY);
            }
        }
    }
    let s = &app.settings_sync;
    if s.busy {
        return;
    }
    let retry = s.retry_at.is_some_and(|t| Instant::now() >= t);
    if !s.opened || retry || s.pending {
        note(app);
        start(app);
    }
}

/// The app saves its settings (every 30 s while open, and as it goes to the background
/// or closes): what changed here since goes up.
pub fn saved(app: &mut App) {
    if !app.logged_in || !app.settings_sync.opened || std::env::var_os("YTM_SMOKE").is_some() {
        return;
    }
    if note(app) {
        if app.settings_sync.busy {
            app.settings_sync.pending = true;
        } else {
            start(app);
        }
    }
}

/// Notes what changed here since last looked: true when something did.
fn note(app: &mut App) -> bool {
    let here = app.synced_settings();
    let s = &mut app.settings_sync;
    let mut changed = false;
    for (k, v) in here {
        match s.state.get(&k) {
            Some((old, _)) if *old == v => {}
            // Changed here: it's newer than anything elsewhere.
            Some(_) => {
                s.state.insert(k, (v, now_ms()));
                changed = true;
            }
            // Not synced before: the account's, if it has one, goes over it.
            None => {
                s.state.insert(k, (v, 0));
            }
        }
    }
    changed
}

/// One round with the account, in the background.
fn start(app: &mut App) {
    let s = &mut app.settings_sync;
    s.busy = true;
    s.opened = true;
    s.pending = false;
    s.retry_at = None;
    let (api, tx, known, here) = (app.backend.api(), s.tx.clone(), s.playlist.clone(), s.state.clone());
    let wake = app.backend.clone();
    app.backend.spawn(async move {
        let _ = tx.send(settings_sync::round(&api, known, here).await);
        wake.wake();
    });
}

/// What the account holds now: settings changed elsewhere since take effect here.
/// One changed here meanwhile stays, and goes up next time.
fn take(app: &mut App, id: String, account: Stamped) {
    app.settings_sync.playlist = Some(id);
    let mut here = app.synced_settings();
    let mut changed = BTreeSet::new();
    for (k, (v, at)) in account {
        let state = &mut app.settings_sync.state;
        if state.get(&k).is_some_and(|(_, mine)| *mine > at) {
            continue;
        }
        if here.get(&k) != Some(&v) {
            here.insert(k.clone(), v.clone());
            changed.insert(k.clone());
        }
        state.insert(k, (v, at));
    }
    if !changed.is_empty() {
        log::info!("settings sync: {} changed on another device", changed.iter().cloned().collect::<Vec<_>>().join(", "));
        app.load_synced(&|k| here.get(k).cloned(), &changed);
        // What it took, as it shows here now, isn't a change made here.
        let now_here = app.synced_settings();
        for (k, v) in now_here {
            if let Some((old, at)) = app.settings_sync.state.get(&k).cloned()
                && old != v
                && changed.contains(&k)
            {
                app.settings_sync.state.insert(k, (v, at));
            }
        }
    }
}

impl App {
    /// The settings kept in step, as they're saved.
    fn synced_settings(&self) -> BTreeMap<String, String> {
        let mut g = Gather::default();
        self.save_synced(&mut g);
        g.0
    }

    /// The settings kept in step across your devices (see `settings_sync`), as they're
    /// saved. What belongs to the device itself (its window, output, volume, downloads
    /// folder, tray and start-up) isn't among them; [`Self::load_synced`] reads them back.
    pub(super) fn save_synced(&self, storage: &mut dyn eframe::Storage) {
        let b = |v: bool| if v { "1" } else { "0" }.to_owned();
        storage.set_string("autoplay", b(self.autoplay));
        storage.set_string("smart_shuffle", b(self.smart_shuffle));
        storage.set_string("normalize", self.normalize.key().to_owned());
        storage.set_string("log_volume", b(self.log_volume));
        storage.set_string("pause_fade", b(self.pause_fade));
        storage.set_string("skip_silence", b(self.skip_silence));
        storage.set_string("pick_up_queue", b(self.pick_up_queue));
        storage.set_string("resume_on_open", b(self.resume_on_open));
        storage.set_string("high_quality", b(self.high_quality));
        storage.set_string("backup_stream", b(self.backup_stream));
        storage.set_string("play_songs", b(self.play_songs));
        storage.set_string("show_video", b(self.show_video));
        storage.set_string("video_quality", self.video_quality.to_string());
        storage.set_string("video_fill", b(self.video_fill));
        storage.set_string("ambient_light", b(self.ambient_light));
        storage.set_string("animated_covers", b(self.animated_covers));
        storage.set_string("hide_search_videos", b(self.hide_search_videos));
        storage.set_string("hide_explicit", b(self.hide_explicit));
        self.rating_settings.save(storage);
        storage.set_string("list_sorts", serde_json::to_string(&self.find.sorts).unwrap_or_default());
        storage.set_string("pinned_playlists", serde_json::to_string(&self.pinned).unwrap_or_default());
        storage.set_string("podcasts", b(self.show_podcasts));
        storage.set_string("comments", b(self.show_comments));
        storage.set_string("restricted_mode", b(self.restricted_mode));
        storage.set_string("content_language", self.locale.hl.to_owned());
        storage.set_string("content_country", self.locale.gl.to_owned());
        storage.set_string("language", self.language.clone().unwrap_or_default());
        let start = START_PAGES.iter().find(|(.., p)| *p == self.start_page).map_or("home", |(k, ..)| k);
        storage.set_string("start_page", start.to_owned());
        storage.set_string("accent_controls", b(self.accent_controls));
        storage.set_string("anim_bg", b(self.anim_bg));
        storage.set_string("bg_speed", format!("{:.2}", self.bg_speed));
        storage.set_string("bg_brightness", format!("{:.2}", self.bg_brightness));
        storage.set_string("anim_speed", shell::save_anim_speed(self.anim_speed));
        storage.set_string("flat_bg", b(self.flat_bg));
        storage.set_string("glass_on", b(self.glass_on));
        storage.set_string("reactive_bg", b(self.reactive_bg));
        storage.set_string("visualizer", b(self.visualizer));
        self.viz.save(storage);
        storage.set_string("dim_bright", b(self.dim_bright));
        storage.set_string("smooth_scroll", b(self.smooth_scroll));
        storage.set_string("seek_knob_always", b(self.seek_knob_always));
        storage.set_string("centered_search_bar", b(self.centered_search_bar));
        storage.set_string("time_left", b(self.time_left));
        storage.set_string("sponsorblock", b(self.sponsorblock));
        storage.set_string("gapless", b(self.gapless));
        storage.set_string("crossfade", b(self.crossfade));
        storage.set_string("crossfade_secs", self.crossfade_secs.to_string());
        storage.set_string("crossfade_skips", b(self.crossfade_skips));
        storage.set_string("eq", b(self.eq_on));
        storage.set_string("eq_gains", self.eq_gains.map(|g| g.to_string()).join(","));
        storage.set_string("eq_no_clip", b(self.eq_no_clip));
        storage.set_string("crossfeed", self.stereo.crossfeed.key().to_owned());
        storage.set_string("mono", b(self.stereo.mono));
        storage.set_string("balance", self.stereo.balance.to_string());
        storage.set_string("tempo", b(self.tempo_on));
        storage.set_string("keep_pitch", b(self.keep_pitch));
        storage.set_string("reverb_room", self.reverb_room.key().to_owned());
        storage.set_string("show_roman", b(self.show_roman));
        storage.set_string("show_trans", b(self.show_trans));
        storage.set_string("quick_lyric_scroll", b(self.quick_lyric_scroll));
        storage.set_string("lyrics_full_rate", b(self.lyrics_full_rate));
        if dev_var("YTM_APPEARANCE").is_none() {
            storage.set_string("appearance", self.appearance.key().to_owned());
            storage.set_string("custom_accent", self.accent_source.key());
            storage.set_string("mini_color", self.mini_color.map(|c| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())).unwrap_or_default());
        }
        if std::env::var_os("YTM_THEME").is_none() {
            storage.set_string("theme", self.theme_id.clone());
        }
        if dev_var("YTM_FONT").is_none() {
            storage.set_string("font", theme::font_choice());
        }
        if let Some(c) = self.flat_color {
            storage.set_string("flat_color", format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()));
        }
        // Background test runs mustn't change the listener's sources or per-song picks.
        if std::env::var_os("YTM_BACKGROUND").is_none() || std::env::var_os("YTM_SAVE_SESSION").is_some() {
            self.lyric_prefs.save(storage);
        }
    }


    /// Settings changed on another device (`changed`, all of them readable from `get`):
    /// read back as at start-up, and put to work.
    fn load_synced(&mut self, get: &dyn Fn(&str) -> Option<String>, changed: &BTreeSet<String>) {
        let on = |k: &str, default: bool| get(k).map_or(default, |v| v == "1");
        let any = |prefix: &str| changed.iter().any(|k| k.starts_with(prefix));
        self.autoplay = on("autoplay", true);
        self.smart_shuffle = on("smart_shuffle", false);
        self.normalize = get("normalize").map_or_else(Default::default, |v| crate::audio::Normalize::from_key(&v));
        self.log_volume = on("log_volume", true);
        self.pause_fade = on("pause_fade", true);
        self.skip_silence = on("skip_silence", false);
        self.pick_up_queue = on("pick_up_queue", true);
        self.resume_on_open = on("resume_on_open", false);
        self.high_quality = on("high_quality", true);
        self.backup_stream = on("backup_stream", false);
        self.play_songs = on("play_songs", true);
        self.show_video = on("show_video", false);
        self.video_quality = get("video_quality").and_then(|v| v.parse().ok()).filter(|h| VIDEO_QUALITIES.contains(h)).unwrap_or(720);
        self.video_fill = on("video_fill", false);
        self.ambient_light = on("ambient_light", true);
        self.animated_covers = on("animated_covers", false);
        self.hide_search_videos = on("hide_search_videos", false);
        self.hide_explicit = on("hide_explicit", false);
        self.restricted_mode = on("restricted_mode", false);
        self.rating_settings = ratings::Settings::load(|k| get(k));
        if changed.contains("list_sorts") {
            self.find.sorts = get("list_sorts").and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
        }
        if changed.contains("pinned_playlists") {
            self.pinned = get("pinned_playlists").and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
        }
        self.show_podcasts = on("podcasts", false);
        self.show_comments = on("comments", false);
        // The app's own language changes from the next start, as when it's picked here.
        self.language = get("language").filter(|l| !l.is_empty());
        self.start_page = start_choice(&get("start_page").unwrap_or_default());
        if let Some(a) = get("appearance") {
            self.appearance = theme::Appearance::from_key(&a);
        }
        self.accent_source = AccentSource::from_key(&get("custom_accent").unwrap_or_default());
        self.mini_color = get("mini_color").and_then(|h| crate::preset::hex(&h));
        if let Some(t) = get("theme").filter(|t| !t.is_empty()) {
            self.theme_id = t;
        }
        if changed.contains("font") {
            theme::set_font_choice(&get("font").unwrap_or_default());
        }
        self.accent_controls = on("accent_controls", false);
        self.anim_bg = on("anim_bg", true);
        self.bg_speed = shell::load_factor(get("bg_speed"), shell::BG_SPEED);
        self.bg_brightness = shell::load_factor(get("bg_brightness"), shell::BG_BRIGHTNESS);
        self.anim_speed = shell::load_anim_speed(get("anim_speed"));
        self.flat_bg = on("flat_bg", false);
        if let Some(c) = get("flat_color").as_deref().and_then(crate::preset::hex) {
            self.flat_color = Some(c);
        }
        self.glass_on = on("glass_on", true);
        self.reactive_bg = on("reactive_bg", true);
        self.visualizer = on("visualizer", false);
        self.viz = super::visualizer::Settings::load(get);
        self.dim_bright = on("dim_bright", true);
        self.smooth_scroll = on("smooth_scroll", true);
        self.seek_knob_always = on("seek_knob_always", false);
        self.centered_search_bar = on("centered_search_bar", false);
        self.time_left = on("time_left", false);
        self.sponsorblock = on("sponsorblock", false);
        self.gapless = on("gapless", true);
        self.crossfade = on("crossfade", false);
        self.crossfade_secs = get("crossfade_secs").and_then(|v| v.parse().ok()).unwrap_or(5).clamp(1, CROSSFADE_MAX);
        self.crossfade_skips = on("crossfade_skips", false);
        self.eq_on = on("eq", false);
        self.eq_gains = get("eq_gains").and_then(|v| parse_gains(&v)).unwrap_or_default();
        self.eq_no_clip = on("eq_no_clip", true);
        self.stereo = crate::audio::stereo::Settings {
            crossfeed: get("crossfeed").map(|v| crate::audio::stereo::Crossfeed::from_key(&v)).unwrap_or_default(),
            mono: on("mono", false),
            balance: get("balance").and_then(|v| v.parse::<i8>().ok()).unwrap_or(0).clamp(-100, 100),
        };
        self.tempo_on = on("tempo", false);
        self.keep_pitch = on("keep_pitch", true);
        self.reverb_room = get("reverb_room").map(|v| crate::audio::reverb::RoomSize::from_key(&v)).unwrap_or_default();
        self.show_roman = on("show_roman", true);
        self.show_trans = on("show_trans", true);
        self.quick_lyric_scroll = on("quick_lyric_scroll", false);
        self.lyrics_full_rate = on("lyrics_full_rate", false);
        if any("lyric_") {
            self.lyric_prefs = lyric_prefs::Prefs::load(get);
            self.lyric_prefs.share();
        }
        // Put to work, as at start-up.
        self.backend.set_high_quality(self.high_quality);
        self.backend.set_backup_stream(self.backup_stream);
        self.audio.set_normalize(self.normalize);
        self.audio.set_log_volume(self.log_volume);
        self.set_gapless();
        self.audio.set_spectrum(self.visualizer);
        self.set_crossfade();
        self.audio.set_pause_fade(self.pause_fade);
        self.audio.set_skip_silence(self.skip_silence);
        self.set_eq();
        self.audio.set_stereo(self.stereo);
        if changed.contains("hide_explicit") || changed.contains("restricted_mode") {
            self.set_hide_explicit();
        }
        if changed.contains("podcasts") {
            self.set_show_podcasts();
        }
        if changed.contains("content_language") || changed.contains("content_country") {
            self.locale = crate::locale::Locale::from_codes(get("content_language").as_deref(), get("content_country").as_deref());
            self.set_locale();
        }
    }
}
