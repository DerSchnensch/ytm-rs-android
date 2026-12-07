//! A frame meter (Android: Settings › Appearance › Show frame stats): how long each frame
//! took the CPU, how far apart frames came, and a graph of the last couple of seconds, at
//! the top of the screen. For telling a slow frame from a missed one on a real phone.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use egui::{Color32, Rect, pos2, vec2};

use crate::theme;

static ON: AtomicBool = AtomicBool::new(false);

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn set(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// The last frames: (time since the one before, ms; its CPU time, ms).
struct Stats {
    last: Option<Instant>,
    frames: VecDeque<(f32, f32)>,
}

static STATS: Mutex<Stats> = Mutex::new(Stats { last: None, frames: VecDeque::new() });

const KEEP: usize = 240;

pub fn hud(ctx: &egui::Context, frame: &eframe::Frame) {
    if !on() {
        STATS.lock().unwrap().last = None;
        return;
    }
    let cpu = frame.info().cpu_usage.unwrap_or(0.0) * 1000.0;
    let mut s = STATS.lock().unwrap();
    let now = Instant::now();
    if let Some(last) = s.last {
        let gap = now.duration_since(last).as_secs_f32() * 1000.0;
        // A long pause (nothing moving, nothing drawn) isn't a slow frame.
        if gap < 250.0 {
            s.frames.push_back((gap, cpu));
            while s.frames.len() > KEEP {
                s.frames.pop_front();
            }
        }
    }
    s.last = Some(now);
    if s.frames.is_empty() {
        return;
    }
    let n = s.frames.len() as f32;
    let gaps: Vec<f32> = s.frames.iter().map(|f| f.0).collect();
    let cpus: Vec<f32> = s.frames.iter().map(|f| f.1).collect();
    let avg_gap = gaps.iter().sum::<f32>() / n;
    let mut sorted = gaps.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let p95 = sorted[((n * 0.95) as usize).min(sorted.len() - 1)];
    let avg_cpu = cpus.iter().sum::<f32>() / n;
    let max_cpu = cpus.iter().cloned().fold(0.0, f32::max);
    // Frames that came later than one and a half refreshes at the fastest rate seen.
    let refresh = sorted[(sorted.len() / 10).min(sorted.len() - 1)].max(4.0);
    let late = gaps.iter().filter(|&&g| g > refresh * 1.5).count();

    let screen = ctx.content_rect();
    let r = Rect::from_min_size(pos2(screen.left() + 8.0, screen.top() + 4.0), vec2((screen.width() - 16.0).min(360.0), 92.0));
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("perf-hud")));
    painter.rect_filled(r, 10.0, Color32::from_black_alpha(200));
    let font = theme::regular(12.0);
    let lines = [
        format!("{:.0} fps   gap avg {:.1} ms   p95 {:.1} ms", 1000.0 / avg_gap.max(0.1), avg_gap, p95),
        format!("CPU avg {:.1} ms   max {:.1} ms   late {}/{}", avg_cpu, max_cpu, late, gaps.len()),
    ];
    for (i, l) in lines.iter().enumerate() {
        painter.text(pos2(r.left() + 10.0, r.top() + 8.0 + i as f32 * 16.0), egui::Align2::LEFT_TOP, l, font.clone(), Color32::WHITE);
    }
    // The graph: a bar a frame, its gap (green on time, yellow a refresh late, red worse),
    // and its CPU time as a white tick; lines at 8.3 and 16.7 ms.
    let g = Rect::from_min_max(pos2(r.left() + 10.0, r.top() + 44.0), pos2(r.right() - 10.0, r.bottom() - 8.0));
    let scale = g.height() / 34.0;
    for ms in [8.33, 16.67] {
        let y = g.bottom() - ms * scale;
        painter.line_segment([pos2(g.left(), y), pos2(g.right(), y)], egui::Stroke::new(1.0, Color32::from_white_alpha(50)));
    }
    let bw = g.width() / KEEP as f32;
    let start = KEEP - s.frames.len();
    for (i, &(gap, cpu)) in s.frames.iter().enumerate() {
        let x = g.left() + (start + i) as f32 * bw;
        let col = if gap <= refresh * 1.5 {
            Color32::from_rgb(80, 200, 120)
        } else if gap <= refresh * 2.5 {
            Color32::from_rgb(230, 200, 70)
        } else {
            Color32::from_rgb(230, 80, 70)
        };
        let h = (gap * scale).min(g.height());
        painter.rect_filled(Rect::from_min_max(pos2(x, g.bottom() - h), pos2(x + bw.max(1.0), g.bottom())), 0.0, col);
        let cy = g.bottom() - (cpu * scale).min(g.height());
        painter.line_segment([pos2(x, cy), pos2(x + bw.max(1.0), cy)], egui::Stroke::new(1.5, Color32::WHITE));
    }
}
