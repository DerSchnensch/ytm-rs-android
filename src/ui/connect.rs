//! Your other devices (see `crate::connect`), working together as with Spotify Connect.
//!
//! One device plays; the others are its remotes. A remote shows what plays there (the
//! song, its time, play or pause, the queue, volume, shuffle and repeat) and what's done
//! on it is done there: a song picked, play and pause, skips, seeks, the queue changed,
//! volume, shuffle and repeat.
//!
//! A device becomes a remote when playback moves from it to another (picking that device
//! in Play on), or by itself when nothing played on it for a while and another of your
//! devices plays. It stops being one when playback comes back (Play here, or picking one
//! of its own outputs) or the other device leaves.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use egui::{Rect, Sense, Ui, pos2, vec2};

use super::queue::Repeat;
use super::{App, theme, widgets};
use crate::connect::{Cmd, Connect, Event, Handoff, Kind, Loop, PlayQueue, State};

/// How often what plays is said again while it plays, besides on every change.
const EVERY: Duration = Duration::from_secs(10);
/// After Connect couldn't start (signed out, offline), when it's tried again.
const RETRY: Duration = Duration::from_secs(120);
/// How long what was asked of the device this one is a remote for shows here before
/// that device says where it is itself.
const TRUST: Duration = Duration::from_secs(3);
/// A device where nothing played for this long becomes the remote of another of your
/// devices that plays.
const IDLE: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Session {
    conn: Option<Connect>,
    pub peers: Vec<Peer>,
    /// What was last said, and when.
    sent: Option<(State, Instant)>,
    /// The queue last said (see `print`).
    queue_sent: Option<u64>,
    /// Not tried again before then.
    off_until: Option<Instant>,
    /// Why it couldn't start last time, said in Play on until it does.
    why_off: Option<String>,
    /// The device this one is a remote for: what plays there shows here, and what's
    /// done here is done there.
    elsewhere: Option<String>,
    /// What was last asked of it, shown until it says so itself (or for `TRUST`).
    asked: Option<(State, Instant)>,
    /// As a remote: the queue here as it came from there (or went there), to tell a
    /// change made here (see `edit_print`).
    queue_seen: Option<u64>,
    /// As a remote: the volume and repeat shown from there, and when they were last
    /// changed here.
    volume_seen: Option<f32>,
    repeat_seen: Option<Repeat>,
    changed_here: Option<Instant>,
    /// This device's own volume, put back when it stops being a remote.
    own_volume: Option<f32>,
    /// When something last played on this device.
    played_here: Option<Instant>,
}

impl Session {
    /// This device is a remote for another, playing nothing itself.
    pub fn elsewhere(&self) -> bool {
        self.elsewhere.is_some()
    }

    /// This device's own volume, while its slider shows another's.
    pub fn own_volume(&self) -> Option<f32> {
        self.own_volume
    }

    /// The name of the device this one is a remote for.
    pub fn elsewhere_name(&self) -> Option<&str> {
        let id = self.elsewhere.as_deref()?;
        self.peers.iter().find(|p| p.id == id).map(|p| p.name.as_str())
    }
}

pub struct Peer {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Where it is, and when (here) it said so.
    pub state: Option<(State, Instant)>,
    /// Its queue, as it last said.
    queue: Option<PlayQueue>,
}

impl Peer {
    /// The song it's on, and whether it plays.
    pub fn playing(&self) -> Option<(&crate::model::Track, bool)> {
        let (s, _) = self.state.as_ref()?;
        Some((s.track.as_ref()?, s.playing))
    }
}

fn to_loop(r: Repeat) -> Loop {
    match r {
        Repeat::Off => Loop::Off,
        Repeat::All => Loop::All,
        Repeat::One => Loop::One,
    }
}

fn from_loop(l: Loop) -> Repeat {
    match l {
        Loop::Off => Repeat::Off,
        Loop::All => Repeat::All,
        Loop::One => Repeat::One,
    }
}

