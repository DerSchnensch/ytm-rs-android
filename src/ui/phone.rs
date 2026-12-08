//! The phone layout (Android, a narrow upright screen). No sidebar: a ☰ button at the top
//! left opens a drawer with the pages (Home, Explore, Library, Listen together,
//! Settings), sliding in from the left; the bottom is only the player (the song, ♡, and
//! every control; a tap opens now playing). A tablet, or the phone on its side, keeps
//! the full layout.

use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Rect, Sense, Ui, pos2, vec2};

use super::widgets::{self, icon_at, named, paint_cover, text_at};
use super::{Action, App, LibTab, Page, Repeat};
use crate::theme::{self, icon};

static ON: AtomicBool = AtomicBool::new(false);
/// Whether the drawer with the pages is open (or opening).
static DRAWER: AtomicBool = AtomicBool::new(false);

pub fn drawer_open() -> bool {
    DRAWER.load(Ordering::Relaxed)
}

pub fn set_drawer(open: bool) {
    DRAWER.store(open, Ordering::Relaxed);
}

/// The ☰ button at the top left, in place of back (Android's own back gesture goes back).
pub fn menu_button(ui: &mut Ui) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::click());
    let resp = named(resp, "Menu");
    let press = super::motion::spring(ui.ctx(), resp.id.with("press"), if resp.is_pointer_button_down_on() { 0.85 } else { 1.0 });
    let c = r.center();
    let w = 20.0 * press;
    let stroke = egui::Stroke::new(2.2, theme::text());
    for dy in [-6.5, 0.0, 6.5] {
        let y = c.y + dy * press;
        ui.painter().line_segment([pos2(c.x - w / 2.0, y), pos2(c.x + w / 2.0, y)], stroke);
    }
    if resp.clicked() {
        set_drawer(!drawer_open());
    }
    resp
}

/// The drawer: the pages, sliding in from the left over a dimmed page; a tap beside it,
/// a swipe back to the left, or Android's back closes it.
pub fn drawer(app: &mut App, ctx: &egui::Context) {
    let open = drawer_open() && on();
    let t = super::motion::spring_with(ctx, egui::Id::unique("phone-drawer"), if open { 1.0 } else { 0.0 }, 260.0, 30.0).clamp(0.0, 1.05);
    if t <= 0.002 && !open {
        return;
    }
    let screen = ctx.content_rect();
    let full = super::shell::bleed(screen);
    let w = (screen.width() * 0.8).min(320.0);
    // Dragged back to the left by a finger, it follows.
    let drag_id = egui::Id::unique("phone-drawer-drag");
    let drag: f32 = ctx.data(|d| d.get_temp(drag_id)).unwrap_or(0.0);
    let shown = (t - drag / w).clamp(0.0, 1.05);
    let x = full.left() - w + w * shown;
    egui::Area::new(egui::Id::unique("phone-drawer-area"))
        .order(egui::Order::Foreground)
        .fixed_pos(full.min)
        .show(ctx, |ui| {
            ui.set_clip_rect(full);
            // The page behind, dimmed; a tap on it closes the drawer.
            let scrim = ui.interact(full, egui::Id::unique("phone-drawer-scrim"), Sense::click_and_drag());
            ui.painter().rect_filled(full, 0.0, theme::shade(0.55 * shown.min(1.0)));
            if scrim.clicked() {
                set_drawer(false);
            }
            let panel = Rect::from_min_max(pos2(x, full.top()), pos2(x + w, full.bottom()));
            let swipe = ui.interact(panel, egui::Id::unique("phone-drawer-panel"), Sense::drag());
            for r in [&scrim, &swipe] {
                if r.dragged() {
                    let dx = r.drag_delta().x;
                    ctx.data_mut(|d| d.insert_temp(drag_id, (drag - dx).clamp(0.0, w)));
                }
            }
            if scrim.drag_stopped() || swipe.drag_stopped() {
                // Past a third of the way, or flicked left: closed. Else it springs back.
                let vel = ctx.input(|i| i.pointer.velocity().x);
                if drag > w / 3.0 || vel < -400.0 {
                    set_drawer(false);
                    // It carries on from where the finger left it.
                    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("phone-drawer"), (shown.min(1.0), 0.0f32)));
                }
                ctx.data_mut(|d| d.insert_temp(drag_id, 0.0f32));
            }
            ui.painter().rect_filled(panel, egui::CornerRadius { nw: 0, sw: 0, ne: 22, se: 22 }, theme::lerp_color(theme::bg(), egui::Color32::BLACK, 0.15));
            // The app's name, then the pages.
            let left = panel.left() + 24.0;
            let mut y = screen.top() + 28.0;
            text_at(ui, pos2(left, y), "ytm-rs", theme::bold(26.0), theme::text(), w - 48.0);
            y += 58.0;
            let p = app.page.clone();
            let settings = app.settings_open;
            let items: [(char, &str, Page, bool); 5] = [
                (icon::HOUSE, crate::tr!("settings-home"), Page::Home, !settings && p == Page::Home),
                (icon::COMPASS, crate::tr!("nav-explore"), Page::Explore, !settings && matches!(p, Page::Explore | Page::Mood(_))),
                (icon::LIBRARY, crate::tr!("nav-library"), Page::Library(LibTab::Playlists), !settings && matches!(p, Page::Library(_))),
                (icon::USERS, crate::tr!("nav-listen-together"), Page::Jam, !settings && p == Page::Jam),
                (icon::SETTINGS, crate::tr!("settings-title"), Page::Settings, settings),
            ];
            let accent = app.accent_color();
            for (i, (glyph, label, page, selected)) in items.into_iter().enumerate() {
                // Each row comes in a little after the one above.
                let lag = (shown * 1.25 - i as f32 * 0.05).clamp(0.0, 1.0);
                let row = Rect::from_min_size(pos2(panel.left() + 12.0, y), vec2(w - 24.0, 52.0)).translate(vec2(-18.0 * (1.0 - lag), 0.0));
                let resp = named(ui.interact(row, ui.scope_id().with(("phone-drawer-item", i)), Sense::click()), label);
                let press = super::motion::spring(ctx, resp.id.with("press"), if resp.is_pointer_button_down_on() { 0.96 } else { 1.0 });
                let row = Rect::from_center_size(row.center(), row.size() * press);
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(full));
                c.multiply_opacity(lag);
                if selected {
                    c.painter().rect_filled(row, 14.0, theme::glass(0.12));
                } else if resp.is_pointer_button_down_on() {
                    c.painter().rect_filled(row, 14.0, theme::glass(0.06));
                }
                icon_at(&c, pos2(row.left() + 26.0, row.center().y), glyph, 22.0, if selected { accent } else { theme::text_dim() });
                text_at(&c, pos2(row.left() + 54.0, row.center().y - 10.0), label, if selected { theme::semibold(16.5) } else { theme::regular(16.5) }, if selected { theme::text() } else { theme::text_dim() }, row.width() - 64.0);
                if resp.clicked() {
                    app.actions.push(Action::Go(page));
                    set_drawer(false);
                }
                y += 56.0;
            }
        });
    if open || t > 0.002 {
        ctx.request_repaint();
    }
}

