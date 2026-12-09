//! Settings › Appearance › Visualizer: the bands of the playing song along the bottom of
//! Now playing, in one of a few styles, in the accent or the cover's own colors.

use egui::{Color32, Context, Painter, Rect, Stroke, pos2};

use crate::theme;

use super::App;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Style {
    /// A bar per band, low notes on the left.
    Bars,
    /// The bars twice, mirrored: low notes in the middle, high ones out at both sides.
    Mirror,
    /// One smooth wave through the bands, filled below.
    Wave,
    /// Each bar as a stack of short segments, like a level meter.
    Dots,
    /// Bars with a cap on each that holds at the top and falls slowly.
    Peaks,
}

impl Style {
    pub const ALL: [Style; 5] = [Style::Bars, Style::Mirror, Style::Wave, Style::Dots, Style::Peaks];

    fn key(self) -> &'static str {
        match self {
            Style::Bars => "bars",
            Style::Mirror => "mirror",
            Style::Wave => "wave",
            Style::Dots => "dots",
            Style::Peaks => "peaks",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Style::Bars => crate::tr!("settings-visualizer-style-bars"),
            Style::Mirror => crate::tr!("settings-visualizer-style-mirror"),
            Style::Wave => crate::tr!("settings-visualizer-style-wave"),
            Style::Dots => crate::tr!("settings-visualizer-style-dots"),
            Style::Peaks => crate::tr!("settings-visualizer-style-peaks"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Colors {
    /// The app's accent color, one color.
    Accent,
    /// The cover's colors, changing with each song.
    Cover,
}

impl Colors {
    pub const ALL: [Colors; 2] = [Colors::Accent, Colors::Cover];

    fn key(self) -> &'static str {
        match self {
            Colors::Accent => "accent",
            Colors::Cover => "cover",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Colors::Accent => crate::tr!("settings-visualizer-colors-accent"),
            Colors::Cover => crate::tr!("settings-visualizer-colors-cover"),
        }
    }
}

/// Height, as a share of Now playing's height: (least, most, step).
pub(super) const HEIGHT: (f32, f32, f32) = (0.10, 0.46, 0.04);
/// Opacity: (least, most, step).
pub(super) const OPACITY: (f32, f32, f32) = (0.15, 0.95, 0.10);

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Settings {
    pub style: Style,
    pub colors: Colors,
    pub height: f32,
    pub opacity: f32,
}

impl Default for Settings {
    /// As the visualizer was before it had settings.
    fn default() -> Self {
        Self { style: Style::Bars, colors: Colors::Accent, height: 0.22, opacity: 0.35 }
    }
}

impl Settings {
    pub fn load(get: &dyn Fn(&str) -> Option<String>) -> Self {
        let d = Self::default();
        let number = |key: &str, (lo, hi, _): (f32, f32, f32), or: f32| {
            get(key).and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()).map_or(or, |v| v.clamp(lo, hi))
        };
        Self {
            style: get("visualizer_style").and_then(|k| Style::ALL.into_iter().find(|s| s.key() == k)).unwrap_or(d.style),
            colors: get("visualizer_colors").and_then(|k| Colors::ALL.into_iter().find(|c| c.key() == k)).unwrap_or(d.colors),
            height: number("visualizer_height", HEIGHT, d.height),
            opacity: number("visualizer_opacity", OPACITY, d.opacity),
        }
    }

    pub fn save(&self, storage: &mut dyn eframe::Storage) {
        storage.set_string("visualizer_style", self.style.key().to_owned());
        storage.set_string("visualizer_colors", self.colors.key().to_owned());
        storage.set_string("visualizer_height", format!("{:.2}", self.height));
        storage.set_string("visualizer_opacity", format!("{:.2}", self.opacity));
    }
}

/// The visualizer over Now playing's `rect`, its foot on `bottom`.
pub(super) fn paint(app: &App, ctx: &Context, painter: &Painter, rect: Rect, bottom: f32) {
    let s = app.viz;
    let bars = glide_bars(ctx, app.audio.status.spectrum());
    let palette = glide_palette(ctx, target_palette(app));
    let max_h = rect.height() * s.height;
    // Across the width, 0 to 1: the palette's colors from left to right.
    let color = |t: f32, a: f32| theme::with_alpha(color_at(&palette, t), a);
    let (left, width) = (rect.left(), rect.width());
    match s.style {
        Style::Bars | Style::Peaks => {
            let gap = 4.0;
            let w = (width - gap * (bars.len() + 1) as f32) / bars.len() as f32;
            let peaks = (s.style == Style::Peaks).then(|| fall_peaks(ctx, &bars));
            for (i, v) in bars.iter().enumerate() {
                let x = left + gap + i as f32 * (w + gap);
                let t = (i as f32 + 0.5) / bars.len() as f32;
                let h = (v * max_h).max(2.0);
                painter.rect_filled(Rect::from_min_max(pos2(x, bottom - h), pos2(x + w, bottom)), w.min(6.0) / 2.0, color(t, s.opacity));
                if let Some(peaks) = &peaks {
                    let y = bottom - (peaks[i] * max_h).max(2.0) - 6.0;
                    painter.rect_filled(Rect::from_min_max(pos2(x, y - 3.0), pos2(x + w, y)), 1.5, color(t, (s.opacity * 1.8).min(1.0)));
                }
            }
        }
        Style::Mirror => {
            let n = bars.len() * 2;
            let gap = 3.0;
            let w = (width - gap * (n + 1) as f32) / n as f32;
            for i in 0..n {
                // Low notes in the middle.
                let band = if i < bars.len() { bars.len() - 1 - i } else { i - bars.len() };
                let x = left + gap + i as f32 * (w + gap);
                let h = (bars[band] * max_h).max(2.0);
                // The palette from the middle out to both sides.
                let t = (band as f32 + 0.5) / bars.len() as f32;
                painter.rect_filled(Rect::from_min_max(pos2(x, bottom - h), pos2(x + w, bottom)), w.min(6.0) / 2.0, color(t, s.opacity));
            }
        }
        Style::Wave => {
            const SAMPLES: usize = 96;
            let mut mesh = egui::Mesh::default();
            let mut top = Vec::with_capacity(SAMPLES + 1);
            for k in 0..=SAMPLES {
                let t = k as f32 / SAMPLES as f32;
                let x = left + width * t;
                let y = bottom - (smooth_at(&bars, t) * max_h).max(2.0);
                top.push(pos2(x, y));
                mesh.colored_vertex(pos2(x, y), color(t, s.opacity));
                // Fading out toward the foot.
                mesh.colored_vertex(pos2(x, bottom), color(t, s.opacity * 0.15));
                if k > 0 {
                    let i = k as u32 * 2;
                    mesh.add_triangle(i - 2, i - 1, i);
                    mesh.add_triangle(i - 1, i + 1, i);
                }
            }
            painter.add(mesh);
            let line = (s.opacity * 1.8).min(1.0);
            for (k, w) in top.windows(2).enumerate() {
                let t = (k as f32 + 0.5) / SAMPLES as f32;
                painter.line_segment([w[0], w[1]], Stroke::new(2.0, color(t, line)));
            }
        }
        Style::Dots => {
            let gap = 4.0;
            let w = (width - gap * (bars.len() + 1) as f32) / bars.len() as f32;
            // Short segments, the same height whatever the width.
            let (seg, seg_gap) = (6.0, 3.0);
            for (i, v) in bars.iter().enumerate() {
                let x = left + gap + i as f32 * (w + gap);
                let t = (i as f32 + 0.5) / bars.len() as f32;
                let h = v * max_h;
                // At least one, so a quiet band still shows.
                let count = ((h + seg_gap) / (seg + seg_gap)).floor().max(1.0) as usize;
                for j in 0..count {
                    let y = bottom - j as f32 * (seg + seg_gap);
                    painter.rect_filled(Rect::from_min_max(pos2(x, y - seg), pos2(x + w, y)), 2.0, color(t, s.opacity));
                }
            }
        }
    }
}

/// The colors to draw in: the accent, or the playing song's cover's palette.
fn target_palette(app: &App) -> [Color32; 3] {
    match app.viz.colors {
        // As the accent: a pale color would barely show on light pages.
        Colors::Cover if let Some(art) = app.cover_colours() => {
            if theme::light() { art.palette.map(|c| theme::deepen(c, theme::bg(), 3.0)) } else { art.palette }
        }
        // Already deepened on light pages.
        _ => [app.accent_color(); 3],
    }
}

/// Along the palette: its first color at 0, the second at ½, the third at 1.
fn color_at(p: &[Color32; 3], t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0) * 2.0;
    if t <= 1.0 { theme::lerp_color(p[0], p[1], t) } else { theme::lerp_color(p[1], p[2], t - 1.0) }
}