/// Connect runs while you're signed in and the app may look on the network (Settings ›
/// Playback › Find speakers on your network, which it shares with AirPlay and Cast).
/// Signed in, and on a computer with the network looked over (Settings › Playback; Windows'
/// firewall asks about it). Android asks nothing, so phones, tablets and TVs always do:
/// your devices find each other without a switch to find first.
fn wanted(app: &App) -> bool {
    app.logged_in && (app.local_network || cfg!(target_os = "android"))
}

fn device_name() -> String {
    #[cfg(target_os = "android")]
    return crate::android::device_name();
    #[cfg(not(target_os = "android"))]
    {
        let env = |k| std::env::var(k).ok().map(|v: String| v.trim().to_owned()).filter(|v| !v.is_empty());
        env("COMPUTERNAME")
            .or_else(|| env("HOSTNAME"))
            .or_else(|| std::fs::read_to_string("/etc/hostname").ok().map(|h| h.trim().to_owned()).filter(|h| !h.is_empty()))
            .unwrap_or_else(|| "Computer".to_owned())
    }
}

fn kind() -> Kind {
    if !cfg!(target_os = "android") {
        Kind::Computer
    } else if super::phone::on() {
        Kind::Phone
    } else {
        Kind::Tablet
    }
}

fn multicast(on: bool) {
    #[cfg(target_os = "android")]
    crate::android::multicast(on);
    let _ = on;
}

pub fn tick(app: &mut App) {
    if !wanted(app) {
        release(app);
        if app.connect.conn.take().is_some() {
            app.connect.peers.clear();
            multicast(false);
        }
        app.connect.off_until = None;
        app.connect.why_off = None;
        return;
    }
    // Listening together plays the room's songs here.
    if app.jam.active() {
        release(app);
    }
    if app.connect.conn.is_none() {
        if app.connect.off_until.is_some_and(|t| Instant::now() < t) {
            return;
        }
        multicast(true);
        app.connect.conn = Some(Connect::start(&app.backend, device_name(), kind()));
        app.connect.sent = None;
        app.connect.queue_sent = None;
    }
    while let Some(e) = app.connect.conn.as_ref().and_then(Connect::try_recv) {
        on_event(app, e);
    }
    join_in(app);
    follow(app);
    share(app);
}

fn on_event(app: &mut App, e: Event) {
    match e {
        Event::Joined { id, name, kind } => {
            app.connect.peers.retain(|p| p.id != id);
            app.connect.peers.push(Peer { id, name, kind, state: None, queue: None });
            app.connect.peers.sort_by_key(|p| p.name.to_lowercase());
            // Said again to everyone, the newcomer included.
            app.connect.sent = None;
            app.connect.queue_sent = None;
        }
        Event::Left { id } => {
            if app.connect.elsewhere.as_deref() == Some(id.as_str()) {
                release(app);
            }
            app.connect.peers.retain(|p| p.id != id);
        }
        Event::State { id, state, at } => {
            if let Some(p) = app.connect.peers.iter_mut().find(|p| p.id == id) {
                p.state = Some((*state, at));
            }
        }
        Event::Queue { id, queue } => {
            if app.connect.elsewhere.as_deref() == Some(id.as_str()) {
                show_queue(app, &queue);
            }
            if let Some(p) = app.connect.peers.iter_mut().find(|p| p.id == id) {
                p.queue = Some(*queue);
            }
        }
        // A guest in a Jam follows its host, not a remote.
        Event::Cmd { .. } | Event::Take { .. } | Event::Handoff { .. } | Event::Edit { .. } if app.jam.guest() => {}
        Event::Edit { id, queue } => {
            log::debug!("connect: {} changed the queue", peer_name(app, &id));
            edit_queue(app, *queue);
        }
        Event::Cmd { id, cmd } => match cmd {
            Cmd::Toggle => {
                log::debug!("connect: {} asks to play or pause", peer_name(app, &id));
                app.toggle()
            }
            Cmd::Pause => {
                if app.playing() {
                    app.toggle();
                }
            }
            Cmd::Next => app.next(),
            Cmd::Prev => app.prev(),
            Cmd::Seek { pos } => app.seek_to(Duration::from_millis(pos)),
            Cmd::Volume { v } => app.audio.set_volume(v.clamp(0.0, 1.0)),
            Cmd::Shuffle => app.toggle_shuffle(),
            Cmd::Repeat { mode } => app.queue.repeat = from_loop(mode),
        },
        Event::Take { id } => play_there(app, &id),
        Event::Handoff { id, handoff } => {
            // It plays here now, not there.
            release_quietly(app);
            let name = peer_name(app, &id);
            log::info!("connect: playback moved here from {name}");
            app.adopt_handoff(handoff.queue, handoff.index, Duration::from_millis(handoff.pos), handoff.playing);
            app.connect.sent = None;
            app.connect.queue_sent = None;
            if !handoff.picked {
                app.toast(crate::tr!("connect-moved-here", device = name.as_str()));
            }
        }
        Event::Off(why) => {
            log::info!("connect: off for now ({why})");
            app.connect.why_off = Some(why);
            release(app);
            app.connect.conn = None;
            app.connect.peers.clear();
            app.connect.off_until = Some(Instant::now() + RETRY);
            multicast(false);
        }
    }
}

