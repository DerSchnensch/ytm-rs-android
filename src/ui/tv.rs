//! The TV's own screens, made for a remote from the couch rather than a mouse: a menu
//! down the left (Home, Search, Library, Playing, Settings) and, beside it, one screen
//! at a time of big tiles in rows. Up and down move between rows, left and right along
//! one; OK opens or plays what the ring is on; Back goes up one level. No top bar, small
//! icon buttons or hover menus: everything the ring lands on does one thing.
//!
//! The data and actions are the app's own (the same Home feed, library, search, lists
//! and player as the other layouts); only how it's shown and moved through is the TV's.

use egui::{Align2, Color32, Id, Rect, Response, Sense, Ui, pos2, vec2};

use super::pages::SettingsTab;
use super::widgets::{self, named, paint_cover};
use super::{Action, App, LibTab, Page, fmt_time};
use crate::model::{Card, ShelfKind, Target, Thumb, Track};
use crate::theme::{self, icon};

/// The rail's width, in points (a 1080p TV is about 960×540 of them).
pub(super) const RAIL_W: f32 = 196.0;
/// A tile's cover.
const TILE: f32 = 132.0;
/// The strip along the bottom showing what plays.
const STRIP_H: f32 = 64.0;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Sub {
    /// Playing itself: cover, controls, Like, Lyrics, Up next.
    #[default]
    None,
    Lyrics,
    UpNext,
    /// Where it plays: this TV, your other devices, speakers.
    PlayOn,
}

/// What the TV screens remember between frames.
#[derive(Clone, Default)]
struct State {
    /// Search picked from the menu, before anything's typed: the box alone, no results
    /// page (a search for nothing would be asked for).
    search_blank: bool,
    /// Playing's Lyrics or Up next, opened from it.
    sub: Sub,
    /// The screen shown last frame, to notice a new one.
    key: String,
    /// A new screen came up: the ring goes to its first tile (or where it was on it
    /// before) as soon as one is drawn, unless it's moved meanwhile.
    focus_pending: bool,
    /// Where the ring was when the screen changed.
    focus_from: Option<Id>,
    /// Where the ring was on each screen, for coming back to it.
    remembered: Vec<(String, Id)>,
    /// The screen's own tiles and buttons this frame, in drawing order (not the menu or
    /// the strip, which the ring is only moved to by the remote).
    drawn: Vec<Id>,
    /// The menu's item for the screen shown, where Left from the screen's edge goes.
    menu_on: Option<Id>,
    /// Last frame's scrolled page: where its content began on screen, and its view.
    page_top: f32,
    page_view: Option<Rect>,
}

fn state_id() -> Id {
    Id::unique("tv-screens")
}

fn state(ctx: &egui::Context) -> State {
    ctx.data(|d| d.get_temp::<State>(state_id())).unwrap_or_default()
}

fn set_state(ctx: &egui::Context, s: State) {
    ctx.data_mut(|d| d.insert_temp(state_id(), s));
}

/// A tile or button the ring can land on, noted for where a new screen starts it.
fn note(ui: &Ui, id: Id) {
    ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<State>(state_id()).drawn.push(id));
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Screen {
    Home,
    Search,
    Library,
    Playing,
    Settings,
    /// An album, playlist or artist (or another page opened from one).
    Page,
}

fn screen(app: &App, s: &State) -> Screen {
    if app.np_open && app.current().is_some() {
        Screen::Playing
    } else if app.settings_open {
        Screen::Settings
    } else if s.search_blank {
        Screen::Search
    } else {
        match app.page {
            Page::Home => Screen::Home,
            Page::Search(_) => Screen::Search,
            Page::Library(_) => Screen::Library,
            _ => Screen::Page,
        }
    }
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
/// Back on the remote, before the app's own handling: closes Playing's Lyrics or Up
/// next, and the blank Search. Whether it did.
pub(super) fn back(app: &mut App, ctx: &egui::Context) -> bool {
    let mut s = state(ctx);
    let took = if app.np_open && s.sub != Sub::None {
        s.sub = Sub::None;
        true
    } else if s.search_blank && !app.np_open && !app.settings_open {
        s.search_blank = false;
        true
    } else {
        false
    };
    set_state(ctx, s);
    took
}

/// The whole window on a TV.
pub(super) fn ui(app: &mut App, ui: &mut Ui, screen_rect: Rect, now: f64) {
    let ctx = ui.ctx().clone();
    let mut s = state(&ctx);
    s.drawn.clear();
    s.menu_on = None;
    // Another page opened (a tile, Back): the blank Search is left.
    if s.search_blank && !matches!(app.page, Page::Home | Page::Search(_) | Page::Library(_)) {
        s.search_blank = false;
    }
    if !app.np_open {
        s.sub = Sub::None;
    }
    let shown = screen(app, &s);
    let key = format!("{shown:?}|{:?}|{:?}", app.page, s.sub);
    if key != s.key {
        s.key = key.clone();
        s.focus_pending = true;
        s.focus_from = ctx.memory(|m| m.focused());
    }
    set_state(&ctx, s);

    super::shell::background_full(app, ui, screen_rect, now);
    if shown == Screen::Playing {
        playing_backdrop(app, ui, screen_rect, now);
    }
    let rail = Rect::from_min_size(screen_rect.min, vec2(RAIL_W, screen_rect.height()));
    let content = Rect::from_min_max(pos2(rail.right(), screen_rect.top()), screen_rect.max);
    // The rail's panel, a shade over the background.
    ui.painter().rect_filled(rail, 0.0, theme::shade(0.35));
    menu(app, &mut ui.new_child(egui::UiBuilder::new().max_rect(rail.shrink2(vec2(14.0, 22.0)))), shown);

    let strip = app.current().is_some() && shown != Screen::Playing;
    let page_rect = if strip { content.with_max_y(content.bottom() - STRIP_H) } else { content };
    let mut page = ui.new_child(egui::UiBuilder::new().max_rect(page_rect.shrink2(vec2(28.0, 0.0))).id_salt(("tv-page", &key)));
    page.set_clip_rect(page_rect);
    match shown {
        Screen::Playing => playing(app, &mut page, now),
        Screen::Settings => settings(app, &mut page),
        _ => scrolled(app, &mut page, shown, now),
    }
    if strip {
        now_strip(app, ui, Rect::from_min_max(pos2(content.left(), page_rect.bottom()), content.max));
    }

    // A new screen: the ring goes where it was on it before, else to its first tile.
    let mut s = state(&ctx);
    if let Some(to) = s.menu_on {
        left_to_menu(&ctx, content.left() + 60.0, &s.drawn, to);
    }
    let focused = ctx.memory(|m| m.focused());
    if s.focus_pending && focused.is_some() && focused != s.focus_from {
        // Moved by the remote while the screen loaded: it stays.
        s.focus_pending = false;
    } else if s.focus_pending
        && let Some(first) = s.drawn.first().copied()
    {
        let back_to = s.remembered.iter().find(|(k, _)| *k == s.key).map(|&(_, id)| id).filter(|id| s.drawn.contains(id));
        ctx.memory_mut(|m| m.request_focus(back_to.unwrap_or(first)));
        s.focus_pending = false;
    } else if let Some(f) = focused.filter(|f| s.drawn.contains(f)) {
        let key = s.key.clone();
        s.remembered.retain(|(k, _)| *k != key);
        s.remembered.push((key, f));
        // A handful of screens is plenty to come back through.
        if s.remembered.len() > 24 {
            s.remembered.remove(0);
        }
    }
    set_state(&ctx, s);
}

/// Left from a tile or button at the screen's left edge goes to the menu, however far
/// down the screen it is (the menu's items are all at its top; straight left of a low
/// row there's nothing for the ring to go to). Where there is something further left on
/// the screen (a row scrolled along), the ring goes there instead, as egui moves it.
fn left_to_menu(ctx: &egui::Context, edge: f32, drawn: &[Id], to: Id) {
    if !ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
        return;
    }
    let Some(f) = ctx.memory(|m| m.focused()) else { return };
    if drawn.contains(&f) && ctx.read_response(f).is_some_and(|r| r.rect.left() < edge) {
        ctx.memory_mut(|m| m.request_focus(to));
    }
}