/// The bands as a smooth curve, `t` 0 to 1 across: through each band's middle
/// (Catmull-Rom), level past the first and last.
fn smooth_at(bars: &[f32], t: f32) -> f32 {
    let n = bars.len();
    let f = (t * n as f32 - 0.5).clamp(0.0, (n - 1) as f32);
    let i = f.floor() as usize;
    let u = f - i as f32;
    let at = |k: isize| bars[k.clamp(0, n as isize - 1) as usize];
    let (p0, p1, p2, p3) = (at(i as isize - 1), at(i as isize), at(i as isize + 1), at(i as isize + 2));
    let v = 0.5 * (2.0 * p1 + (p2 - p0) * u + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * u * u + (3.0 * p1 - p0 - 3.0 * p2 + p3) * u * u * u);
    v.clamp(0.0, 1.0)
}

/// The bars as drawn: each eased toward its latest measurement (every ~21 ms) over a
/// few frames, so at 120 Hz they move every frame instead of stepping 47 times a second.
fn glide_bars<const N: usize>(ctx: &Context, target: [f32; N]) -> [f32; N] {
    /// How quickly a bar catches up, seconds: about 2/3 of the way in this long.
    const TAU: f64 = 0.018;
    glide(ctx, "np-visualizer-shown", target, TAU)
}

