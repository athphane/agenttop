//! Orbit: a stable ring of sessions around the selected session's polar activity plot.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use rune::{Color, Cursor, Cx, El, Shape, canvas_with, col, el, row, text};

use crate::sampler::Session;
use crate::sampler::log::Action;

use super::theme::*;
use super::{State, label};

fn mint() -> Color {
    accent()
}

/// Colour of an action: red failed, gold write target, green command, blue read.
fn hue(a: Option<&Action>) -> Color {
    match a {
        None => Color::srgb(0x707983),
        Some(a) if a.outcome == "Failed" => red(),
        Some(a) if a.files.iter().any(|f| f.operation != "Read") => gold(),
        Some(a) if !a.command.is_empty() => mint(),
        Some(_) => blue(),
    }
}

fn actions(s: &Session) -> Vec<&Action> {
    s.live.iter().chain(&s.actions).collect()
}

struct Sat {
    selected: bool,
    working: bool,
    sides: usize,
    tint: Color,
    hues: Vec<Color>,
    first: Color,
    pulse: Option<f32>,
}

/// Field geometry shared by the canvas and the label overlay.
#[derive(Clone, Copy)]
struct Field {
    w: f32,
    h: f32,
    n: usize,
}

impl Field {
    fn cx(&self) -> f32 {
        self.w / 2.0
    }
    fn cy(&self) -> f32 {
        self.h / 2.0
    }
    fn rx(&self) -> f32 {
        (self.cx() - (self.w * 0.16).min(110.0)).max(1.0)
    }
    fn ry(&self) -> f32 {
        let cy = self.cy();
        let inset = if self.n % 2 == 1 {
            (cy * 0.36).min(82.0)
        } else {
            (cy * 0.26).min(55.0)
        };
        (cy - inset).max(1.0)
    }
    fn radius(&self) -> f32 {
        (self.rx() * 0.57).min(self.ry() * 0.65).min(165.0)
    }
    fn node(&self) -> f32 {
        (self.radius() * 0.29).clamp(18.0, 38.0)
    }
    fn angle(&self, i: usize) -> f32 {
        let n = self.n.max(1) as f32;
        let offset = if self.n == 1 {
            0.0
        } else if self.n.is_multiple_of(4) {
            PI / n
        } else if self.n % 2 == 1 {
            -FRAC_PI_2
        } else {
            0.0
        };
        TAU * i as f32 / n + offset
    }
    fn pos(&self, i: usize, t: f32) -> [f32; 2] {
        let a = self.angle(i) + 0.62 * (1.0 - t);
        [
            self.cx() + self.rx() * t * a.cos(),
            self.cy() + self.ry() * t * a.sin(),
        ]
    }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let sessions = &s.frame.sessions;
    let size = cx.layout_size("orbit-field");
    let (fw, fh) = size.map_or((800.0, 600.0), |[w, h]| (w, h));
    let (ww, wh) = cx
        .layout_size("orbit")
        .map_or((fw, fh + 100.0), |[w, h]| (w, h));
    let per_page = if ww < 640.0 || wh < 505.0 { 6 } else { 8 };
    let ordered: Vec<&Session> = s
        .order
        .iter()
        .filter_map(|k| sessions.iter().find(|x| &x.id == k))
        .collect();
    let current = s.selected_session();
    let current_id = current.map(|c| c.id.as_str()).unwrap_or("");
    let pages = ordered.len().div_ceil(per_page).max(1);
    let page = ordered
        .iter()
        .position(|x| x.id == current_id)
        .map_or(0, |i| i / per_page);
    let shown: Vec<&Session> = ordered
        .iter()
        .skip(page * per_page)
        .take(per_page)
        .copied()
        .collect();
    let recent: Vec<&Action> = current
        .map(|c| actions(c).into_iter().take(48).collect())
        .unwrap_or_default();
    let elapsed = s.elapsed as f32;