fn peer_name(app: &App, id: &str) -> String {
    app.connect.peers.iter().find(|p| p.id == id).map_or_else(|| "?".to_owned(), |p| p.name.clone())
}

/// The queue here, to say.
fn play_queue(app: &App) -> Option<PlayQueue> {
    let index = app.queue.index?;
    let tracks: Vec<_> = app.queue.entries.iter().map(|e| e.track.clone()).collect();
    let order = app.queue.order().map(<[String]>::to_vec);
    (index < tracks.len()).then_some(PlayQueue { tracks, index, order })
}

/// What the queue here is: its songs, the one it's on, and whether it's shuffled.
fn print(app: &App) -> u64 {
    let mut h = DefaultHasher::new();
    app.queue.entries.iter().for_each(|e| e.track.id.hash(&mut h));
    app.queue.index.hash(&mut h);
    app.queue.order().map(<[String]>::len).hash(&mut h);
    h.finish()
}

/// What a remote changes of the queue: its songs and whether it's shuffled, not the
/// song it's on (that's the playing device's to move).
fn edit_print(app: &App) -> u64 {
    let mut h = DefaultHasher::new();
    app.queue.entries.iter().for_each(|e| e.track.id.hash(&mut h));
    app.queue.shuffled().hash(&mut h);
    h.finish()
}

/// Tells the other devices where this one is, when that changed (another song, play or
/// pause, a seek, volume, shuffle or repeat) and now and then while it plays; and its
/// queue, when that changed.
fn share(app: &mut App) {
    if app.connect.peers.is_empty() {
        app.connect.sent = None;
        app.connect.queue_sent = None;
        return;
    }
    let state = if app.connect.elsewhere.is_some() {
        // A remote plays nothing itself: it says which device it's a remote for.
        State { on: app.connect.elsewhere.clone(), ..State::default() }
    } else {
        State {
            track: app.current().cloned(),
            playing: app.playing(),
            pos: app.current_at().as_millis() as u64,
            on: None,
            volume: Some(app.audio.volume()),
            repeat: to_loop(app.queue.repeat),
            shuffle: app.queue.shuffled(),
        }
    };
    let due = match &app.connect.sent {
        None => true,
        Some((s, at)) => {
            let expected = if s.playing { s.pos + at.elapsed().as_millis() as u64 } else { s.pos };
            s.track.as_ref().map(|t| &t.id) != state.track.as_ref().map(|t| &t.id)
                || s.playing != state.playing
                || s.on != state.on
                || s.repeat != state.repeat
                || s.shuffle != state.shuffle
                || s.volume.zip(state.volume).map_or(s.volume.is_some() != state.volume.is_some(), |(a, b)| (a - b).abs() > 0.005)
                || state.pos.abs_diff(expected) > 2000
                || (state.playing && at.elapsed() > EVERY)
        }
    };
    if due {
        if let Some(conn) = &app.connect.conn {
            conn.send_state(None, &state);
        }
        app.connect.sent = Some((state, Instant::now()));
    }
    if app.connect.elsewhere.is_some() {
        return;
    }
    let p = print(app);
    if app.connect.queue_sent != Some(p)
        && let Some(q) = play_queue(app)
    {
        if let Some(conn) = &app.connect.conn {
            conn.send_queue(None, &q);
        }
        app.connect.queue_sent = Some(p);
    }
}