/// The phone layout's player bar height, points.
pub const BAR_H: f32 = 108.0;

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
    let top_cy = r.top() + 30.0;
    let ctl_cy = r.bottom() - 28.0;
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

    // Left of ♡: where it plays (its menu opens upward), the queue (now playing's Up
    // next, roomier on a phone than a side panel) and the mini player.
    let lit_c = app.accent_color();
    let small = |ui: &mut Ui, c: egui::Pos2, id: &str, glyph: char, name: &str, lit: bool| {
        let rect = Rect::from_center_size(c, vec2(38.0, 44.0));
        let resp = named(ui.interact(rect, ui.scope_id().with(("phone-bar-btn", id)), Sense::click()), name);
        let press = super::motion::spring(ui.ctx(), resp.id.with("press"), if resp.is_pointer_button_down_on() { 0.85 } else { 1.0 });
        icon_at(ui, c, glyph, 19.0 * press, if lit { lit_c } else { theme::text_dim() });
        resp
    };
    let out_c = pos2(like_c.x - 40.0, top_cy);
    let queue_c = pos2(out_c.x - 38.0, top_cy);
    let mini_c = pos2(queue_c.x - 38.0, top_cy);
    let kind = app.destination.kind();
    // Lit with another device's icon while that one plays, this one its remote.
    let away = app.connect.elsewhere();
    let glyph = if away { icon::CAST } else { kind.map_or(icon::MONITOR_SPEAKER, crate::destination::Kind::icon) };
    let out = small(ui, out_c, "output", glyph, crate::tr!("settings-output-device"), away || kind.is_some());
    let opened = out.clicked();
    let popup = widgets::menu_popup(&out).align(egui::RectAlign::TOP_END).align_alternatives(&[egui::RectAlign::BOTTOM_END]);
    super::pages::play_on_menu(app, opened, popup, 300.0);
    let up_next = app.np_open && app.np_tab == super::NpTab::UpNext;
    if small(ui, queue_c, "queue", icon::LIST_MUSIC, crate::tr!("ui-queue"), up_next).clicked() && has_song {
        app.np_tab = super::NpTab::UpNext;
        app.actions.push(Action::OpenNowPlaying(true));
    }
    if small(ui, mini_c, "mini", icon::PICTURE_IN_PICTURE, crate::tr!("ui-mini-shortcut"), false).clicked() {
        app.actions.push(Action::Mini(true));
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
    ui.painter().circle_filled(play_c, 21.0 * squish, if has_song { theme::text() } else { theme::text_faint() });
    let ink = theme::bg();
    if app.buffering {
        let a = now as f32 * 6.0;
        let pts = (0..20).map(|i| play_c + vec2((a + i as f32 * 0.22).cos(), (a + i as f32 * 0.22).sin()) * 9.0).collect();
        ui.painter().add(egui::Shape::Path(egui::epaint::PathShape::line(pts, egui::epaint::PathStroke::new(2.0, ink))));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    } else if app.playing() {
        widgets::pause_bars(ui, play_c, 8.0 * squish, ink);
    } else {
        widgets::play_triangle(ui, play_c, 9.0 * squish, ink);
    }
    if play.clicked() && has_song {
        super::motion::ripple(ui.ctx(), play.id);
        app.actions.push(Action::TogglePlay);
    }

    // The song, between the cover and the buttons (sliding with the cover).
    let x0 = art.right() + 12.0;
    let w = mini_c.x - 19.0 - 6.0 - x0;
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