/// The app's smiley badge, as on its icon and TV banner.
fn mark(ui: &Ui, r: Rect) {
    let p = ui.painter();
    let k = r.width() / 180.0;
    let at = |x: f32, y: f32| pos2(r.left() + x * k, r.top() + y * k);
    p.rect_filled(r, 40.0 * k, Color32::from_rgb(0xf2, 0x1d, 0x1d));
    p.circle_filled(at(66.0, 50.0), 10.5 * k, Color32::WHITE);
    p.circle_filled(at(114.0, 50.0), 10.5 * k, Color32::WHITE);
    let smile = egui::epaint::QuadraticBezierShape::from_points_stroke(
        [at(56.0, 76.0), at(90.0, 108.0), at(124.0, 76.0)],
        false,
        Color32::TRANSPARENT,
        egui::Stroke::new(12.0 * k, Color32::WHITE),
    );
    p.add(smile);
}

/// The menu down the left.
fn menu(app: &mut App, ui: &mut Ui, shown: Screen) {
    ui.add_space(4.0);
    let (logo, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    mark(ui, Rect::from_center_size(pos2(logo.left() + 20.0, logo.center().y), vec2(36.0, 27.6)));
    ui.painter().text(pos2(logo.left() + 48.0, logo.center().y), Align2::LEFT_CENTER, "YT Music", theme::semibold(19.0), theme::text());
    ui.add_space(18.0);
    let items = [
        (Screen::Home, icon::HOUSE, crate::tr!("tv-home")),
        (Screen::Search, icon::SEARCH, crate::tr!("tv-search")),
        (Screen::Library, icon::LIBRARY, crate::tr!("tv-library")),
        (Screen::Playing, icon::DISC_3, crate::tr!("tv-playing")),
        (Screen::Settings, icon::SETTINGS, crate::tr!("tv-settings")),
    ];
    for (target, glyph, label) in items {
        if target == Screen::Settings {
            // Settings at the foot, apart from the places.
            let room = ui.available_height() - 46.0;
            if room > 0.0 {
                ui.add_space(room);
            }
        }
        let on = shown == target || (target == Screen::Library && shown == Screen::Page && matches!(app.page, Page::Album(_) | Page::Playlist(_)));
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
        let resp = named(resp, label);
        if on || resp.has_focus() {
            ui.painter().rect_filled(rect, 10.0, theme::glass(if resp.has_focus() { 0.16 } else { 0.08 }));
        }
        if on {
            let ctx = ui.ctx().clone();
            ctx.data_mut(|d| d.get_temp_mut_or_default::<State>(state_id()).menu_on = Some(resp.id));
        }
        let color = if on || resp.has_focus() { theme::text() } else { theme::text_dim() };
        widgets::icon_at(ui, pos2(rect.left() + 20.0, rect.center().y), glyph, 18.0, color);
        ui.painter().text(pos2(rect.left() + 42.0, rect.center().y), Align2::LEFT_CENTER, label, theme::semibold(15.0), color);
        if resp.clicked() {
            open(app, ui.ctx(), target);
        }
        ui.add_space(4.0);
    }
}

fn open(app: &mut App, ctx: &egui::Context, target: Screen) {
    let mut s = state(ctx);
    s.search_blank = false;
    s.sub = Sub::None;
    match target {
        Screen::Home => app.go(Page::Home),
        Screen::Search => {
            // The last search's results, or the box alone.
            if matches!(app.page, Page::Search(_)) {
                app.np_open = false;
                app.settings_open = false;
            } else {
                app.np_open = false;
                app.settings_open = false;
                s.search_blank = true;
            }
        }
        Screen::Library => app.go(Page::Library(LibTab::Playlists)),
        Screen::Playing => {
            if app.current().is_some() {
                app.settings_open = false;
                app.actions.push(Action::OpenNowPlaying(true));
            }
        }
        Screen::Settings => app.go(Page::Settings),
        Screen::Page => {}
    }
    set_state(ctx, s);
}

/// Home, Search, Library and the pages opened from them: rows, scrolled up and down.
fn scrolled(app: &mut App, ui: &mut Ui, shown: Screen, now: f64) {
    let mut acts = Vec::new();
    // The ring on something in the page's top half: the page all the way up, so its
    // head (a playlist's cover and name, Home's first row's title) isn't cut off.
    let ctx = ui.ctx().clone();
    let s = state(&ctx);
    let near_top = ctx.memory(|m| m.focused()).and_then(|f| ctx.read_response(f)).is_some_and(|r| {
        s.page_view.is_some_and(|v| v.contains(r.rect.center()) && r.rect.top() - s.page_top < v.height() * 0.5)
    });
    let mut area = egui::ScrollArea::vertical();
    if near_top {
        area = area.vertical_scroll_offset(0.0);
    }
    let out = area
        .id_salt(("tv-scroll", &app.page, shown == Screen::Search))
        .auto_shrink(false)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.add_space(26.0);
            match shown {
                Screen::Home => home(app, ui, &mut acts),
                Screen::Search => search(app, ui, &mut acts),
                Screen::Library => library(app, ui, &mut acts),
                _ => match app.page.clone() {
                    Page::Album(id) | Page::Playlist(id) => collection(app, ui, &id, &mut acts),
                    Page::Artist(id) => artist(app, ui, &id, &mut acts),
                    // Anything else (Explore, a mood, Listen together) as the other layouts show it.
                    _ => super::pages::page(app, ui, now),
                },
            }
            ui.add_space(40.0);
        });
    app.actions.extend(acts);
    let mut s = state(&ctx);
    s.page_top = out.inner_rect.top() - out.state.clamped_offset().y;
    s.page_view = Some(out.inner_rect);
    set_state(&ctx, s);
    // Home goes on as it's scrolled down: the next shelves once near the end.
    if shown == Screen::Home {
        let remaining = out.content_size.y - (out.state.clamped_offset().y + out.inner_rect.height());
        if let Some(h) = &mut app.home {
            if h.loading_more.is_some_and(|t| now - t > 20.0) {
                h.loading_more = None;
            }
            if remaining < 400.0
                && h.loading_more.is_none()
                && let Some(token) = h.continuation.clone()
            {
                h.loading_more = Some(now);
                app.backend.request(crate::backend::Req::HomeMore(token));
            }
        }
    }
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(18.0);
    ui.label(egui::RichText::new(text).font(theme::semibold(20.0)).color(theme::text()));
    ui.add_space(10.0);
}