/// Where the device this one is a remote for is, now: what was asked of it until it
/// says so itself, else what it last said.
fn shown(app: &App) -> Option<(State, Instant)> {
    let id = app.connect.elsewhere.as_deref()?;
    let told = app.connect.peers.iter().find(|p| p.id == id)?.state.clone();
    app.connect.asked.clone().or(told)
}

/// Where `s`, said at `at`, is by now.
fn pos_now(s: &State, at: Instant) -> Duration {
    let pos = Duration::from_millis(s.pos) + if s.playing { at.elapsed() } else { Duration::ZERO };
    match s.track.as_ref().and_then(|t| t.duration) {
        Some(d) => pos.min(Duration::from_secs(d as u64)),
        None => pos,
    }
}

/// Nothing played here for a while and another of your devices plays: this one becomes
/// its remote, as all of a Spotify account's devices show the one playing.
fn join_in(app: &mut App) {
    if app.connect.elsewhere.is_some() {
        return;
    }
    if app.playing() || app.buffering {
        app.connect.played_here = Some(Instant::now());
        return;
    }
    if app.jam.active() || app.connect.played_here.is_some_and(|t| t.elapsed() < IDLE) {
        return;
    }
    let playing = app.connect.peers.iter().find(|p| p.state.as_ref().is_some_and(|(s, _)| s.playing && s.track.is_some() && s.on.is_none()));
    let Some(id) = playing.map(|p| p.id.clone()) else { return };
    log::info!("connect: showing what {} plays", peer_name(app, &id));
    app.stop_here();
    become_remote(app, id);
}

/// This device becomes the remote of `id`, its queue showing here once it's said.
fn become_remote(app: &mut App, id: String) {
    if app.connect.elsewhere.is_none() {
        app.connect.own_volume = Some(app.audio.volume());
    }
    app.connect.asked = None;
    app.connect.volume_seen = None;
    app.connect.repeat_seen = None;
    app.connect.changed_here = None;
    app.connect.queue_seen = None;
    let queue = app.connect.peers.iter().find(|p| p.id == id).and_then(|p| p.queue.clone());
    app.connect.elsewhere = Some(id);
    if let Some(q) = queue {
        show_queue(app, &q);
    }
}

/// The queue of the device this one is a remote for, shown here.
fn show_queue(app: &mut App, q: &PlayQueue) {
    let before = app.current_id().map(str::to_owned);
    app.queue.adopt(q.tracks.clone(), q.index, q.order.clone());
    if let Some(t) = app.current().cloned()
        && before.as_deref() != Some(t.id.as_str())
    {
        app.follow_elsewhere(t);
    }
    app.connect.queue_seen = Some(edit_print(app));
}

/// A remote changed the queue here: it's taken, the song playing going on. When that
/// song isn't the one it's on, it's someone's old picture of the queue, and dropped.
fn edit_queue(app: &mut App, q: PlayQueue) {
    if app.connect.elsewhere.is_some() || app.current_id() != q.tracks.get(q.index).map(|t| t.id.as_str()) {
        return;
    }
    app.queue.adopt(q.tracks, q.index, q.order);
    app.sync_staged();
    app.prefetch_next();
}