/// The colors as drawn: a new song's fade in over about half a second.
fn glide_palette(ctx: &Context, target: [Color32; 3]) -> [Color32; 3] {
    let flat = target.map(|c| [c.r(), c.g(), c.b(), c.a()].map(f32::from));
    let flat: [f32; 12] = std::array::from_fn(|i| flat[i / 4][i % 4]);
    let shown = glide(ctx, "np-visualizer-colors", flat, 0.15);
    if shown.iter().zip(flat).any(|(s, t)| (s - t).abs() > 0.5) {
        ctx.request_repaint();
    }
    let c = |k: usize| shown[k].round().clamp(0.0, 255.0) as u8;
    std::array::from_fn(|i| Color32::from_rgba_premultiplied(c(i * 4), c(i * 4 + 1), c(i * 4 + 2), c(i * 4 + 3)))
}

/// `target`, eased toward over time (`tau` seconds to about 2/3 of the way); a long gap
/// (Now playing closed a while) just jumps.
fn glide<const N: usize>(ctx: &Context, key: &str, target: [f32; N], tau: f64) -> [f32; N] {
    let id = egui::Id::unique(key);
    let now = ctx.input(|i| i.time);
    let Some((last, mut shown)) = ctx.data(|d| d.get_temp::<(f64, [f32; N])>(id)) else {
        ctx.data_mut(|d| d.insert_temp(id, (now, target)));
        return target;
    };
    let gap = now - last;
    let k = if gap > 1.0 { 1.0 } else { (1.0 - (-gap.max(0.0) / tau).exp()) as f32 };
    for (s, t) in shown.iter_mut().zip(target) {
        *s += (t - *s) * k;
    }
    ctx.data_mut(|d| d.insert_temp(id, (now, shown)));
    shown
}

/// The Peaks style's caps: up at once with their bar, back down slowly.
fn fall_peaks<const N: usize>(ctx: &Context, bars: &[f32; N]) -> [f32; N] {
    /// How fast a cap falls, of the full height per second.
    const FALL: f32 = 0.45;
    let id = egui::Id::unique("np-visualizer-peaks");
    let now = ctx.input(|i| i.time);
    let (last, mut peaks) = ctx.data(|d| d.get_temp::<(f64, [f32; N])>(id)).unwrap_or((now, *bars));
    let dt = (now - last).clamp(0.0, 1.0) as f32;
    for (p, &b) in peaks.iter_mut().zip(bars) {
        *p = (*p - FALL * dt).max(b);
    }
    ctx.data_mut(|d| d.insert_temp(id, (now, peaks)));
    peaks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_clamp() {
        let saved = std::collections::HashMap::from([
            ("visualizer_style", "wave"),
            ("visualizer_colors", "cover"),
            ("visualizer_height", "0.30"),
            ("visualizer_opacity", "7"),
        ]);
        let s = Settings::load(&|k| saved.get(k).map(|v| v.to_string()));
        assert_eq!(s.style, Style::Wave);
        assert_eq!(s.colors, Colors::Cover);
        assert!((s.height - 0.30).abs() < 1e-6);
        assert_eq!(s.opacity, OPACITY.1);
        assert_eq!(Settings::load(&|_| None), Settings::default());
        assert_eq!(Settings::load(&|k| (k == "visualizer_style").then(|| "nope".to_owned())).style, Style::Bars);
    }

    #[test]
    fn smooth_curve_passes_through_each_band() {
        let bars = [0.1, 0.8, 0.3, 0.6];
        for (i, b) in bars.iter().enumerate() {
            let t = (i as f32 + 0.5) / bars.len() as f32;
            assert!((smooth_at(&bars, t) - b).abs() < 1e-4, "band {i}");
        }
        assert!((0..=100).all(|k| (0.0..=1.0).contains(&smooth_at(&bars, k as f32 / 100.0))));
    }

    #[test]
    fn palette_ends_are_its_first_and_last() {
        let p = [Color32::RED, Color32::GREEN, Color32::BLUE];
        assert_eq!(color_at(&p, 0.0), Color32::RED);
        assert_eq!(color_at(&p, 0.5), Color32::GREEN);
        assert_eq!(color_at(&p, 1.0), Color32::BLUE);
    }
}
