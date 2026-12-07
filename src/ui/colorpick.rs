//! A colour picker drawn like the rest of the app (egui's own has RGB/alpha rows and
//! blending options an accent doesn't need), as Procreate's: a round swatch that opens a
//! colour wheel (hue around, saturation out from the middle), a brightness bar, a hex
//! field, the last five colours picked (in any picker) and well-known apps' colours.

use egui::{Align2, Color32, ColorImage, Id, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};

use super::widgets;
use crate::theme;

const WIDTH: f32 = 216.0;

/// A round swatch of `c` that opens the picker.
pub fn button(ui: &mut Ui, c: &mut Color32, name: &str) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let resp = widgets::named(resp, name).on_hover_cursor(egui::CursorIcon::PointingHand);
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), resp.hovered() || resp.has_focus() || open, 0.12);
    ui.painter().circle_filled(rect.center(), 11.0, *c);
    ui.painter().circle_stroke(rect.center(), 14.0, Stroke::new(1.5, theme::glass(0.18 + 0.27 * h)));
    egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| picker(ui, resp.id, c));
}

/// Well-known apps' colours, to start from.
const PRESETS: [(&str, u32); 16] = [
    ("Spotify", 0x1ED760),
    ("YouTube", 0xFF0033),
    ("Apple Music", 0xFA243C),
    ("SoundCloud", 0xFF5500),
    ("Deezer", 0xA238FF),
    ("Amazon Music", 0x25D1DA),
    ("Twitch", 0x9146FF),
    ("Discord", 0x5865F2),
    ("Netflix", 0xE50914),
    ("Instagram", 0xE1306C),
    ("WhatsApp", 0x25D366),
    ("Telegram", 0x26A5E4),
    ("X", 0x1D9BF0),
    ("Snapchat", 0xFFFC00),
    ("Reddit", 0xFF4500),
    ("White", 0xFFFFFF),
];

/// How many recent colours are kept.
const RECENT: usize = 5;