    let sats: Vec<Sat> = shown
        .iter()
        .map(|x| {
            let selected = x.id == current_id;
            let working = x.data.status == "Working";
            let acts = actions(x);
            let pulse_start = s
                .pulses
                .iter()
                .find(|p| p.0 == x.id)
                .map_or(-2000.0, |p| p.2) as f32;
            let progress = ((elapsed - pulse_start) / 1250.0).min(1.0);
            Sat {
                selected,
                working,
                sides: 3 + x.id.chars().map(|c| c as usize).sum::<usize>() % 5,
                tint: if selected || working {
                    mint()
                } else {
                    Color::srgb(0x9ca9b7)
                },
                hues: acts.iter().take(16).map(|a| hue(Some(a))).collect(),
                first: hue(acts.first().copied()),
                pulse: (working && progress < 1.0 && !s.paused).then_some(progress),
            }
        })
        .collect();
    let recent_hues: Vec<Option<Color>> = (0..48)
        .map(|i| recent.get(i).map(|a| hue(Some(a))))
        .collect();
    let petals = 5 + recent.iter().filter(|a| !a.files.is_empty()).count() % 7;
    let density = (10 + recent.len() / 3).min(20);
    let core_spin = if current.is_some_and(|c| c.data.status == "Working") {
        (elapsed % 64000.0) * TAU / 64000.0
    } else {
        0.0
    };
    let has_core = current.is_some();
    let n = shown.len();

    let canvas = canvas_with(move |[w, h], _| {
        let f = Field { w, h, n };
        let mut shape = Shape::new();
        let (x0, y0) = (f.cx(), f.cy());
        let dot_c = Color::srgb(0x303337);
        let mut gx = x0 % 32.0;
        while gx < w {
            let mut gy = y0 % 32.0;
            while gy < h {
                shape = shape.rect([gx, gy, 1.2, 1.2], dot_c);
                gy += 32.0;
            }
            gx += 32.0;
        }
        if n == 0 {
            return shape;
        }
        for (k, c) in [(0.76, 0x292e32), (1.06, 0x292e32), (1.0, 0x40474c)] {
            shape = shape.stroke(
                ellipse(x0, y0, f.rx() * k, f.ry() * k, 96),
                1.0,
                Color::srgb(c),
            );
        }
        for (i, sat) in sats.iter().enumerate() {
            let spoke: Vec<[f32; 2]> = (0..=24).map(|j| f.pos(i, j as f32 / 24.0)).collect();
            let c = if sat.selected {
                Color::srgb(0x69d8b0)
            } else if sat.working {
                Color::srgb(0x458f80)
            } else {
                Color::srgb(0x474e55)
            };
            shape = shape.stroke(spoke, if sat.selected { 1.6 } else { 1.0 }, c);
        }
        let r = f.node();
        for (i, sat) in sats.iter().enumerate() {
            let [px, py] = f.pos(i, 1.0);
            if let Some(p) = sat.pulse {
                let c = Color {
                    a: 1.0 - p,
                    ..sat.first
                };
                shape = shape.stroke(ring(px, py, r * (1.0 + 0.75 * p), 48), 1.0, c);
            }
            if sat.working {
                let t = (elapsed % 2600.0) / 2600.0;
                let [qx, qy] = f.pos(i, 1.0 - t * 0.65);
                shape = shape.fill(circle(qx, qy, 3.0, 12), sat.first);
            }
            shape = shape.fill(
                circle(px, py, r, 48),
                if sat.selected {
                    Color::srgb(0x15362f)
                } else {
                    Color::srgb(0x1b2025)
                },
            );
            shape = shape.stroke(
                ring(px, py, r, 48),
                if sat.selected { 2.0 } else { 1.0 },
                sat.tint,
            );
            let spin = if sat.working {
                (elapsed % 24000.0) * TAU / 24000.0
            } else {
                0.0
            };
            let sides = sat.sides as f32;
            for j in 0..3 {
                let poly: Vec<[f32; 2]> = (0..=sat.sides)
                    .map(|k| {
                        let a = TAU * k as f32 / sides + TAU * j as f32 / (3.0 * sides) + spin;
                        [px + 0.62 * r * a.cos(), py + 0.62 * r * a.sin()]
                    })
                    .collect();
                shape = shape.stroke(poly, 1.1, sat.tint);
            }
            shape = shape.fill(circle(px, py, 2.0, 12), sat.tint);
            for (k, c) in sat.hues.iter().enumerate() {
                let a = -FRAC_PI_2 + TAU * k as f32 / 16.0 + spin;
                shape = shape.stroke(arc(px, py, r - 5.0, a, a + 0.27, 6), 2.2, *c);
            }
        }
        if has_core {
            let rr = f.radius();
            shape = shape.fill(circle(x0, y0, rr, 96), Color::srgb(0x151c1d));
            shape = shape.stroke(ring(x0, y0, rr, 96), 1.0, Color::srgb(0x394348));
            // Newest first, clockwise from 12 o'clock, with a slot per operation.
            for (i, c) in recent_hues.iter().enumerate() {
                let a = -FRAC_PI_2 + TAU * i as f32 / 48.0;
                let (col, width) = match c {
                    Some(c) => (*c, (rr * 0.035).min(4.0)),
                    None => (Color::srgb(0x3e494b), 1.0),
                };
                shape = shape.stroke(arc(x0, y0, rr * 0.94, a, a + 0.091, 4), width, col);
            }
            // A twisted torus projected into concentric, phase-shifted harmonic curves.
            let width = (rr * 0.006).max(0.65);
            for k in 0..density {
                let q = TAU * k as f32 / density as f32;
                let base = if k % 3 == 0 {
                    Color::srgb(0x7fbcf6)
                } else {
                    Color::srgb(0x65e3b3)
                };
                let c = Color {
                    a: 0.42 + 0.23 * q.cos(),
                    ..base
                };
                let curve: Vec<[f32; 2]> = (0..=120)
                    .map(|i| {
                        let a = TAU * i as f32 / 120.0;
                        let b = a * petals as f32 + q;
                        let len = rr * (0.636 + 0.157 * b.cos() + 0.07 * q.cos());
                        let theta = a + 0.104 * b.sin() + 0.09 * q.cos() + core_spin;
                        [x0 + len * theta.cos(), y0 + len * theta.sin()]
                    })
                    .collect();
                shape = shape.stroke(curve, width, c);
            }
        }
        shape
    })
    .key("orbit-canvas")
    .absolute(0.0, 0.0)
    .w_full()
    .h_full()
    .a11y_hidden();

