//! Your other devices (see `crate::connect`): what this device plays goes to them as it
//! changes, what they ask (pause, skip, seek, move playback here or there) is done, and
//! the "Play on" menu lists them with what they play.

use std::time::{Duration, Instant};

use egui::{Rect, Sense, Ui, pos2, vec2};

use super::{App, theme, widgets};
use crate::connect::{Cmd, Connect, Event, Handoff, Kind, State};

/// How often what plays is said again while it plays, besides on every change.
const EVERY: Duration = Duration::from_secs(10);
/// After Connect couldn't start (signed out, offline), when it's tried again.
const RETRY: Duration = Duration::from_secs(120);

#[derive(Default)]
pub struct Session {
    conn: Option<Connect>,
    pub peers: Vec<Peer>,
    /// What was last said: the song, whether it played, where, and when.
    sent: Option<(Option<String>, bool, Duration, Instant)>,
    /// Not tried again before then.
    off_until: Option<Instant>,
}

pub struct Peer {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Where it is, and when (here) it said so.
    pub state: Option<(State, Instant)>,
}

impl Peer {
    /// The song it's on, and whether it plays.
    pub fn playing(&self) -> Option<(&crate::model::Track, bool)> {
        let (s, _) = self.state.as_ref()?;
        Some((s.track.as_ref()?, s.playing))
    }
}

/// Connect runs while you're signed in and the app may look on the network (Settings ›
/// Playback › Find speakers on your network, which it shares with AirPlay and Cast).
fn wanted(app: &App) -> bool {
    app.local_network && app.logged_in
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
        if app.connect.conn.take().is_some() {
            app.connect.peers.clear();
            multicast(false);
        }
        app.connect.off_until = None;
        return;
    }
    if app.connect.conn.is_none() {
        if app.connect.off_until.is_some_and(|t| Instant::now() < t) {
            return;
        }
        multicast(true);
        app.connect.conn = Some(Connect::start(&app.backend, device_name(), kind()));
        app.connect.sent = None;
    }
    while let Some(e) = app.connect.conn.as_ref().and_then(Connect::try_recv) {
        on_event(app, e);
    }
    share(app);
}

fn on_event(app: &mut App, e: Event) {
    match e {
        Event::Joined { id, name, kind } => {
            app.connect.peers.retain(|p| p.id != id);
            app.connect.peers.push(Peer { id, name, kind, state: None });
            app.connect.peers.sort_by_key(|p| p.name.to_lowercase());
            // Said again to everyone, the newcomer included.
            app.connect.sent = None;
        }
        Event::Left { id } => app.connect.peers.retain(|p| p.id != id),
        Event::State { id, state, at } => {
            if let Some(p) = app.connect.peers.iter_mut().find(|p| p.id == id) {
                p.state = Some((state, at));
            }
        }
        // A guest in a Jam follows its host, not a remote.
        Event::Cmd { .. } | Event::Take { .. } | Event::Handoff { .. } if app.jam.guest() => {}
        Event::Cmd { id, cmd } => match cmd {
            Cmd::Toggle => {
                log::debug!("connect: {} asks to play or pause", peer_name(app, &id));
                app.toggle()
            }
            Cmd::Next => app.next(),
            Cmd::Prev => app.prev(),
            Cmd::Seek { pos } => app.seek_to(Duration::from_millis(pos)),
        },
        Event::Take { id } => play_there(app, &id),
        Event::Handoff { id, handoff } => {
            let name = peer_name(app, &id);
            log::info!("connect: playback moved here from {name}");
            app.adopt_handoff(handoff.queue, handoff.index, Duration::from_millis(handoff.pos), handoff.playing);
            app.connect.sent = None;
            app.toast(crate::tr!("connect-moved-here", device = name.as_str()));
        }
        Event::Off(why) => {
            log::info!("connect: off for now ({why})");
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

/// Tells the other devices where this one is, when that changed (another song, play or
/// pause, a seek) and now and then while it plays.
fn share(app: &mut App) {
    if app.connect.peers.is_empty() {
        app.connect.sent = None;
        return;
    }
    let track = app.current().cloned();
    let id = track.as_ref().map(|t| t.id.clone());
    let playing = app.playing();
    let pos = app.current_at();
    let now = Instant::now();
    let due = match &app.connect.sent {
        None => true,
        Some((sid, sp, spos, at)) => {
            let expected = if *sp { *spos + at.elapsed() } else { *spos };
            *sid != id || *sp != playing || pos.abs_diff(expected) > Duration::from_secs(2) || (playing && at.elapsed() > EVERY)
        }
    };
    if !due {
        return;
    }
    if let Some(conn) = &app.connect.conn {
        conn.send_state(None, &State { track, playing, pos: pos.as_millis() as u64 });
    }
    app.connect.sent = Some((id, playing, pos, now));
}

/// What plays here, to move elsewhere.
fn handoff(app: &App) -> Option<Handoff> {
    let index = app.queue.index?;
    let queue: Vec<_> = app.queue.entries.iter().map(|e| e.track.clone()).collect();
    (index < queue.len()).then(|| Handoff { queue, index, pos: app.current_at().as_millis() as u64, playing: app.playing() })
}

/// Moves what plays here to device `id`; it stops here.
pub fn play_there(app: &mut App, id: &str) {
    let Some(h) = handoff(app) else { return };
    let Some(conn) = &app.connect.conn else { return };
    conn.hand_off(id, h);
    if app.playing() {
        app.toggle();
    }
    let name = peer_name(app, id);
    log::info!("connect: playback moved to {name}");
    app.toast(crate::tr!("connect-moved-there", device = name.as_str()));
}

/// Asks device `id` to move what it plays here.
pub fn play_here(app: &App, id: &str) {
    if let Some(conn) = &app.connect.conn {
        conn.take(id);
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
    if app.connect.peers.is_empty() {
        return;
    }
    widgets::menu_divider(ui);
    super::nowplaying::menu_caption(ui, crate::tr!("connect-your-devices"));
    let here = handoff(app).is_some();
    let mut to: Option<(String, Action)> = None;
    for p in &app.connect.peers {
        if let Some(a) = device_row(ui, p, here) {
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

fn device_row(ui: &mut Ui, p: &Peer, here: bool) -> Option<Action> {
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
    widgets::icon_at(ui, pos2(rect.left() + 20.0, rect.center().y), glyph, 15.0, theme::text_dim());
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
    widgets::text_at_elided(ui, pos2(x, rect.top() + 7.0), &p.name, theme::semibold(14.0), theme::text(), width);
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