fn quiet(ui: &mut Ui, text: &str) {
    ui.add_space(30.0);
    ui.label(egui::RichText::new(text).font(theme::regular(16.0)).color(theme::text_dim()));
}

/// A row of tiles, scrolled sideways as the ring moves along it.
fn row(ui: &mut Ui, title: &str, salt: impl std::hash::Hash + std::fmt::Debug, add: impl FnOnce(&mut Ui)) {
    heading(ui, title);
    egui::ScrollArea::horizontal()
        .id_salt(salt)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                add(ui);
                ui.add_space(8.0);
            });
        });
}

/// A cover with its title and a line under it.
fn tile(ui: &mut Ui, thumbs: &[Thumb], title: &str, sub: &str, round: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(TILE, TILE + 46.0), Sense::click());
    note(ui, resp.id);
    if ui.is_rect_visible(rect) {
        let img = Rect::from_min_size(rect.min, egui::Vec2::splat(TILE));
        let radius = if round { TILE / 2.0 } else { 10.0 };
        if thumbs.is_empty() {
            ui.painter().rect_filled(img, radius, theme::glass(0.08));
            widgets::icon_at(ui, img.center(), icon::MUSIC, 30.0, theme::text_faint());
        } else {
            paint_cover(ui, img, thumbs, radius, 1.0);
        }
        // Not where the ring is: a little dimmer, so the tile it's on stands out.
        if !resp.has_focus() {
            ui.painter().rect_filled(img, radius, theme::shade(0.12));
        }
        let t = widgets::galley_wrapped(ui, title, theme::semibold(14.0), theme::text(), TILE, 1);
        ui.painter().galley(pos2(rect.left(), img.bottom() + 8.0), t, theme::text());
        let s = widgets::galley_wrapped(ui, sub, theme::regular(12.0), theme::text_dim(), TILE, 1);
        ui.painter().galley(pos2(rect.left(), img.bottom() + 27.0), s, theme::text_dim());
    }
    named(resp, title)
}

fn artists(t: &Track) -> String {
    t.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
}

fn card_tiles(ui: &mut Ui, cards: &[Card], acts: &mut Vec<Action>) {
    for c in cards {
        if tile(ui, &c.thumbs, &c.title, &c.subtitle, c.round).clicked() {
            acts.push(Action::Open(c.target.clone()));
        }
    }
}

/// Songs as tiles: OK plays from that one on.
fn song_tiles(ui: &mut Ui, tracks: &[Track], acts: &mut Vec<Action>) {
    for (i, t) in tracks.iter().enumerate() {
        if tile(ui, &t.thumbs, &t.title, &artists(t), false).clicked() {
            acts.push(Action::Play(tracks.to_vec(), i));
        }
    }
}