    // Labels and click targets sit over the canvas at the same geometry.
    let f = Field { w: fw, h: fh, n };
    let mut field = el()
        .key("orbit-field")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(canvas);
    if n == 0 {
        field = field.child(
            col()
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .center()
                .child(label("Waiting for a local agent", 14.0, ink())),
        );
    }
    let r = f.node();
    let box_w = (fw * 0.30)
        .min(176.0)
        .min(if n > 6 { fw * 0.215 } else { 176.0 });
    for (i, x) in shown.iter().enumerate() {
        let [px, py] = f.pos(i, 1.0);
        let above = py < f.cy() - r * 1.3;
        let selected = x.id == current_id;
        let id = x.id.clone();
        let project = if x.project == "~" {
            format!("~ / {}", x.data.origin)
        } else if x.project.is_empty() {
            "—".into()
        } else {
            x.project.clone()
        };
        let caption = format!("{} · {}", x.agent, x.data.status);
        let label_box = col()
            .w(box_w)
            .h(38.0)
            .radius(5.0)
            .fill(Color::srgba(0x1b1b1ef2))
            .items_center()
            .justify_center()
            .child(
                text(project.clone())
                    .font(sans(13.0, 600.0))
                    .color(if selected {
                        mint()
                    } else {
                        Color::srgb(0xeceef0)
                    })
                    .truncate()
                    .max_w(box_w - 8.0),
            )
            .child(
                label(caption, if fw < 650.0 { 10.0 } else { 11.0 }, muted())
                    .truncate()
                    .max_w(box_w - 8.0),
            );
        let top = if above { py - r - 42.0 } else { py - r };
        let mut sat = col()
            .key(format!("satellite-{i}"))
            .role("button")
            .label(format!("{project}, {}", x.data.status))
            .absolute(px - box_w / 2.0, top)
            .w(box_w)
            .items_center()
            .cursor(Cursor::Pointer)
            .focusable(true);
        if above {
            sat = sat
                .child(label_box)
                .child(el().h(4.0))
                .child(el().size(r * 2.0, r * 2.0));
        } else {
            sat = sat
                .child(el().size(r * 2.0, r * 2.0))
                .child(el().h(4.0))
                .child(label_box);
        }
        field = field.child(sat.on_press(move |s: &mut State, tx: &mut rune::Tx| {
            tx.blur();
            s.select(id.clone());
        }));
    }
    if has_core {
        let rr = f.radius();
        field = field.child(
            col()
                .absolute(f.cx() - rr, f.cy() - rr)
                .size(rr * 2.0, rr * 2.0)
                .center()
                .child(
                    text(recent.len().to_string())
                        .font(sans((rr * 0.29).min(34.0), 600.0))
                        .color(ink()),
                )
                .child(label("actions", (rr * 0.135).min(13.0), muted())),
        );
    }

