//! The lit room behind the interface: smoked amber haze, out-of-focus lights and a vignette,
//! with thin edge furniture and micro labels framing the screen.

use rune::{Color, El, Shape, canvas_with, el, text};

use super::theme::*;

/// The glass catches a broad skylight and two out-of-focus amber lamps.
/// This static layer has no clock and needs no full-window blur pass.
fn bokeh(w: f32, h: f32) -> El {
    let mut room = el().absolute(0.0, 0.0).w_full().h_full().a11y_hidden();
    for (x, y, rx, ry, color) in [
        (0.79, -0.035, 0.62, 0.32, 0xffe7d6a4),
        (0.08, 0.96, 0.66, 0.58, 0xffdfc79b),
        (0.18, 0.10, 0.18, 0.42, 0xce723955),
        (0.54, 0.15, 0.13, 0.095, 0xffac6746),
        (0.25, 0.42, 0.12, 0.23, 0xf98a285b),
        (0.81, 0.44, 0.14, 0.28, 0xc461203d),
        (0.52, 0.95, 0.22, 0.14, 0xe4b48333),
    ] {
        let c = Color::srgba(color);
        room = room.child(el().absolute(0.0, 0.0).w_full().h_full().radial_gradient(
            [x, y],
            [rx * w, ry * h],
            [
                (0.0, c),
                (0.35, Color { a: c.a * 0.6, ..c }),
                (1.0, Color { a: 0.0, ..c }),
            ],
        ));
    }
    room.child(
        canvas_with(|[w, h], _| {
            let mut lamps = Shape::new();
            for (x, y, ww, hh, c) in [
                (0.279, 0.371, 0.057, 0.135, 0xffae4ac5),
                (0.785, 0.34, 0.081, 0.19, 0xff7716ae),
                (0.14, 0.75, 0.08, 0.155, 0xffcc8470),
                (0.48, 0.12, 0.069, 0.053, 0xfab1783b),
            ] {
                lamps = lamps.rect([x * w, y * h, ww * w, hh * h], Color::srgba(c));
            }
            lamps
        })
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .blur(19.0),
    )
    .cache()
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

fn edge_label(t: &str, x: f32, y: f32, left: bool) -> El {
    text(t.to_string())
        .font(micro(8.0))
        .color(Color::srgba(0xd4a86a80))
        .absolute(x, y)
        .w(150.0)
        .h(12.0)
        .rotate(if left {
            -std::f32::consts::FRAC_PI_2
        } else {
            std::f32::consts::FRAC_PI_2
        })
}

pub fn view(w: f32, h: f32) -> El {
    let mut layer = el()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(window_bg())
        .radial_gradient(
            [0.4, 0.5],
            [w * 0.75, h * 0.8],
            [
                (0.0, Color::srgb(0x1c1716)),
                (0.45, Color::srgb(0x191412)),
                (1.0, Color::srgb(0x151213)),
            ],
        )
        .child(bokeh(w, h))
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .radial_gradient(
                    [0.5, 0.5],
                    [w * 0.72, h * 0.78],
                    [(0.55, Color::TRANSPARENT), (1.0, Color::srgba(0x05030233))],
                )
                .a11y_hidden(),
        )
        // Smoke along the lower edge keeps the legend and footer readable over the haze.
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .radial_gradient(
                    [0.5, 1.04],
                    [w * 1.1, h * 0.26],
                    [
                        (0.0, Color::srgba(0x0c0907e0)),
                        (0.45, Color::srgba(0x0c0907b8)),
                        (1.0, Color::srgba(0x0c090700)),
                    ],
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
    layer.a11y_hidden()
}