fn home(app: &mut App, ui: &mut Ui, acts: &mut Vec<Action>) {
    let Some(h) = &app.home else {
        quiet(ui, crate::tr!("tv-loading"));
        return;
    };
    if h.shelves.is_empty() {
        quiet(ui, if app.home_loading { crate::tr!("tv-loading") } else { crate::tr!("nav-empty") });
    }
    for (i, s) in h.shelves.iter().enumerate() {
        match &s.kind {
            ShelfKind::Cards(cards) if !cards.is_empty() => row(ui, &s.title, ("tv-home", i, &s.title), |ui| card_tiles(ui, cards, acts)),
            ShelfKind::Songs { tracks, .. } if !tracks.is_empty() => row(ui, &s.title, ("tv-home", i, &s.title), |ui| song_tiles(ui, tracks, acts)),
            _ => {}
        }
    }
}

fn search(app: &mut App, ui: &mut Ui, acts: &mut Vec<Action>) {
    // The box: the ring passes over it; OK on it brings up the TV's keyboard, and the
    // keyboard's Enter searches.
    let edit = egui::TextEdit::singleline(&mut app.search_text)
        .hint_text(crate::tr!("tv-search-hint"))
        .font(theme::regular(20.0))
        .margin(vec2(16.0, 12.0))
        .desired_width(ui.available_width().min(620.0));
    let resp = ui.add(edit);
    note(ui, resp.id);
    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        let q = app.search_text.trim().to_owned();
        if !q.is_empty() {
            let mut s = state(ui.ctx());
            s.search_blank = false;
            set_state(ui.ctx(), s);
            app.go(Page::Search(q));
        }
    }
    let Page::Search(q) = &app.page else { return };
    if state(ui.ctx()).search_blank {
        return;
    }
    let Some(r) = app.search.as_ref().filter(|r| &r.query == q) else {
        quiet(ui, crate::tr!("tv-loading"));
        return;
    };
    let mut any = false;
    if !r.tracks.is_empty() {
        any = true;
        row(ui, crate::tr!("tv-songs"), "tv-search-songs", |ui| song_tiles(ui, &r.tracks, acts));
    }
    for (title, cards, salt) in [
        (crate::tr!("nav-artists"), &r.artists, "tv-search-artists"),
        (crate::tr!("nav-albums"), &r.albums, "tv-search-albums"),
        (crate::tr!("nav-playlists"), &r.playlists, "tv-search-playlists"),
        (crate::tr!("nav-community-playlists"), &r.community, "tv-search-community"),
    ] {
        if !cards.is_empty() {
            any = true;
            row(ui, title, salt, |ui| card_tiles(ui, cards, acts));
        }
    }
    if !r.videos.is_empty() {
        any = true;
        row(ui, crate::tr!("tv-videos"), "tv-search-videos", |ui| song_tiles(ui, &r.videos, acts));
    }
    if !any {
        quiet(ui, crate::tr!("tv-no-results"));
    }
}

fn library(app: &mut App, ui: &mut Ui, acts: &mut Vec<Action>) {
    if !app.logged_in {
        quiet(ui, crate::tr!("nav-sign-in-playlists"));
        ui.add_space(16.0);
        if big_button(ui, crate::tr!("nav-sign-in"), Some(icon::USER), true).clicked() {
            app.start_sign_in(ui.ctx());
        }
        return;
    }
    let Some(l) = &app.library else {
        quiet(ui, crate::tr!("tv-loading"));
        return;
    };
    for (title, cards, salt) in [
        (crate::tr!("nav-playlists"), &l.playlists, "tv-lib-playlists"),
        (crate::tr!("nav-albums"), &l.albums, "tv-lib-albums"),
        (crate::tr!("nav-artists"), &l.artists, "tv-lib-artists"),
        (crate::tr!("nav-podcasts"), &l.podcasts, "tv-lib-podcasts"),
    ] {
        if !cards.is_empty() {
            row(ui, title, salt, |ui| card_tiles(ui, cards, acts));
        }
    }
    if l.playlists.is_empty() && l.albums.is_empty() && l.artists.is_empty() {
        quiet(ui, crate::tr!("nav-empty"));
    }
}

/// A big rounded button with a label (and an icon before it).
fn big_button_width(ui: &Ui, label: &str, glyph: Option<char>) -> f32 {
    ui.fonts_mut(|f| f.layout_no_wrap(label.to_owned(), theme::semibold(16.0), Color32::WHITE).size().x) + if glyph.is_some() { 64.0 } else { 44.0 }
}

fn big_button(ui: &mut Ui, label: &str, glyph: Option<char>, primary: bool) -> Response {
    let font = theme::semibold(16.0);
    let w = big_button_width(ui, label, glyph);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click());
    let resp = named(resp, label);
    note(ui, resp.id);
    let (fill, ink) = if primary { (theme::text(), theme::on_fill(theme::text())) } else { (theme::glass(if resp.has_focus() { 0.2 } else { 0.1 }), theme::text()) };
    ui.painter().rect_filled(rect, 23.0, fill);
    let mut x = rect.left() + 22.0;
    if let Some(g) = glyph {
        widgets::icon_at(ui, pos2(x + 8.0, rect.center().y), g, 18.0, ink);
        x += 24.0;
    }
    ui.painter().text(pos2(x, rect.center().y), Align2::LEFT_CENTER, label, font, ink);
    resp
}

/// The head of an album, playlist or artist: its picture, name, a line under it and
/// its buttons.
fn page_head(ui: &mut Ui, thumbs: &[Thumb], round: bool, title: &str, sub: &str, buttons: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let side = 168.0;
        let (img, _) = ui.allocate_exact_size(egui::Vec2::splat(side), Sense::hover());
        paint_cover(ui, img, thumbs, if round { side / 2.0 } else { 12.0 }, 1.0);
        ui.add_space(24.0);
        ui.vertical(|ui| {
            ui.add_space(14.0);
            let t = widgets::galley_wrapped(ui, title, theme::semibold(30.0), theme::text(), ui.available_width(), 2);
            ui.label(t);
            ui.add_space(4.0);
            let s = widgets::galley_wrapped(ui, sub, theme::regular(15.0), theme::text_dim(), ui.available_width(), 2);
            ui.label(s);
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                buttons(ui);
            });
        });
    });
}