/// While this device is a remote, it shows what the other plays (its song, the queue
/// here following it, whether it plays and where, its volume and repeat), and what's
/// changed here of the queue, volume and repeat goes there.
fn follow(app: &mut App) {
    let Some(id) = app.connect.elsewhere.clone() else { return };
    let Some(peer) = app.connect.peers.iter().find(|p| p.id == id) else { return release(app) };
    let told = peer.state.clone();
    // That device went on to be a remote for another: so does this one, for that one.
    if let Some((State { on: Some(on), .. }, _)) = &told
        && *on != id
        && app.connect.peers.iter().any(|p| p.id == *on)
    {
        return become_remote(app, on.clone());
    }
    // What was asked shows until the device says it did it.
    if let Some((asked, at)) = &app.connect.asked {
        let done = told.as_ref().is_some_and(|(s, sat)| {
            sat > at && s.playing == asked.playing && s.track.as_ref().map(|t| &t.id) == asked.track.as_ref().map(|t| &t.id) && pos_now(s, *sat).abs_diff(pos_now(asked, *at)) < Duration::from_secs(3)
        });
        if done || at.elapsed() > TRUST {
            app.connect.asked = None;
        }
    }
    let Some((s, at)) = shown(app) else { return };
    if let Some(t) = &s.track
        && app.current_id() != Some(t.id.as_str())
    {
        app.follow_elsewhere(t.clone());
        app.connect.queue_seen = app.connect.queue_seen.map(|_| edit_print(app));
    }
    let length = s.track.as_ref().and_then(|t| t.duration).map(|d| Duration::from_secs(d as u64));
    app.audio.status.show_elsewhere(pos_now(&s, at), s.playing, length);
    // The queue changed here (added to, reordered, songs taken out): it changes there.
    let edited = edit_print(app);
    if app.connect.queue_seen.is_some_and(|seen| seen != edited) {
        if let (Some(conn), Some(q)) = (&app.connect.conn, play_queue(app)) {
            conn.edit(&id, &q);
        }
        app.connect.queue_seen = Some(edited);
    }
    // Volume and repeat: changed here, they change there; else they show what's there.
    let settled = app.connect.changed_here.is_none_or(|t| t.elapsed() > TRUST);
    let told = told.map(|(s, _)| s);
    let volume = app.audio.volume();
    if app.connect.volume_seen.is_some_and(|v| (v - volume).abs() > 0.001) {
        command(app, &id, Cmd::Volume { v: volume });
        app.connect.volume_seen = Some(volume);
        app.connect.changed_here = Some(Instant::now());
    } else if settled && let Some(v) = told.as_ref().and_then(|s| s.volume) {
        app.audio.status.show_volume(v);
        app.connect.volume_seen = Some(v);
    }
    if app.connect.repeat_seen.is_some_and(|r| r != app.queue.repeat) {
        command(app, &id, Cmd::Repeat { mode: to_loop(app.queue.repeat) });
        app.connect.repeat_seen = Some(app.queue.repeat);
        app.connect.changed_here = Some(Instant::now());
    } else if settled && let Some(s) = &told {
        app.queue.repeat = from_loop(s.repeat);
        app.connect.repeat_seen = Some(app.queue.repeat);
    }
}

/// No longer a remote: what the other device was at waits here, paused, and this
/// device's own volume comes back.
fn release(app: &mut App) {
    if app.connect.elsewhere.is_none() {
        return;
    }
    release_quietly(app);
    let at = app.audio.status.position();
    app.back_from_elsewhere(at);
}

/// No longer a remote, playback coming here.
fn release_quietly(app: &mut App) {
    app.connect.elsewhere = None;
    app.connect.asked = None;
    app.connect.queue_seen = None;
    app.connect.volume_seen = None;
    app.connect.repeat_seen = None;
    app.connect.changed_here = None;
    // Nothing played here, but it's not to become a remote again at once.
    app.connect.played_here = Some(Instant::now());
    if let Some(v) = app.connect.own_volume.take() {
        app.audio.set_volume(v);
    }
}

/// What's done on this device while it's a remote for another: done there, and shown
/// here at once.
pub(super) fn remote(app: &mut App, cmd: Cmd) {
    let Some(id) = app.connect.elsewhere.clone() else { return };
    if let Some((mut s, at)) = shown(app) {
        let pos = pos_now(&s, at);
        let shows = match &cmd {
            Cmd::Toggle => {
                s.playing = !s.playing;
                s.pos = pos.as_millis() as u64;
                true
            }
            Cmd::Pause => {
                s.playing = false;
                s.pos = pos.as_millis() as u64;
                true
            }
            Cmd::Seek { pos } => {
                s.pos = *pos;
                true
            }
            _ => false,
        };
        if shows {
            app.connect.asked = Some((s, Instant::now()));
        }
    }
    command(app, &id, cmd);
}

