//! Motion: the small physical touches on what's pressed and what changes. A spring that
//! settles with a little overshoot (a pressed button squishes and bounces back), a kick
//! (a skip arrow flicks its way, a toggle pops), a ripple ring from a tap, and the song
//! sliding in from the side it was skipped to. All of it follows Settings › Appearance ›
//! Animation speed, and is off where animations are.

use std::sync::atomic::{AtomicI8, Ordering};

use egui::{Color32, Context, Id, Pos2, Stroke};

use crate::theme;

/// A spring towards `target`: stiff, lightly damped, so it settles fast with a small
/// overshoot. Its value and speed live in the context's memory under `id`.
pub fn spring(ctx: &Context, id: Id, target: f32) -> f32 {
    spring_with(ctx, id, target, 520.0, 22.0)
}

/// A spring with its own stiffness and damping (critical is 2·√stiffness).
pub fn spring_with(ctx: &Context, id: Id, target: f32, stiffness: f32, damping: f32) -> f32 {
    if theme::anim_off() {
        return target;
    }
    let (mut x, mut v) = ctx.data(|d| d.get_temp::<(f32, f32)>(id)).unwrap_or((target, 0.0));
    // Faster or slower with the animation speed: time runs at its pace.
    let dt = ctx.input(|i| i.stable_dt).min(1.0 / 30.0) / theme::speed().max(0.05);
    // Small steps, so a slow frame doesn't throw it off.
    let steps = ((dt / (1.0 / 240.0)).ceil() as usize).clamp(1, 16);
    let h = dt / steps as f32;
    for _ in 0..steps {
        let a = -stiffness * (x - target) - damping * v;
        v += a * h;
        x += v * h;
    }
    if (x - target).abs() < 1e-3 && v.abs() < 1e-2 {
        x = target;
        v = 0.0;
    } else {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, (x, v)));
    x
}

/// How long a kick lasts, seconds (at normal speed).
const KICK: f64 = 0.42;

/// Starts a kick on `id` (a button pressed).
pub fn kick(ctx: &Context, id: Id) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(id.with("kick"), now));
    ctx.request_repaint();
}

/// A kick's shape now: 0 at rest, out to 1 fast and back with a small rebound past 0.
pub fn kicked(ctx: &Context, id: Id) -> f32 {
    if theme::anim_off() {
        return 0.0;
    }
    let Some(at) = ctx.data(|d| d.get_temp::<f64>(id.with("kick"))) else { return 0.0 };
    let t = ((ctx.input(|i| i.time) - at) / theme::secs(KICK)) as f32;
    if !(0.0..1.0).contains(&t) {
        return 0.0;
    }
    ctx.request_repaint();
    // Out in the first fifth, back with a damped wobble.
    if t < 0.2 {
        theme::ease_out(t / 0.2)
    } else {
        let u = (t - 0.2) / 0.8;
        (1.0 - u).powi(2) * (u * std::f32::consts::PI * 1.5).cos()
    }
}

/// How long a ripple spreads, seconds.
const RIPPLE: f64 = 0.55;

/// Starts a ripple on `id`.
pub fn ripple(ctx: &Context, id: Id) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(id.with("ripple"), now));
    ctx.request_repaint();
}

/// The ring of a ripple started on `id`, spreading out from `r0` past the button and fading.
pub fn paint_ripple(ui: &egui::Ui, id: Id, center: Pos2, r0: f32, color: Color32) {
    if theme::anim_off() {
        return;
    }
    let Some(at) = ui.data(|d| d.get_temp::<f64>(id.with("ripple"))) else { return };
    let t = ((ui.input(|i| i.time) - at) / theme::secs(RIPPLE)) as f32;
    if !(0.0..1.0).contains(&t) {
        return;
    }
    ui.ctx().request_repaint();
    let e = theme::ease_out(t);
    let r = r0 * (1.0 + 0.7 * e);
    let a = (1.0 - t).powi(2) * 0.55;
    // It spreads past the button's bar (the phone's play button sits near its bottom
    // edge): drawn whole, not cut off at the bar.
    let painter = ui.painter().with_clip_rect(ui.ctx().content_rect());
    painter.circle_stroke(center, r, Stroke::new(2.5 * (1.0 - e) + 0.5, theme::with_alpha(color, a)));
}

/// Which way the next song comes in from: +1 from the right (next, or on by itself), -1
/// from the left (previous).
static DIRECTION: AtomicI8 = AtomicI8::new(1);

/// The song is changing by a skip: next (+1) or previous (-1).
pub fn skipped(dir: i8) {
    DIRECTION.store(dir.signum(), Ordering::Relaxed);
}

/// How long a song slides in, seconds.
const SLIDE: f64 = 0.4;

/// A song coming in (`key` changed since last asked under `id`): how far it still is to
/// one side, points (± `dist` to 0), and how much of it shows (0 to 1).
pub fn song_slide(ctx: &Context, id: Id, key: &str, dist: f32) -> (f32, f32) {
    let now = ctx.input(|i| i.time);
    let (last, at, dir): (String, f64, i8) = ctx.data(|d| d.get_temp(id)).unwrap_or_else(|| (key.to_owned(), f64::MIN, 1));
    let (at, dir) = if last != key {
        let dir = DIRECTION.swap(1, Ordering::Relaxed);
        ctx.data_mut(|d| d.insert_temp(id, (key.to_owned(), now, dir)));
        (now, dir)
    } else {
        (at, dir)
    };
    if theme::anim_off() {
        return (0.0, 1.0);
    }
    let t = ((now - at) / theme::secs(SLIDE)).clamp(0.0, 1.0) as f32;
    if t < 1.0 {
        ctx.request_repaint();
    }
    // Back-out: a touch past its place, then settled.
    let c = 1.4;
    let u = t - 1.0;
    let e = 1.0 + (c + 1.0) * u.powi(3) + c * u.powi(2);
    (dir as f32 * dist * (1.0 - e), theme::ease_out(t))
}

/// A layer of its own over `parent`, for something drawn shifted (the sliding song): its
/// shift is set on the layer, so what's in it is pointed at where it shows.
pub fn shifted_layer(ctx: &Context, parent: egui::LayerId, id: Id, dx: f32) -> egui::LayerId {
    let layer = egui::LayerId::new(parent.order, id);
    ctx.set_sublayer(parent, layer);
    ctx.set_transform_layer(layer, egui::emath::TSTransform::from_translation(egui::vec2(dx, 0.0)));
    layer
}