/// Songs one under the other, each a wide row: OK plays from that one on.
fn song_rows(ui: &mut Ui, tracks: &[Track], acts: &mut Vec<Action>, numbered: bool) {
    let w = ui.available_width();
    for (i, t) in tracks.iter().enumerate() {
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 52.0), Sense::click());
        let resp = named(resp, &t.title);
        note(ui, resp.id);
        if ui.is_rect_visible(rect) {
            if resp.has_focus() {
                ui.painter().rect_filled(rect, 10.0, theme::glass(0.12));
            }
            let mut x = rect.left() + 12.0;
            if numbered {
                ui.painter().text(pos2(x + 14.0, rect.center().y), Align2::CENTER_CENTER, (i + 1).to_string(), theme::regular(14.0), theme::text_dim());
                x += 40.0;
            }
            let art = Rect::from_min_size(pos2(x, rect.center().y - 19.0), egui::Vec2::splat(38.0));
            paint_cover(ui, art, &t.thumbs, 6.0, 1.0);
            x += 54.0;
            let time_w = 60.0;
            let text_w = (rect.right() - x - time_w - 12.0).max(10.0);
            let title = widgets::galley_wrapped(ui, &t.title, theme::semibold(15.0), theme::text(), text_w, 1);
            ui.painter().galley(pos2(x, rect.center().y - 18.0), title, theme::text());
            let by = widgets::galley_wrapped(ui, &artists(t), theme::regular(13.0), theme::text_dim(), text_w, 1);
            ui.painter().galley(pos2(x, rect.center().y + 2.0), by, theme::text_dim());
            if let Some(d) = t.duration {
                ui.painter().text(pos2(rect.right() - 14.0, rect.center().y), Align2::RIGHT_CENTER, fmt_time(d), theme::regular(13.0), theme::text_dim());
            }
        }
        if resp.clicked() {
            acts.push(Action::Play(tracks.to_vec(), i));
        }
    }
}

fn collection(app: &mut App, ui: &mut Ui, id: &str, acts: &mut Vec<Action>) {
    let Some(o) = app.lists.get(id) else {
        quiet(ui, crate::tr!("tv-loading"));
        return;
    };
    let c = &o.c;
    let target = if c.is_album { Target::Album(c.id.clone()) } else { Target::Playlist(c.id.clone()) };
    let tracks = c.tracks.clone();
    page_head(ui, &c.thumbs, false, &c.title, &c.subtitle, |ui| {
        if !tracks.is_empty() {
            if big_button(ui, crate::tr!("tv-play"), Some(icon::PLAY), true).clicked() {
                acts.push(Action::PlayCollection(target.clone(), false));
            }
            if big_button(ui, crate::tr!("tv-shuffle"), Some(icon::SHUFFLE), false).clicked() {
                acts.push(Action::Shuffle(tracks.clone()));
            }
        }
    });
    ui.add_space(22.0);
    if tracks.is_empty() {
        quiet(ui, if app.lists.loading(id) { crate::tr!("tv-loading") } else { crate::tr!("nav-empty") });
    }
    song_rows(ui, &tracks, acts, c.is_album);
}

fn artist(app: &mut App, ui: &mut Ui, id: &str, acts: &mut Vec<Action>) {
    let Some(a) = app.artist.as_ref().filter(|a| a.id == id) else {
        quiet(ui, crate::tr!("tv-loading"));
        return;
    };
    let sub = a.subscribers.map(|n| crate::tr!("tv-subscribers", count = n as i64)).unwrap_or_default();
    let top = a.top.clone();
    page_head(ui, &a.banner, true, &a.name, &sub, |ui| {
        if !top.is_empty() {
            if big_button(ui, crate::tr!("tv-play"), Some(icon::PLAY), true).clicked() {
                acts.push(Action::Play(top.clone(), 0));
            }
            if big_button(ui, crate::tr!("tv-shuffle"), Some(icon::SHUFFLE), false).clicked() {
                acts.push(Action::Shuffle(top.clone()));
            }
        }
    });
    if !top.is_empty() {
        heading(ui, crate::tr!("tv-top-songs"));
        song_rows(ui, &top[..top.len().min(5)], acts, false);
    }
    for (i, shelf) in a.releases.iter().enumerate() {
        if !shelf.cards.is_empty() {
            row(ui, &shelf.title, ("tv-artist-releases", i), |ui| card_tiles(ui, &shelf.cards, acts));
        }
    }
    for (title, cards, salt) in [
        (crate::tr!("tv-videos"), &a.videos, "tv-artist-videos"),
        (crate::tr!("nav-playlists"), &a.playlists, "tv-artist-playlists"),
        (crate::tr!("tv-fans-also-like"), &a.similar, "tv-artist-similar"),
    ] {
        if !cards.is_empty() {
            row(ui, title, salt, |ui| card_tiles(ui, cards, acts));
        }
    }
}

