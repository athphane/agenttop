//! Colours, type and small geometry helpers.
//!
//! The palette follows a warm archive look: amber light on smoked glass, cream nodes,
//! thin tan rules and copper for writes.

use rune::tok::Family;
use rune::{Color, TextStyle};

pub fn window_bg() -> Color {
    Color::srgb(0x0c0907)
}
/// Smoked glass: panels let the lit background show through.
pub fn panel_bg() -> Color {
    Color::srgba(0x120d0a8c)
}
pub fn ink() -> Color {
    Color::srgb(0xf3e6cc)
}
pub fn muted() -> Color {
    Color::srgb(0x9c8669)
}
pub fn faint() -> Color {
    Color::srgb(0x5c4a37)
}
pub fn rule() -> Color {
    Color::srgba(0xb08b5a40)
}
/// The lit amber used for live state, selection and the newest action.
pub fn accent() -> Color {
    Color::srgb(0xf5b83d)
}
pub fn glow() -> Color {
    Color::srgb(0xffd877)
}
pub fn cream() -> Color {
    Color::srgb(0xf2e2c2)
}
pub fn copper() -> Color {
    Color::srgb(0xd9782f)
}
pub fn tan() -> Color {
    Color::srgb(0xb99567)
}
pub fn amber() -> Color {
    Color::srgb(0xe8a04a)
}
pub fn danger() -> Color {
    Color::srgb(0xf0603f)
}
pub fn blue() -> Color {
    cream()
}
pub fn gold() -> Color {
    copper()
}
pub fn red() -> Color {
    danger()
}
pub fn idle_bar() -> Color {
    Color::srgb(0x5a4835)
}
pub fn button_ink() -> Color {
    Color::srgb(0xcdb894)
}
pub fn border_soft() -> Color {
    Color::srgba(0xc29a6455)
}
pub fn hover_bg() -> Color {
    Color::srgba(0xf5b83d1c)
}
pub fn press_bg() -> Color {
    Color::srgba(0xf5b83d30)
}
pub fn field_border() -> Color {
    Color::srgba(0xc29a6450)
}
pub fn row_hover() -> Color {
    Color::srgba(0xf5b83d12)
}
pub fn row_picked() -> Color {
    Color::srgba(0xf5b83d22)
}
pub fn row_rule() -> Color {
    Color::srgba(0xb08b5a26)
}
pub fn subtle() -> Color {
    Color::srgb(0xd6c29e)
}
pub fn selection_bg() -> Color {
    Color::srgba(0xf5b83d55)
}

pub fn sans(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

pub fn mono_font(size: f32) -> TextStyle {
    TextStyle::new(size, 400.0).family(Family::SystemMono)
}

/// Uppercase micro labels: monospace with open tracking.
pub fn micro(size: f32) -> TextStyle {
    TextStyle::new(size, 500.0)
        .family(Family::SystemMono)
        .tracking(size * 0.14)
}

pub fn state_color(status: &str) -> Color {
    match status {
        "Working" => accent(),
        "Error" => danger(),
        "Idle" => muted(),
        _ => amber(),
    }
}

pub fn event_color(kind: &str) -> Color {
    match kind {
        "error" => danger(),
        "tool" | "done" => accent(),
        _ => muted(),
    }
}

/// Points around an ellipse, closed.
pub fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32, steps: usize) -> Vec<[f32; 2]> {
    (0..=steps)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / steps as f32;
            [cx + rx * a.cos(), cy + ry * a.sin()]
        })
        .collect()
}

pub fn ring(cx: f32, cy: f32, r: f32, steps: usize) -> Vec<[f32; 2]> {
    ellipse(cx, cy, r, r, steps)
}

/// A filled circle polygon.
pub fn circle(cx: f32, cy: f32, r: f32, steps: usize) -> Vec<[f32; 2]> {
    let mut points = ellipse(cx, cy, r, r, steps);
    points.pop();
    points
}

/// An arc from angle `a` to `b` (radians, clockwise from +x in y-down space).
pub fn arc(cx: f32, cy: f32, r: f32, a: f32, b: f32, steps: usize) -> Vec<[f32; 2]> {
    (0..=steps)
        .map(|i| {
            let t = a + (b - a) * i as f32 / steps as f32;
            [cx + r * t.cos(), cy + r * t.sin()]
        })
        .collect()
}

/// A soft radial glow: a triangle fan from `color` at the centre to clear at radius `r`.
pub fn glow_fan(shape: rune::Shape, cx: f32, cy: f32, r: f32, color: Color) -> rune::Shape {
    const STEPS: usize = 28;
    let clear = Color { a: 0.0, ..color };
    let mid = Color {
        a: color.a * 0.3,
        ..color
    };
    let at = |a: f32, k: f32| [cx + r * k * a.cos(), cy + r * k * a.sin()];
    let mut points = Vec::with_capacity(STEPS * 9);
    let mut colors = Vec::with_capacity(STEPS * 9);
    for i in 0..STEPS {
        let a = std::f32::consts::TAU * i as f32 / STEPS as f32;
        let b = std::f32::consts::TAU * (i + 1) as f32 / STEPS as f32;
        let (ia, ib, oa, ob) = (at(a, 0.35), at(b, 0.35), at(a, 1.0), at(b, 1.0));
        points.extend([[cx, cy], ia, ib, ia, oa, ob, ia, ob, ib]);
        colors.extend([color, mid, mid, mid, clear, clear, mid, clear, mid]);
    }
    shape.triangles(points, colors)
}

/// A small deterministic hash in 0..1, for stable scatter.
pub fn hash01(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9e37_79b9) ^ 0x85eb_ca6b;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2c1b_3c6d);
    x ^= x >> 12;
    (x & 0xffff) as f32 / 65535.0
}