fn hex_color(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// The colours picked last, newest first: one list for every picker, kept between runs.
fn recent(ui: &Ui) -> Vec<Color32> {
    ui.data_mut(|d| d.get_persisted::<Vec<[u8; 3]>>(Id::unique("colorpick-recent")))
        .unwrap_or_default()
        .into_iter()
        .map(|[r, g, b]| Color32::from_rgb(r, g, b))
        .collect()
}

fn remember(ui: &Ui, c: Color32) {
    let mut list = recent(ui);
    list.retain(|x| *x != c);
    list.insert(0, c);
    list.truncate(RECENT);
    let raw: Vec<[u8; 3]> = list.iter().map(|c| [c.r(), c.g(), c.b()]).collect();
    ui.data_mut(|d| d.insert_persisted(Id::unique("colorpick-recent"), raw));
}

/// A row of round swatches; the one clicked, if any.
fn swatches(ui: &mut Ui, id: Id, colors: &[(Option<&str>, Color32)], current: Color32) -> Option<Color32> {
    const SIZE: f32 = 22.0;
    const PER_ROW: usize = 8;
    let gap = (WIDTH - SIZE * PER_ROW as f32) / (PER_ROW - 1) as f32;
    let mut picked = None;
    for (row, chunk) in colors.chunks(PER_ROW).enumerate() {
        if row > 0 {
            ui.add_space(gap);
        }
        let (line, _) = ui.allocate_exact_size(vec2(WIDTH, SIZE), Sense::hover());
        for (i, (name, c)) in chunk.iter().enumerate() {
            let r = egui::Rect::from_min_size(pos2(line.left() + i as f32 * (SIZE + gap), line.top()), Vec2::splat(SIZE));
            let resp = ui.interact(r, id.with((row, i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let resp = match name {
                Some(n) => widgets::named(resp, n).on_hover_text(*n),
                None => resp,
            };
            let p = ui.painter();
            p.circle_filled(r.center(), SIZE / 2.0 - 1.0, *c);
            p.circle_stroke(r.center(), SIZE / 2.0 - 1.0, Stroke::new(1.0, theme::glass(0.25)));
            if *c == current {
                p.circle_stroke(r.center(), SIZE / 2.0 + 1.5, Stroke::new(2.0, theme::text()));
            }
            if resp.clicked() {
                picked = Some(*c);
            }
        }
    }
    picked
}

fn label(ui: &mut Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(WIDTH, 18.0), Sense::hover());
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, text, theme::semibold(12.0), theme::text_dim());
    ui.add_space(4.0);
}

fn picker(ui: &mut Ui, id: Id, c: &mut Color32) {
    ui.set_width(WIDTH);
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    // Hue and saturation are kept between frames: dragging through grey or black loses
    // them from the colour itself, and the marker would jump.
    let key = id.with("hsv");
    let mut hsv = ui.data(|d| d.get_temp::<(Color32, [f32; 3])>(key)).filter(|(was, _)| was == c).map_or_else(|| to_hsv(*c), |(_, hsv)| hsv);
    let mut changed = false;
    // A colour settled on (a drag let go, a click, a swatch, a whole hex): one of the recent.
    let mut settled = false;

    // The wheel: hue around, saturation out from the middle, at the bar's brightness.
    const WHEEL: f32 = 184.0;
    let (area, wheel) = ui.allocate_exact_size(vec2(WIDTH, WHEEL), Sense::click_and_drag());
    let centre = area.center();
    let radius = WHEEL / 2.0;
    if let Some(p) = wheel.interact_pointer_pos() {
        let d = p - centre;
        hsv[0] = (d.y.atan2(d.x) / std::f32::consts::TAU).rem_euclid(1.0);
        hsv[1] = (d.length() / radius).clamp(0.0, 1.0);
        // A colour off the bar's black end has no hue to show: back to full brightness.
        if hsv[2] < 0.05 {
            hsv[2] = 1.0;
        }
        changed = true;
    }
    settled |= wheel.drag_stopped() || wheel.clicked();
    ui.add_space(14.0);

    // Brightness: black to the wheel's colour.
    let (bar_rect, bar) = ui.allocate_exact_size(vec2(WIDTH, 14.0), Sense::click_and_drag());
    if let Some(p) = bar.interact_pointer_pos() {
        hsv[2] = ((p.x - bar_rect.left()) / bar_rect.width()).clamp(0.0, 1.0);
        changed = true;
    }
    settled |= bar.drag_stopped() || bar.clicked();
    ui.add_space(12.0);

    // Hex: shows the colour, and takes a typed or pasted one as soon as it's whole.
    let (field, _) = ui.allocate_exact_size(vec2(WIDTH, 36.0), Sense::hover());
    ui.painter().rect_filled(field, theme::menu_item_radius(), theme::glass(0.08));
    let edit_id = id.with("hex");
    let mut text = if ui.memory(|m| m.has_focus(edit_id)) { ui.data(|d| d.get_temp::<String>(edit_id)).unwrap_or_default() } else { egui::ecolor::HexColor::Hex6(*c).to_string() };
    let inner = field.shrink2(vec2(12.0, 4.0));
    let edit = ui.put(
        inner,
        egui::TextEdit::singleline(&mut text)
            .id(edit_id)
            .font(theme::regular(14.0))
            .frame(egui::Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .desired_width(inner.width()),
    );
    if edit.changed()
        && let Some(typed) = crate::preset::hex(&format!("#{}", text.trim().trim_start_matches('#')))
    {
        hsv = to_hsv(typed);
        changed = true;
        settled = true;
    }
    ui.data_mut(|d| d.insert_temp(edit_id, text));

    // The last colours picked, then the presets.
    let recent = recent(ui);
    if !recent.is_empty() {
        ui.add_space(14.0);
        label(ui, "Recent");
        let list: Vec<(Option<&str>, Color32)> = recent.iter().map(|c| (None, *c)).collect();
        if let Some(p) = swatches(ui, id.with("recent"), &list, *c) {
            hsv = to_hsv(p);
            changed = true;
            settled = true;
        }
    }
    ui.add_space(14.0);
    label(ui, "Presets");
    let presets: Vec<(Option<&str>, Color32)> = PRESETS.iter().map(|(n, rgb)| (Some(*n), hex_color(*rgb))).collect();
    if let Some(p) = swatches(ui, id.with("presets"), &presets, *c) {
        hsv = to_hsv(p);
        changed = true;
        settled = true;
    }

    if changed {
        *c = from_hsv(hsv);
    }
    if settled {
        remember(ui, *c);
    }
    ui.data_mut(|d| d.insert_temp(key, (*c, hsv)));

    let [h, s, v] = hsv;
    // The wheel's picture, at this brightness; outside the circle, clear.
    let wheel_tex = gradient(ui, id.with("wheel-tex"), (v * 64.0).round(), [128, 128], |x, y| {
        let (dx, dy) = (x * 2.0 - 1.0, y * 2.0 - 1.0);
        let r = (dx * dx + dy * dy).sqrt();
        if r > 1.0 + 1.0 / 64.0 {
            return Color32::TRANSPARENT;
        }
        let c = from_hsv([(dy.atan2(dx) / std::f32::consts::TAU).rem_euclid(1.0), r.min(1.0), (v * 64.0).round() / 64.0]);
        // Its rim smoothed over the last pixel.
        let edge = ((1.0 + 1.0 / 64.0 - r) * 64.0).clamp(0.0, 1.0);
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (edge * 255.0) as u8)
    });
    let wheel_rect = egui::Rect::from_center_size(centre, Vec2::splat(WHEEL));
    egui::Image::from_texture(&wheel_tex).paint_at(ui, wheel_rect);
    let bar_tex = gradient(ui, id.with("bar-tex"), h * 1000.0 + s, [128, 1], |x, _| from_hsv([h, s, x]));
    egui::Image::from_texture(&bar_tex).corner_radius(theme::menu_item_radius()).paint_at(ui, bar_rect);
    let angle = h * std::f32::consts::TAU;
    let at = centre + vec2(angle.cos(), angle.sin()) * s * radius;
    knob(ui, wheel_rect.expand(4.0), at, *c);
    knob(ui, bar_rect, pos2(bar_rect.left() + v * bar_rect.width(), bar_rect.center().y), from_hsv([h, s, v]));
}

/// A white-ringed marker filled with the colour under it. Held a little inside `area`, so
/// at an edge it stays within the menu's inset instead of poking past the menu.
fn knob(ui: &Ui, area: egui::Rect, at: egui::Pos2, fill: Color32) {
    let at = area.shrink(4.0).clamp(at);
    let p = ui.painter();
    p.circle_stroke(at, 9.5, Stroke::new(1.0, Color32::from_black_alpha(90)));
    p.circle(at, 8.0, fill, Stroke::new(2.0, Color32::WHITE));
}

/// A gradient texture, made again only when `tag` (the hue it shows) changes.
fn gradient(ui: &Ui, key: Id, tag: f32, size: [usize; 2], at: impl Fn(f32, f32) -> Color32) -> TextureHandle {
    if let Some((was, tex)) = ui.data(|d| d.get_temp::<(f32, TextureHandle)>(key))
        && was == tag
    {
        return tex;
    }
    let [w, h] = size;
    let t = |i: usize, n: usize| i as f32 / (n - 1).max(1) as f32;
    let pixels = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| at(t(x, w), t(y, h))).collect();
    let tex = ui.ctx().load_texture("color-picker", ColorImage::new(size, pixels), TextureOptions::LINEAR);
    ui.data_mut(|d| d.insert_temp(key, (tag, tex.clone())));
    tex
}

/// Hue, saturation and value, each 0–1, from an sRGB colour.
fn to_hsv(c: Color32) -> [f32; 3] {
    let [r, g, b] = [c.r(), c.g(), c.b()].map(|x| x as f32 / 255.0);
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, if max == 0.0 { 0.0 } else { d / max }, max]
}

fn from_hsv([h, s, v]: [f32; 3]) -> Color32 {
    let f = |n: f32| {
        let k = (n + h * 6.0) % 6.0;
        let x = v - v * s * k.min(4.0 - k).clamp(0.0, 1.0);
        (x * 255.0).round() as u8
    };
    Color32::from_rgb(f(5.0), f(3.0), f(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_round_trips() {
        for c in [Color32::from_rgb(78, 165, 220), Color32::from_rgb(255, 48, 72), Color32::BLACK, Color32::WHITE, Color32::from_rgb(10, 200, 30)] {
            assert_eq!(from_hsv(to_hsv(c)), c);
        }
    }
}