/// What plays, along the bottom of every screen but Playing: OK on it opens Playing.
fn now_strip(app: &mut App, ui: &mut Ui, rect: Rect) {
    let Some(t) = app.current().cloned() else { return };
    let resp = named(ui.interact(rect, Id::unique("tv-now-strip"), Sense::click()), crate::tr!("tv-playing"));
    ui.painter().rect_filled(rect, 0.0, theme::shade(if resp.has_focus() { 0.55 } else { 0.4 }));
    let status = app.audio.status.clone();
    let total = status.duration().map(|d| d.as_secs_f32()).or(t.duration.map(|d| d as f32)).unwrap_or(0.0);
    let pos = status.position_smooth().as_secs_f32().min(total.max(0.0));
    if total > 0.0 {
        let line = Rect::from_min_size(rect.min, vec2(rect.width(), 3.0));
        ui.painter().rect_filled(line, 0.0, theme::glass(0.12));
        ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(rect.width() * (pos / total).clamp(0.0, 1.0), 3.0)), 0.0, app.accent_color());
    }
    let art = Rect::from_min_size(pos2(rect.left() + 28.0, rect.center().y - 22.0), egui::Vec2::splat(44.0));
    paint_cover(ui, art, &t.thumbs, 6.0, 1.0);
    let x = art.right() + 14.0;
    let w = (rect.right() - x - 80.0).max(10.0);
    let title = widgets::galley_wrapped(ui, &t.title, theme::semibold(15.0), theme::text(), w, 1);
    ui.painter().galley(pos2(x, rect.center().y - 18.0), title, theme::text());
    let by = widgets::galley_wrapped(ui, &artists(&t), theme::regular(13.0), theme::text_dim(), w, 1);
    ui.painter().galley(pos2(x, rect.center().y + 2.0), by, theme::text_dim());
    widgets::play_pause_glyph(ui, pos2(rect.right() - 40.0, rect.center().y), 9.0, theme::text(), app.playing());
    if resp.clicked() {
        app.actions.push(Action::OpenNowPlaying(true));
    }
}

/// A round button with a glyph, for Playing's controls.
fn round_button(ui: &mut Ui, center: egui::Pos2, r: f32, name: &str, paint: impl FnOnce(&Ui, egui::Pos2, Color32)) -> Response {
    let rect = Rect::from_center_size(center, egui::Vec2::splat(2.0 * r));
    let resp = named(ui.interact(rect, ui.scope_id().with(("tv-round", name)), Sense::click()), name);
    note(ui, resp.id);
    let fill = if resp.has_focus() { theme::text() } else { theme::glass(0.12) };
    ui.painter().circle_filled(center, r, fill);
    paint(ui, center, if resp.has_focus() { theme::on_fill(theme::text()) } else { theme::text() });
    resp
}

/// Playing's background: the now-playing view's own (your theme's cover, still or
/// moving), over the whole screen, the menu's shade on top of it.
pub(super) fn playing_backdrop(app: &mut App, ui: &mut Ui, screen_rect: Rect, now: f64) {
    super::nowplaying::backdrop(app, ui, screen_rect, screen_rect, now, None);
}

fn set_sub(ctx: &egui::Context, sub: Sub) {
    let mut s = state(ctx);
    s.sub = sub;
    set_state(ctx, s);
}

/// The cover with the song under it, down the left of Lyrics, Up next and Play on. The
/// room left beside it.
fn side(ui: &mut Ui, t: &Track, area: Rect, heading: Option<&str>) -> Rect {
    let w = (area.width() * 0.34).min(area.height() - 110.0);
    let cover = Rect::from_min_size(pos2(area.left(), area.center().y - (w + 70.0) / 2.0), egui::Vec2::splat(w));
    widgets::soft_shadow(ui, cover, 12.0, 28.0, 0.5);
    paint_cover(ui, cover, &t.thumbs, 12.0, 1.0);
    let title = widgets::galley_wrapped(ui, &t.title, theme::semibold(19.0), theme::text(), w, 2);
    let th = title.size().y;
    ui.painter().galley(pos2(cover.left(), cover.bottom() + 14.0), title, theme::text());
    let by = widgets::galley_wrapped(ui, &artists(t), theme::regular(14.0), theme::text_dim(), w, 1);
    ui.painter().galley(pos2(cover.left(), cover.bottom() + 18.0 + th), by, theme::text_dim());
    let right = Rect::from_min_max(pos2(cover.right() + 44.0, area.top()), area.max);
    let Some(heading) = heading else { return right };
    ui.painter().text(right.left_top(), Align2::LEFT_TOP, heading, theme::semibold(22.0), theme::text());
    right.with_min_y(right.top() + 44.0)
}

