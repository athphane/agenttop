//! The lit room behind the interface: smoked amber haze, out-of-focus lights and a vignette,
//! with thin edge furniture and micro labels framing the screen.

use rune::{Color, El, Shape, canvas_with, col, el, text};

use super::theme::*;

/// Out-of-focus lights, drawn soft and then blurred so they read as depth behind the glass.
fn bokeh(elapsed: f32) -> El {
    canvas_with(move |[w, h], _| {
        let mut shape = Shape::new();
        let tones = [
            Color::srgba(0xe8963a60),
            Color::srgba(0xc0682a55),
            Color::srgba(0xf0cf9430),
            Color::srgba(0x8a5a3030),
            Color::srgba(0xffb24a44),
        ];
        for i in 0..18u32 {
            let drift = elapsed / 9000.0 + i as f32;
            let x = hash01(i * 3 + 1) * w + 14.0 * drift.sin();
            let y = hash01(i * 3 + 2) * h + 9.0 * (drift * 0.7).cos();
            let r = 40.0 + hash01(i * 3 + 3) * 150.0;
            shape = glow_fan(shape, x, y, r, tones[i as usize % tones.len()]);
        }
        // Two lit shelves of light, like lamps behind frosted glass.
        shape = glow_fan(
            shape,
            w * 0.08,
            h * 0.44,
            h * 0.22,
            Color::srgba(0xff9d3a55),
        );
        shape = glow_fan(
            shape,
            w * 0.82,
            h * 0.38,
            h * 0.26,
            Color::srgba(0xe0782e44),
        );
        shape = glow_fan(shape, w * 0.45, h * 0.86, h * 0.2, Color::srgba(0xf0c27a26));
        shape
    })
    .absolute(0.0, 0.0)
    .w_full()
    .h_full()
    .blur(26.0)
    .a11y_hidden()
}

/// Hairline frame, edge brackets and corner ticks.
fn furniture() -> El {
    canvas_with(|[w, h], _| {
        let line = Color::srgba(0xc8a06a3a);
        let bright = Color::srgba(0xe6b8705a);
        let mut s = Shape::new();
        let m = 12.0;
        // Side brackets: a long vertical rule with rounded hooks at each end.
        for (x, dir) in [(m + 6.0, 1.0f32), (w - m - 6.0, -1.0)] {
            for (y0, y1) in [(h * 0.16, h * 0.48), (h * 0.54, h * 0.86)] {
                let mut pts = vec![[x + dir * 10.0, y0]];
                pts.extend(arc(
                    x + dir * 10.0,
                    y0 + 10.0,
                    10.0,
                    -std::f32::consts::FRAC_PI_2,
                    if dir > 0.0 {
                        -std::f32::consts::PI
                    } else {
                        0.0
                    },
                    6,
                ));
                pts.push([x, y1 - 10.0]);
                pts.extend(arc(
                    x + dir * 10.0,
                    y1 - 10.0,
                    10.0,
                    if dir > 0.0 { std::f32::consts::PI } else { 0.0 },
                    std::f32::consts::FRAC_PI_2,
                    6,
                ));
                s = s.stroke(pts, 1.0, line);
            }
        }
        // Corner ticks.
        for (x, y, dx, dy) in [
            (m, m, 1.0, 1.0),
            (w - m, m, -1.0, 1.0),
            (m, h - m, 1.0, -1.0),
            (w - m, h - m, -1.0, -1.0),
        ] {
            s = s.stroke(
                vec![[x + dx * 14.0, y], [x, y], [x, y + dy * 14.0]],
                1.0,
                bright,
            );
        }
        s
    })
    .absolute(0.0, 0.0)
    .w_full()
    .h_full()
    .a11y_hidden()
}

fn micro_label(t: &str, color: Color) -> El {
    text(t.to_string()).font(micro(9.0)).color(color)
}

/// A rotated label running up a side edge.
fn edge_label(t: &str, x: f32, y: f32, left: bool) -> El {
    micro_label(t, Color::srgba(0xd4a86a80))
        .absolute(x, y)
        .w(150.0)
        .h(12.0)
        .rotate(if left {
            -std::f32::consts::FRAC_PI_2
        } else {
            std::f32::consts::FRAC_PI_2
        })
}

pub fn view(w: f32, h: f32, elapsed: f32, top_left: String, top_right: String) -> El {
    let dim = Color::srgba(0xd4a86a8c);
    let mut layer = el()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(window_bg())
        .radial_gradient(
            [0.4, 0.5],
            [w * 0.75, h * 0.8],
            [
                (0.0, Color::srgb(0x3a2a1b)),
                (0.45, Color::srgb(0x21170f)),
                (1.0, Color::srgb(0x0c0907)),
            ],
        )
        .child(bokeh(elapsed))
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .radial_gradient(
                    [0.5, 0.5],
                    [w * 0.72, h * 0.78],
                    [(0.55, Color::TRANSPARENT), (1.0, Color::srgba(0x050302d0))],
                )
                .a11y_hidden(),
        )
        .child(furniture());
    for (i, y) in [h * 0.2, h * 0.6].into_iter().enumerate() {
        let caption = if i == 0 {
            "STRUCTURE 02.45"
        } else {
            "AGENT ARCHIVE 01.20"
        };
        layer = layer
            .child(edge_label(caption, -68.0, y + 60.0, true))
            .child(edge_label(caption, w - 82.0, y + 60.0, false));
    }
    layer
        .child(micro_label(&top_left, dim).absolute(26.0, h - 21.0))
        .child(
            col()
                .absolute(w - 426.0, h - 21.0)
                .w(400.0)
                .items_end()
                .child(micro_label(&top_right, dim)),
        )
        .a11y_hidden()
}
