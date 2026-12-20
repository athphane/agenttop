//! Colours, type and small geometry helpers.

use rune::tok::Family;
use rune::{Color, TextStyle};

pub fn window_bg() -> Color {
    Color::srgb(0x151517)
}
pub fn panel_bg() -> Color {
    Color::srgb(0x1b1b1e)
}
pub fn ink() -> Color {
    Color::srgb(0xf4f4f5)
}
pub fn muted() -> Color {
    Color::srgb(0xa5a5ad)
}
pub fn rule() -> Color {
    Color::srgb(0x303033)
}
pub fn accent() -> Color {
    Color::srgb(0x70e3b4)
}
pub fn amber() -> Color {
    Color::srgb(0xf0ba71)
}
pub fn danger() -> Color {
    Color::srgb(0xff808b)
}
pub fn blue() -> Color {
    Color::srgb(0x87bfff)
}
pub fn gold() -> Color {
    Color::srgb(0xf5bd74)
}
pub fn red() -> Color {
    Color::srgb(0xff818d)
}
pub fn idle_bar() -> Color {
    Color::srgb(0x55555c)
}
pub fn button_ink() -> Color {
    Color::srgb(0xd0d0d4)
}
pub fn border_soft() -> Color {
    Color::srgb(0x3d3d42)
}
pub fn hover_bg() -> Color {
    Color::srgb(0x2c2c30)
}
pub fn press_bg() -> Color {
    Color::srgb(0x353538)
}
pub fn field_border() -> Color {
    Color::srgb(0x39393d)
}
pub fn row_hover() -> Color {
    Color::srgb(0x222225)
}
pub fn row_picked() -> Color {
    Color::srgb(0x26292a)
}
pub fn row_rule() -> Color {
    Color::srgb(0x2b2b2e)
}
pub fn subtle() -> Color {
    Color::srgb(0xc6c6ca)
}
pub fn selection_bg() -> Color {
    Color::srgb(0x28574a)
}

pub fn sans(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

pub fn mono_font(size: f32) -> TextStyle {
    TextStyle::new(size, 400.0).family(Family::SystemMono)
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
        _ => Color::srgb(0x818188),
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