/// Playing: the cover, the song, the time, and big controls; Lyrics, Up next and Play on
/// each open their own screen, the cover still beside them.
fn playing(app: &mut App, ui: &mut Ui, now: f64) {
    let Some(t) = app.current().cloned() else { return };
    let sub = state(ui.ctx()).sub;
    let area = ui.max_rect().shrink2(vec2(10.0, 34.0));
    match sub {
        Sub::Lyrics => {
            let right = side(ui, &t, area, Some(crate::tr!("tv-lyrics")));
            // Nothing to press here: Back returns to Playing.
            let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(right));
            panel.set_clip_rect(right.expand2(vec2(0.0, 30.0)).intersect(ui.clip_rect()));
            super::nowplaying::lyrics_panel(app, &mut panel, right, now, false);
            return;
        }
        Sub::UpNext => {
            // The queue has its own title.
            let right = side(ui, &t, area, None);
            let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(right));
            panel.set_clip_rect(right);
            super::shell::queue_drawer(app, &mut panel);
            return;
        }
        Sub::PlayOn => {
            let right = side(ui, &t, area, Some(crate::tr!("tv-play-on")));
            let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(right));
            panel.set_clip_rect(right);
            let mut pick = None;
            egui::ScrollArea::vertical().id_salt("tv-play-on").auto_shrink(false).show(&mut panel, |ui| {
                ui.set_max_width(ui.available_width().min(520.0));
                super::pages::play_on_list(app, ui, &mut pick);
            });
            super::pages::play_on_pick(app, pick);
            return;
        }
        Sub::None => {}
    }
    let side_len = (area.height() - 10.0).min(area.width() * 0.42).max(120.0);
    let cover = Rect::from_min_size(pos2(area.left(), area.center().y - side_len / 2.0), egui::Vec2::splat(side_len));
    widgets::soft_shadow(ui, cover, 16.0, 40.0, 0.55);
    paint_cover(ui, cover, &t.thumbs, 16.0, 1.0);
    let x = cover.right() + 48.0;
    let w = (area.right() - x).max(60.0);
    let title = widgets::galley_wrapped(ui, &t.title, theme::semibold(34.0), theme::text(), w, 2);
    let by = widgets::galley_wrapped(ui, &artists(&t), theme::regular(19.0), theme::text_dim(), w, 1);
    let album = t.album.as_ref().map(|a| widgets::galley_wrapped(ui, &a.name, theme::regular(15.0), theme::text_faint(), w, 1));
    // The words, the time and the buttons as one block, centered beside the cover, all
    // in the title's column: from its left edge to the progress line's right end.
    let block = title.size().y + 8.0 + by.size().y + album.as_ref().map_or(0.0, |g| 4.0 + g.size().y) + 34.0 + 40.0 + 36.0 + 72.0 + 24.0 + 46.0;
    let mut y = cover.center().y - block / 2.0;
    let th = title.size().y;
    ui.painter().galley(pos2(x, y), title, theme::text());
    y += th + 8.0;
    let bh = by.size().y;
    ui.painter().galley(pos2(x, y), by, theme::text_dim());
    y += bh;
    if let Some(g) = album {
        let h = g.size().y;
        ui.painter().galley(pos2(x, y + 4.0), g, theme::text_faint());
        y += 4.0 + h;
    }
    y += 34.0;
    // The time: a line, and how far in of how long.
    let status = app.audio.status.clone();
    let total = status.duration().map(|d| d.as_secs_f32()).or(t.duration.map(|d| d as f32)).unwrap_or(0.0);
    let pos = status.position_smooth().as_secs_f32().min(total.max(0.0));
    let line = Rect::from_min_size(pos2(x, y), vec2(w, 5.0));
    ui.painter().rect_filled(line, 2.5, theme::glass(0.18));
    if total > 0.0 {
        let done = w * (pos / total).clamp(0.0, 1.0);
        ui.painter().rect_filled(Rect::from_min_size(line.min, vec2(done, 5.0)), 2.5, theme::text());
        ui.painter().circle_filled(pos2(x + done, line.center().y), 6.0, theme::text());
    }
    ui.painter().text(pos2(x, y + 14.0), Align2::LEFT_TOP, fmt_time(pos as u32), theme::regular(13.0), theme::text_dim());
    ui.painter().text(pos2(x + w, y + 14.0), Align2::RIGHT_TOP, fmt_time(total as u32), theme::regular(13.0), theme::text_dim());
    y += 40.0 + 36.0 + 36.0;
    // ♡ at the column's left edge, ⏮ ▶ ⏭ centered under the line, Play on at its right
    // edge. The play button is where the ring starts.
    let playing = app.playing();
    let play_name = if playing { crate::tr!("tv-pause") } else { crate::tr!("tv-play") };
    let play_c = pos2(x + w / 2.0, y);
    if round_button(ui, play_c, 36.0, play_name, |ui, c, ink| widgets::play_pause_glyph(ui, c, 15.0, ink, playing)).clicked() {
        app.toggle();
    }
    if round_button(ui, play_c - vec2(84.0, 0.0), 26.0, crate::tr!("tv-previous"), |ui, c, ink| widgets::icon_at(ui, c, icon::SKIP_BACK, 20.0, ink)).clicked() {
        app.prev();
    }
    if round_button(ui, play_c + vec2(84.0, 0.0), 26.0, crate::tr!("tv-next"), |ui, c, ink| widgets::icon_at(ui, c, icon::SKIP_FORWARD, 20.0, ink)).clicked() {
        app.next();
    }
    let liked = app.heard_liked();
    let accent = app.accent_color();
    let like_name = if liked { crate::tr!("tv-liked") } else { crate::tr!("tv-like") };
    if round_button(ui, pos2(x + 24.0, y), 24.0, like_name, |ui, c, ink| widgets::heart(ui, c, 19.0, if liked { 1.0 } else { 0.0 }, if liked { accent } else { ink }, accent)).clicked()
        && let Some(a) = app.heard_like_action(!liked)
    {
        app.actions.push(a);
    }
    // Another of your devices playing: lit, with the cast icon, as on the phone's bar.
    let away = app.connect.elsewhere();
    let out_glyph = if away { icon::CAST } else { icon::MONITOR_SPEAKER };
    if round_button(ui, pos2(x + w - 24.0, y), 24.0, crate::tr!("tv-play-on"), |ui, c, ink| widgets::icon_at(ui, c, out_glyph, 18.0, if away { accent } else { ink })).clicked() {
        super::pages::play_on_opened(app, ui.ctx());
        set_sub(ui.ctx(), Sub::PlayOn);
    }
    // The play button is drawn first among them: a new Playing starts the ring there.
    {
        let ctx = ui.ctx().clone();
        let play_id = ui.scope_id().with(("tv-round", play_name));
        let mut s = state(&ctx);
        if let Some(i) = s.drawn.iter().position(|id| *id == play_id) {
            let id = s.drawn.remove(i);
            s.drawn.insert(0, id);
        }
        set_state(&ctx, s);
    }
    y += 36.0 + 24.0 + 23.0;
    // Lyrics and Up next, centered under the controls.
    let gap = 12.0;
    let pills = [(crate::tr!("tv-lyrics"), icon::MIC_VOCAL, Sub::Lyrics), (crate::tr!("tv-up-next"), icon::LIST_MUSIC, Sub::UpNext)];
    let total_w = pills.iter().map(|(l, g, _)| big_button_width(ui, l, Some(*g))).sum::<f32>() + gap;
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(x + (w - total_w) / 2.0, y - 23.0), vec2(total_w + 4.0, 46.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    row.spacing_mut().item_spacing.x = gap;
    for (label, glyph, sub) in pills {
        if big_button(&mut row, label, Some(glyph), false).clicked() {
            set_sub(ui.ctx(), sub);
        }
    }
}