    let working = sessions
        .iter()
        .filter(|x| x.data.status == "Working")
        .count();
    let step = |key: &'static str, glyph: &'static str, enabled: bool, target: Option<String>| {
        el().key(key)
            .role("button")
            .label(if key == "page-prev" {
                "Previous page"
            } else {
                "Next page"
            })
            .size(30.0, 28.0)
            .center()
            .radius(4.0)
            .border(1.0, Color::srgb(0x3b3b41))
            .hover_fill(Color::srgb(0x303437))
            .cursor(Cursor::Pointer)
            .hidden(pages <= 1)
            .child(text(glyph).font(sans(19.0, 400.0)).color(if enabled {
                mint()
            } else {
                Color::srgb(0x696970)
            }))
            .on_press(move |s: &mut State| {
                if let Some(t) = &target {
                    s.select(t.clone());
                }
            })
    };
    let target = |p: isize| -> Option<String> {
        if p < 0 {
            return None;
        }
        ordered.get(p as usize * per_page).map(|x| x.id.clone())
    };
    let header = row()
        .w_full()
        .padding(18.0)
        .gap(10.0)
        .items_center()
        .child(text("Session orbits").font(sans(16.0, 600.0)).color(ink()))
        .child(label(
            format!("{working} working  /  {} open", sessions.len()),
            12.0,
            muted(),
        ))
        .child(el().grow(1.0))
        .child(step("page-prev", "‹", page > 0, target(page as isize - 1)))
        .child(label(format!("{} / {pages}", page + 1), 12.0, muted()).hidden(pages <= 1))
        .child(step(
            "page-next",
            "›",
            page + 1 < pages,
            target(page as isize + 1),
        ))
        .child(
            label("Select a session to inspect it", 12.0, muted())
                .hidden(pages != 1 || ww <= 610.0),
        );
    let mut legend = row().w_full().padding(17.0).gap(7.0).items_center();
    for (name, c) in [
        ("Command", mint()),
        ("Write target", gold()),
        ("Read", blue()),
        ("Failed", red()),
    ] {
        legend = legend
            .child(el().size(7.0, 7.0).radius(2.0).fill(c))
            .child(label(name, 12.0, muted()).mr(6.0));
    }
    legend = legend
        .child(el().grow(1.0))
        .child(label("Newest at 12 o’clock  ·  clockwise", 12.0, muted()).hidden(ww <= 650.0));

    col()
        .key("orbit")
        .w_full()
        .h_full()
        .child(header)
        .child(field)
        .child(legend)
}