/// A song picked here while this device is a remote: the queue here plays there, from
/// its current song at `at`.
pub(super) fn play_queue_there(app: &mut App, at: Duration) {
    let Some(id) = app.connect.elsewhere.clone() else { return };
    let Some(q) = play_queue(app) else { return };
    let track = q.tracks[q.index].clone();
    let pos = at.as_millis() as u64;
    if let Some(conn) = &app.connect.conn {
        conn.hand_off(&id, Handoff { queue: q.tracks, index: q.index, pos, playing: true, picked: true });
    }
    app.connect.queue_seen = Some(edit_print(app));
    app.connect.asked = Some((State { track: Some(track), playing: true, pos, ..State::default() }, Instant::now()));
}

/// What plays here, to move elsewhere.
fn handoff(app: &App) -> Option<Handoff> {
    let q = play_queue(app)?;
    Some(Handoff { queue: q.tracks, index: q.index, pos: app.current_at().as_millis() as u64, playing: app.playing(), picked: false })
}

/// Moves what plays here (or on the device this one is a remote for) to device `id`,
/// and this one becomes its remote.
pub fn play_there(app: &mut App, id: &str) {
    let before = app.connect.elsewhere.clone();
    if before.as_deref() == Some(id) || app.jam.active() {
        return;
    }
    let Some(h) = handoff(app) else { return };
    let Some(conn) = &app.connect.conn else { return };
    let shown = State { track: h.queue.get(h.index).cloned(), playing: h.playing, pos: h.pos, ..State::default() };
    conn.hand_off(id, h);
    match before {
        // It stops on the device it played on.
        Some(old) => command(app, &old, Cmd::Pause),
        None => app.stop_here(),
    }
    become_remote(app, id.to_owned());
    app.connect.asked = Some((shown, Instant::now()));
    // The queue here is the one that went there.
    app.connect.queue_seen = Some(edit_print(app));
    let name = peer_name(app, id);
    log::info!("connect: playback moved to {name}");
    app.toast(crate::tr!("connect-moved-there", device = name.as_str()));
}

/// Asks device `id` to move what it plays here. What played on another device this one
/// was a remote for stops there.
pub fn play_here(app: &App, id: &str) {
    if let Some(old) = app.connect.elsewhere.as_deref().filter(|old| *old != id) {
        command(app, old, Cmd::Pause);
    }
    if let Some(conn) = &app.connect.conn {
        conn.take(id);
    }
}

/// An output of this device picked in Play on while this one is a remote: what plays
/// on the other device comes back here.
pub fn bring_back(app: &App) {
    if let Some(id) = app.connect.elsewhere.as_deref() {
        play_here(app, id);
    }
}

pub fn command(app: &App, id: &str, cmd: Cmd) {
    if let Some(conn) = &app.connect.conn {
        conn.command(id, cmd);
    }
}

/// "Your devices" in the Play on menu: each of your other devices, what it plays, a
/// button to pause or play it and one to bring what it plays here. Clicking a device
/// moves what plays here to it. Nothing when there are none.
pub fn menu_section(app: &mut App, ui: &mut Ui) {
    widgets::menu_divider(ui);
    super::nowplaying::menu_caption(ui, crate::tr!("connect-your-devices"));
    if app.connect.peers.is_empty() {
        // None found: why, so it's never a mystery.
        let note = if !app.logged_in {
            crate::tr!("connect-sign-in").to_owned()
        } else if !wanted(app) {
            crate::tr!("connect-needs-network").to_owned()
        } else if let Some(why) = &app.connect.why_off {
            crate::tr!("connect-off", error = why.as_str())
        } else {
            crate::tr!("connect-looking").to_owned()
        };
        let w = ui.available_width() - 24.0;
        let g = ui.painter().layout(note, super::theme::regular(12.5), super::theme::text_faint(), w);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 14.0), Sense::hover());
        ui.painter().galley(pos2(r.left() + 12.0, r.top() + 7.0), g, super::theme::text_faint());
        return;
    }
    let here = handoff(app).is_some();
    let lit = app.accent_color();
    let mut to: Option<(String, Action)> = None;
    for p in &app.connect.peers {
        let active = app.connect.elsewhere.as_deref() == Some(p.id.as_str());
        if let Some(a) = device_row(ui, p, here, active.then_some(lit)) {
            to = Some((p.id.clone(), a));
        }
    }
    match to {
        Some((id, Action::There)) => play_there(app, &id),
        Some((id, Action::Here)) => play_here(app, &id),
        Some((id, Action::Toggle)) => command(app, &id, Cmd::Toggle),
        None => {}
    }
}