/// Settings: its categories down the left, the one the ring is on opened beside them.
fn settings(app: &mut App, ui: &mut Ui) {
    let area = ui.max_rect().shrink2(vec2(0.0, 26.0));
    let list = Rect::from_min_size(area.min, vec2(210.0, area.height()));
    let body = Rect::from_min_max(pos2(list.right() + 30.0, area.top()), area.max);
    let mut col = ui.new_child(egui::UiBuilder::new().max_rect(list));
    col.label(egui::RichText::new(crate::tr!("tv-settings")).font(theme::semibold(24.0)).color(theme::text()));
    col.add_space(14.0);
    egui::ScrollArea::vertical()
        .id_salt("tv-settings-list")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut col, |ui| {
            for tab in SettingsTab::ALL.into_iter().filter(|t| t.shown()) {
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                let label = tab.label();
                let resp = named(resp, label);
                note(ui, resp.id);
                let on = tab == app.settings_tab;
                if on || resp.has_focus() {
                    ui.painter().rect_filled(rect, 10.0, theme::glass(if resp.has_focus() { 0.16 } else { 0.08 }));
                }
                ui.painter().text(pos2(rect.left() + 14.0, rect.center().y), Align2::LEFT_CENTER, label, theme::semibold(15.0), if on || resp.has_focus() { theme::text() } else { theme::text_dim() });
                // Moving down the list shows each category; OK too.
                if (resp.gained_focus() || resp.clicked()) && !on {
                    app.settings_tab = tab;
                }
                ui.add_space(2.0);
            }
        });
    let mut page = ui.new_child(egui::UiBuilder::new().max_rect(body));
    page.set_clip_rect(body);
    egui::ScrollArea::vertical()
        .id_salt(("tv-settings-page", app.settings_tab.label()))
        .auto_shrink(false)
        .show(&mut page, |ui| {
            ui.set_max_width(ui.available_width().min(640.0));
            super::pages::settings_tab(app, ui, app.settings_tab);
            ui.add_space(40.0);
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, Modifiers, RawInput};

    const SCREEN: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(960.0, 540.0));

    /// A TV screen of the app's own parts: a menu of five down the left, and beside it
    /// four rows of eight tiles. The menu's ids, then the tiles' by row.
    fn frame(ctx: &egui::Context, time: f64, key: Option<Key>) -> (Vec<Id>, Vec<Vec<Id>>) {
        let (mut menu, mut tiles) = (Vec::new(), vec![Vec::new(); 4]);
        let events = key.map(|key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }).into_iter().collect();
        let raw = RawInput { screen_rect: Some(SCREEN), time: Some(time), events, ..Default::default() };
        ctx.data_mut(|d| d.remove::<State>(state_id()));
        ctx.run_ui(raw, |ui| {
            let rail = Rect::from_min_size(SCREEN.min, vec2(RAIL_W, SCREEN.height()));
            let mut m = ui.new_child(egui::UiBuilder::new().max_rect(rail.shrink2(vec2(14.0, 22.0))));
            for _ in 0..5 {
                menu.push(m.allocate_exact_size(vec2(m.available_width(), 42.0), Sense::click()).1.id);
                m.add_space(4.0);
            }
            let content = Rect::from_min_max(pos2(rail.right() + 28.0, 0.0), SCREEN.max);
            let mut page = ui.new_child(egui::UiBuilder::new().max_rect(content));
            egui::ScrollArea::vertical().id_salt("page").auto_shrink(false).show(&mut page, |ui| {
                for (r, ids) in tiles.iter_mut().enumerate() {
                    row(ui, &format!("Row {r}"), ("row", r), |ui| {
                        for i in 0..8 {
                            ids.push(tile(ui, &[], &format!("Tile {i}"), "", false).id);
                        }
                    });
                }
            });
            let drawn = state(ui.ctx()).drawn;
            left_to_menu(ui.ctx(), content.left() + 60.0, &drawn, menu[0]);
        })
        .textures_delta
        .clear();
        (menu, tiles)
    }

    #[test]
    fn the_remote_moves_along_rows_and_out_to_the_menu() {
        let ctx = egui::Context::default();
        ctx.options_mut(|o| o.dpad_navigation = true);
        let mut time = 0.0;
        let (menu, _) = frame(&ctx, time, None);
        ctx.memory_mut(|m| m.request_focus(menu[0]));
        let mut press = |key| {
            time += 0.2;
            frame(&ctx, time, Some(key));
            for _ in 0..4 {
                time += 1.0;
                frame(&ctx, time, None);
            }
            let ids = frame(&ctx, time, None);
            (ctx.memory(|m| m.focused()), ids)
        };
        let (f, (_, tiles)) = press(Key::ArrowRight);
        assert_eq!(f, Some(tiles[0][0]), "right from the menu, into the first row");
        press(Key::ArrowRight);
        let (f, (_, tiles)) = press(Key::ArrowRight);
        assert_eq!(f, Some(tiles[0][2]), "along it");
        let (f, (_, tiles)) = press(Key::ArrowDown);
        assert!(tiles[1].contains(&f.unwrap()), "down to the next row");
        let (f, (_, tiles)) = press(Key::ArrowDown);
        assert!(tiles[2].contains(&f.unwrap()), "and the next, scrolled into view");
        let rect = ctx.read_response(f.unwrap()).unwrap().rect;
        assert!(SCREEN.contains_rect(rect), "on screen: {rect:?}");
        for _ in 0..8 {
            press(Key::ArrowLeft);
        }
        let (f, (menu, tiles)) = press(Key::ArrowLeft);
        let at = tiles.iter().enumerate().find_map(|(r, row)| row.iter().position(|t| Some(*t) == f).map(|i| (r, i)));
        assert!(menu.contains(&f.unwrap()), "left past a row's start, out to the menu: on tile {at:?}, {:?}", ctx.read_response(f.unwrap()).map(|r| r.rect));
    }
}
