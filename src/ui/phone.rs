//! The phone layout (Android, a narrow upright screen): as YouTube Music's and Spotify's
//! phone apps. No sidebar: tabs along the bottom (Home, Explore, Library, Settings)
//! instead; a slim player bar above them (the cover, the song, ♡ ▶ ⏭, a line for how
//! far in it is; a tap opens now playing); and the top bar keeps back, search and the
//! account. A tablet, or the phone on its side, keeps the full layout.

use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Rect, Sense, Ui, pos2, vec2};

use super::widgets::{self, icon_at, named, paint_cover, text_at};
use super::{Action, App, LibTab, Page, Repeat};
use crate::theme::{self, icon};

static ON: AtomicBool = AtomicBool::new(false);

/// The phone layout's player bar height, points.
pub const BAR_H: f32 = 118.0;
/// The tabs' height, points.
pub const TABS_H: f32 = 58.0;

/// Whether the phone layout is on (as last worked out).
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Works out the layout for this frame: a screen narrower than 600 points (as the
/// screen's own scale has them, whatever the zoom) and taller than wide.
pub fn update(ctx: &egui::Context) {
    let size = ctx.content_rect().size() * ctx.zoom_factor();
    let phone = cfg!(target_os = "android") && size.x > 0.0 && size.x < 600.0 && size.y > size.x;
    ON.store(phone, Ordering::Relaxed);
}

/// The tabs along the bottom.
pub fn tabs(app: &mut App, ui: &mut Ui) {
    let r = ui.max_rect();
    let p = app.page.clone();
    let settings = app.settings_open;
    let items: [(char, &str, Page, bool); 4] = [
        (icon::HOUSE, crate::tr!("settings-home"), Page::Home, !settings && p == Page::Home),
        (icon::COMPASS, crate::tr!("nav-explore"), Page::Explore, !settings && matches!(p, Page::Explore | Page::Mood(_))),
        (icon::LIBRARY, crate::tr!("nav-library"), Page::Library(LibTab::Playlists), !settings && matches!(p, Page::Library(_))),
        (icon::SETTINGS, crate::tr!("settings-title"), Page::Settings, settings),
    ];
    let w = r.width() / items.len() as f32;
    // A pill behind the chosen tab's icon, sliding over to the next one chosen.
    if let Some(sel) = items.iter().position(|it| it.3) {
        let x = super::motion::spring_with(ui.ctx(), ui.id().with("phone-tab-pill"), sel as f32, 300.0, 26.0);
        let c = pos2(r.left() + (x + 0.5) * w, r.top() + 20.0);
        ui.painter().rect_filled(Rect::from_center_size(c, vec2(56.0, 30.0)), 15.0, theme::glass(0.12));
    }
    for (i, (glyph, label, page, selected)) in items.into_iter().enumerate() {
        let cell = Rect::from_min_size(pos2(r.left() + i as f32 * w, r.top()), vec2(w, r.height()));
        let resp = named(ui.interact(cell, ui.scope_id().with(("phone-tab", i)), Sense::click()), label);
        let fg = if selected { theme::text() } else { theme::text_dim() };
        // The icon tapped bounces.
        let kid = resp.id.with("kick");
        if resp.clicked() {
            super::motion::kick(ui.ctx(), kid);
        }
        let k = super::motion::kicked(ui.ctx(), kid);
        icon_at(ui, pos2(cell.center().x, cell.top() + 20.0 - 4.0 * k), glyph, 21.0 * (1.0 + 0.15 * k), fg);
        let font = if selected { theme::semibold(11.5) } else { theme::regular(11.5) };
        let g = ui.painter().layout_no_wrap(label.to_owned(), font, fg);
        ui.painter().galley(pos2(cell.center().x - g.size().x / 2.0, cell.top() + 36.0), g, fg);
        if resp.clicked() {
            app.actions.push(Action::Go(page));
        }
    }
}

/// The slim player bar.
pub fn player_bar(app: &mut App, ui: &mut Ui, now: f64) {
    let r = ui.max_rect();
    let status = app.audio.status.clone();
    let track = app.current().cloned();
    let total = status.duration().map(|d| d.as_secs_f32()).or(track.as_ref().and_then(|t| t.duration).map(|d| d as f32)).unwrap_or(0.0);
    let pos = status.position_smooth().as_secs_f32().min(total.max(0.0));

    // The whole bar opens now playing; its buttons take their own taps.
    let bar = named(ui.interact(r, ui.scope_id().with("phone-bar"), Sense::click()), crate::tr!("ui-now-playing"));
    if bar.clicked() && track.is_some() {
        app.actions.push(Action::OpenNowPlaying(true));
    }

    // How far in: a line along the top.
    if total > 0.0 {
        let line = Rect::from_min_size(r.min, vec2(r.width(), 2.0));
        ui.painter().rect_filled(line, 0.0, theme::glass(0.12));
        let done = Rect::from_min_size(r.min, vec2(r.width() * (pos / total).clamp(0.0, 1.0), 2.0));
        ui.painter().rect_filled(done, 0.0, app.accent_color());
        if app.playing() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    // A new song slides in from the side it was skipped to: the cover and words, on a
    // layer of their own shifted as a whole.
    let key = track.as_ref().map_or(String::new(), |t| t.id.clone());
    let (dx, alpha) = super::motion::song_slide(ui.ctx(), ui.id().with("phone-song-slide"), &key, 22.0);
    let layer = super::motion::shifted_layer(ui.ctx(), ui.layer_id(), ui.id().with("phone-song-layer"), dx);
    let mut song = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(r));
    song.set_clip_rect(ui.clip_rect());
    song.multiply_opacity(alpha);

    // Two rows: the song (cover, title, ♡) on top, the controls centred below.
    let pad = 12.0;
    let top_cy = r.top() + 32.0;
    let ctl_cy = r.bottom() - 30.0;
    let art = Rect::from_min_size(pos2(r.left() + pad, top_cy - 22.0), vec2(44.0, 44.0));
    {
    let ui = &mut song;
    match &track {
        Some(t) => paint_cover(ui, art, &t.thumbs, theme::thumb_radius(), 1.0),
        None => {
            ui.painter().rect_filled(art, theme::thumb_radius(), theme::glass_panel(0.08));
            icon_at(ui, art.center(), icon::MUSIC, 20.0, theme::text_faint());
        }
    }
    }

    let size = 44.0;
    let button = |ui: &mut Ui, c: egui::Pos2, id: &str, name: &str| {
        let rect = Rect::from_center_size(c, vec2(size, size));
        named(ui.interact(rect, ui.scope_id().with(("phone-bar-btn", id)), Sense::click()), name)
    };
    let has_song = track.is_some();

    // ♡ at the top right.
    let like_c = pos2(r.right() - pad - size / 2.0 + 4.0, top_cy);
    if has_song {
        let liked = app.heard_liked();
        let like = button(ui, like_c, "like", crate::tr!("ui-like"));
        let f = theme::anim_bool(ui.ctx(), like.id.with("f"), liked, 0.18);
        let pop = super::motion::kicked(ui.ctx(), like.id);
        widgets::heart(ui, like_c, 20.0 * (1.0 + 0.3 * pop), f, if liked { app.accent_color() } else { theme::text() }, app.accent_color());
        if like.clicked() {
            super::motion::kick(ui.ctx(), like.id);
        }
        if like.clicked()
            && let Some(a) = app.heard_like_action(!liked)
        {
            app.actions.push(a);
        }
    }

    // ⤮ ⏮ ▶ ⏭ ⟳ centred along the bottom row, spread to the width.
    let step = ((r.width() - 2.0 * pad) / 5.0).min(76.0);
    let cx = r.center().x;
    let fg = if has_song { theme::text() } else { theme::text_faint() };
    let accent = app.accent_color();
    // A side button: kicked on a tap (skips flick their way, toggles pop), with a dot
    // under it while on.
    let side = |ui: &mut Ui, k: f32, glyph: char, id: &str, name: &str, on: bool, px: f32| -> bool {
        let c = pos2(cx + k * step, ctl_cy);
        let resp = button(ui, c, id, name);
        let kick = super::motion::kicked(ui.ctx(), resp.id);
        let (shift, px) = match glyph {
            icon::SKIP_BACK => (-6.0 * kick, px),
            icon::SKIP_FORWARD => (6.0 * kick, px),
            _ => (0.0, px * (1.0 + 0.28 * kick)),
        };
        let press = super::motion::spring(ui.ctx(), resp.id.with("press"), if resp.is_pointer_button_down_on() { 0.85 } else { 1.0 });
        let col = if on { accent } else { fg };
        icon_at(ui, c + vec2(shift, 0.0), glyph, px * press, col);
        let dot = theme::anim_bool(ui.ctx(), resp.id.with("dot"), on, 0.2);
        if dot > 0.0 {
            ui.painter().circle_filled(c + vec2(0.0, px / 2.0 + 7.0), 2.0 * (0.4 + 0.6 * dot), theme::with_alpha(accent, dot));
        }
        if resp.clicked() && has_song {
            super::motion::kick(ui.ctx(), resp.id);
            return true;
        }
        false
    };
    if side(ui, -2.0, icon::SHUFFLE, "shuffle", crate::tr!("ui-shuffle"), app.queue.shuffled(), 19.0) {
        app.toggle_shuffle();
    }
    if side(ui, -1.0, icon::SKIP_BACK, "prev", crate::tr!("ui-previous"), false, 22.0) {
        super::motion::skipped(-1);
        app.prev();
    }
    if side(ui, 1.0, icon::SKIP_FORWARD, "next", crate::tr!("ui-next"), false, 22.0) {
        super::motion::skipped(1);
        app.next();
    }
    let (rep_icon, rep_on) = match app.queue.repeat {
        Repeat::Off => (icon::REPEAT, false),
        Repeat::All => (icon::REPEAT, true),
        Repeat::One => (icon::REPEAT_1, true),
    };
    if side(ui, 2.0, rep_icon, "repeat", crate::tr!("ui-repeat"), rep_on, 19.0) {
        app.queue.repeat = app.queue.repeat.next();
    }

    // ▶ in the middle, on a filled disc: squishes under the press and springs back, a
    // ring spreading from a tap.
    let play_c = pos2(cx, ctl_cy);
    let play = button(ui, play_c, "play", if app.playing() { crate::tr!("ui-pause") } else { crate::tr!("ui-play") });
    let squish = super::motion::spring(ui.ctx(), play.id.with("spring"), if play.is_pointer_button_down_on() { 0.82 } else { 1.0 });
    super::motion::paint_ripple(ui, play.id, play_c, 22.0, theme::text());
    ui.painter().circle_filled(play_c, 22.0 * squish, if has_song { theme::text() } else { theme::text_faint() });
    let ink = theme::bg();
    if app.buffering {
        let a = now as f32 * 6.0;
        let pts = (0..20).map(|i| play_c + vec2((a + i as f32 * 0.22).cos(), (a + i as f32 * 0.22).sin()) * 9.0).collect();
        ui.painter().add(egui::Shape::Path(egui::epaint::PathShape::line(pts, egui::epaint::PathStroke::new(2.0, ink))));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    } else if app.playing() {
        widgets::pause_bars(ui, play_c, 8.0 * squish, ink);
    } else {
        widgets::play_triangle(ui, play_c + vec2(1.5, 0.0), 9.0 * squish, ink);
    }
    if play.clicked() && has_song {
        super::motion::ripple(ui.ctx(), play.id);
        app.actions.push(Action::TogglePlay);
    }

    // The song, between the cover and the ♡ (sliding with the cover).
    let x0 = art.right() + 12.0;
    let w = like_c.x - size / 2.0 - 6.0 - x0;
    let ui = &mut song;
    match &track {
        Some(t) => {
            widgets::title_at(ui, pos2(x0, top_cy - 19.0), &t.title, t.explicit, theme::semibold(14.5), theme::text(), w);
            let artists = t.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
            text_at(ui, pos2(x0, top_cy + 2.0), &artists, theme::regular(13.0), theme::text_dim(), w);
        }
        None => {
            text_at(ui, pos2(x0, top_cy - 9.0), crate::tr!("player-nothing-playing"), theme::regular(14.0), theme::text_dim(), w);
        }
    }
}