enum Action {
    There,
    Here,
    Toggle,
}

/// `lit`: playback is on this device, this one its remote: its name and icon in it.
fn device_row(ui: &mut Ui, p: &Peer, here: bool, lit: Option<egui::Color32>) -> Option<Action> {
    let here = here && lit.is_none();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), if here { Sense::click() } else { Sense::hover() });
    let resp = widgets::named(resp, &p.name);
    let resp = if here { resp.on_hover_text(crate::tr!("connect-play-there", device = p.name.as_str())).on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), here && resp.hovered(), 0.12);
    if h > 0.0 {
        ui.painter().rect_filled(rect, theme::menu_item_radius(), theme::glass(0.08 * h));
    }
    let glyph = match p.kind {
        Kind::Computer => theme::icon::MONITOR_SPEAKER,
        Kind::Phone | Kind::Tablet => theme::icon::CAST,
    };
    widgets::icon_at(ui, pos2(rect.left() + 20.0, rect.center().y), glyph, 15.0, lit.unwrap_or(theme::text_dim()));
    let mut action = None;
    // Its buttons from the right: bring it here, then play or pause it.
    let mut right = rect.right() - 8.0;
    if let Some((_, playing)) = p.playing() {
        let label = crate::tr!("connect-play-here");
        let g = ui.painter().layout_no_wrap(label.to_owned(), theme::semibold(12.0), theme::text());
        let r = Rect::from_min_size(pos2(right - g.size().x - 20.0, rect.center().y - 13.0), vec2(g.size().x + 20.0, 26.0));
        if small_button(ui, r, resp.id.with("here"), label).clicked() {
            action = Some(Action::Here);
        }
        ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.center().y - g.size().y / 2.0), g, theme::text());
        right = r.left() - 6.0;
        let r = Rect::from_center_size(pos2(right - 13.0, rect.center().y), vec2(26.0, 26.0));
        let name = if playing { crate::tr!("ui-pause") } else { crate::tr!("ui-play") };
        if small_button(ui, r, resp.id.with("toggle"), name).clicked() {
            action = Some(Action::Toggle);
        }
        widgets::icon_at(ui, r.center(), if playing { theme::icon::PAUSE } else { theme::icon::PLAY }, 14.0, theme::text());
        right = r.left() - 6.0;
    }
    let x = rect.left() + 38.0;
    let width = right - x - 4.0;
    widgets::text_at_elided(ui, pos2(x, rect.top() + 7.0), &p.name, theme::semibold(14.0), lit.unwrap_or(theme::text()), width);
    let line = match p.playing() {
        Some((t, true)) => format!("{} · {}", t.title, t.artist_line()),
        Some((t, false)) => format!("{} · {}", crate::tr!("connect-paused"), t.title),
        None => crate::tr!("connect-not-playing").to_owned(),
    };
    widgets::text_at_elided(ui, pos2(x, rect.top() + 26.0), &line, theme::regular(12.0), theme::text_dim(), width);
    if action.is_none() && here && resp.clicked() {
        action = Some(Action::There);
    }
    action
}

/// A small round-cornered button over a row, drawn by the caller on top.
fn small_button(ui: &mut Ui, r: Rect, id: egui::Id, name: &str) -> egui::Response {
    let resp = widgets::named(ui.interact(r, id, Sense::click()), name).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = theme::anim_bool(ui.ctx(), id.with("h"), resp.hovered(), 0.12);
    ui.painter().rect_filled(r, theme::corner(13.0), theme::glass(0.10 + 0.08 * h));
    resp
}
