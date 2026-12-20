//! Orbit, drawn as a lit archive: sessions are cards turning on a curved shelf, and the
//! selected session's recent actions sit on a ring of glyph nodes around a cymatic core.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use rune::{Color, Cursor, Cx, El, Shape, Spring, canvas_with, col, el, row, text};

use crate::sampler::Session;
use crate::sampler::log::Action;
use crate::sampler::redact::exe_name;

use super::State;
use super::theme::*;

const SLOTS: usize = 48;
const INNER: usize = 24;

fn actions(s: &Session) -> Vec<&Action> {
    s.live.iter().chain(&s.actions).collect()
}

/// How an action reads on the ring.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Command,
    Write,
    Read,
    Failed,
}

fn kind(a: &Action) -> Kind {
    if a.outcome == "Failed" {
        Kind::Failed
    } else if a.files.iter().any(|f| f.operation != "Read") {
        Kind::Write
    } else if !a.command.is_empty() {
        Kind::Command
    } else {
        Kind::Read
    }
}

fn tone(k: Kind) -> Color {
    match k {
        Kind::Command => cream(),
        Kind::Write => copper(),
        Kind::Read => tan(),
        Kind::Failed => danger(),
    }
}

/// The letter a node shows: the program a command runs, or the file it touches.
fn glyph(a: &Action) -> String {
    let word = if a.command.is_empty() {
        a.files
            .first()
            .map(|f| f.path.rsplit(['/', '\\']).next().unwrap_or("").to_string())
            .unwrap_or_default()
    } else {
        let first = a.command.split_whitespace().next().unwrap_or("");
        exe_name(first).to_string()
    };
    word.chars()
        .find(|c| c.is_alphanumeric())
        .map_or("·".into(), |c| c.to_uppercase().collect())
}

/// Field geometry shared by the canvases and the element overlay.
#[derive(Clone, Copy)]
struct Field {
    w: f32,
    h: f32,
}

impl Field {
    /// Shelf radius and centre: the arc bulges right, its front card at `front_x`.
    fn shelf_r(&self) -> f32 {
        (self.h * 0.42).min(self.w * 0.34).max(80.0)
    }
    fn front_x(&self) -> f32 {
        (self.w * 0.21).max(self.card_w() * 0.9)
    }
    fn shelf_c(&self) -> [f32; 2] {
        [self.front_x() - self.shelf_r(), self.h * 0.5]
    }
    fn card_w(&self) -> f32 {
        (self.w * 0.135).clamp(70.0, 132.0)
    }
    fn card_h(&self) -> f32 {
        self.card_w() * 1.36
    }
    fn ring_c(&self) -> [f32; 2] {
        [self.w * 0.64, self.h * 0.5]
    }
    fn ring_r(&self) -> f32 {
        (self.h * 0.36).min(self.w * 0.22).max(60.0)
    }
    fn node(&self) -> f32 {
        (self.ring_r() * 0.085).clamp(7.0, 14.0)
    }
    /// Slot `i` on the ring: newest first, clockwise from 12 o'clock; inner ring then outer.
    fn slot(&self, i: usize) -> [f32; 2] {
        let [x, y] = self.ring_c();
        let rr = self.ring_r();
        let (r, a) = if i < INNER {
            (rr * 0.79, -FRAC_PI_2 + TAU * i as f32 / INNER as f32)
        } else {
            let j = i - INNER;
            (rr, -FRAC_PI_2 + TAU * (j as f32 + 0.5) / INNER as f32)
        };
        [x + r * a.cos(), y + r * a.sin()]
    }
    fn inner_of(&self, i: usize) -> [f32; 2] {
        let [x, y] = self.ring_c();
        let rr = self.ring_r();
        let j = i - INNER;
        let a = -FRAC_PI_2 + TAU * (j as f32 + 0.5) / INNER as f32;
        [x + rr * 0.86 * a.cos(), y + rr * 0.86 * a.sin()]
    }
}

/// Pose of a card on the shelf, `d` places from the selected one.
struct Pose {
    x: f32,
    y: f32,
    depth: f32,
    turn: f32,
    shown: bool,
}

fn pose(f: Field, d: f32) -> Pose {
    let theta = d * 0.56;
    let [cx, cy] = f.shelf_c();
    let r = f.shelf_r();
    Pose {
        x: cx + r * theta.cos(),
        y: cy + r * 1.22 * theta.sin(),
        depth: theta.cos().max(0.0),
        turn: 0.45 * theta.abs().min(1.2),
        shown: theta.abs() <= 1.2,
    }
}

/// A routed connector: straight runs joined by quarter-round elbows.
fn route(points: &[[f32; 2]], bend: f32) -> Vec<[f32; 2]> {
    let mut out = vec![points[0]];
    for k in 1..points.len() - 1 {
        let (a, b, c) = (points[k - 1], points[k], points[k + 1]);
        let ab = [b[0] - a[0], b[1] - a[1]];
        let bc = [c[0] - b[0], c[1] - b[1]];
        let la = (ab[0].hypot(ab[1])).max(1e-3);
        let lc = (bc[0].hypot(bc[1])).max(1e-3);
        let r = bend.min(la / 2.0).min(lc / 2.0);
        let p0 = [b[0] - ab[0] / la * r, b[1] - ab[1] / la * r];
        let p2 = [b[0] + bc[0] / lc * r, b[1] + bc[1] / lc * r];
        for i in 0..=6 {
            let t = i as f32 / 6.0;
            let u = 1.0 - t;
            out.push([
                u * u * p0[0] + 2.0 * u * t * b[0] + t * t * p2[0],
                u * u * p0[1] + 2.0 * u * t * b[1] + t * t * p2[1],
            ]);
        }
    }
    out.push(points[points.len() - 1]);
    out
}

/// A small ring with a lit centre, used as a junction on connectors.
fn junction(shape: Shape, x: f32, y: f32, lit: bool) -> Shape {
    let c = if lit { glow() } else { cream() };
    shape
        .stroke(ring(x, y, 5.0, 24), 1.2, c)
        .fill(circle(x, y, 2.0, 12), c)
}

fn dots_along(mut shape: Shape, pts: &[[f32; 2]], every: f32, color: Color) -> Shape {
    let mut acc = every * 0.5;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        while acc < len {
            let t = acc / len;
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            shape = shape.fill(circle(p[0], p[1], 1.3, 8), color);
            acc += every;
        }
        acc -= len;
    }
    shape
}

/// Sand-like particles settling into a standing wave on a disc, seen at a low angle.
fn cymatics(rc: f32, t: f32, energy: f32) -> El {
    canvas_with(move |[w, h], _| {
        let (cx, cy) = (w / 2.0, h / 2.0);
        let mut s = Shape::new();
        let rings = 18;
        for k in 1..=rings {
            let u = k as f32 / rings as f32;
            let rr = rc * u;
            let count = (TAU * rr / 2.6).max(8.0) as usize;
            for j in 0..count {
                let phi = TAU * j as f32 / count as f32;
                // Two standing modes: six lobes around, ripples outward.
                let wave = 0.6 * (6.0 * phi + 0.4 * t).cos() * (PI * 3.0 * u - 0.6 * t).sin()
                    + 0.4 * (PI * 5.0 * u + 0.9 * t).cos();
                let ridge = wave.max(0.0);
                let fade = 1.0 - u * u * 0.6;
                let lift = wave * rc * 0.11 * energy * (1.0 - u * 0.5);
                let x = cx + rr * phi.cos();
                let y = cy + rr * 0.34 * phi.sin() - lift;
                let c = Color {
                    a: (0.08 + 0.85 * ridge * ridge) * fade,
                    ..if ridge > 0.7 { glow() } else { cream() }
                };
                let size = 0.9 + 1.1 * ridge;
                s = s.rect([x - size / 2.0, y - size / 2.0, size, size], c);
            }
        }
        s
    })
    .a11y_hidden()
}

fn micro_text(t: impl Into<String>, size: f32, color: Color) -> El {
    text(t.into()).font(micro(size)).color(color)
}

/// One session as a card on the shelf.
fn card(f: Field, x: &Session, d: f32, selected: bool) -> El {
    let p = pose(f, d);
    let (cw, ch) = (f.card_w(), f.card_h());
    let working = x.data.status == "Working";
    let project = if x.project == "~" {
        format!("~ / {}", x.data.origin)
    } else if x.project.is_empty() {
        "—".into()
    } else {
        x.project.clone()
    };
    let title = project.to_uppercase().replace(['-', '_'], " ");
    let mut c = col()
        .key(format!("card-{}", x.id))
        .role("button")
        .label(format!("{project}, {}", x.data.status))
        .focusable(true)
        .cursor(Cursor::Pointer)
        .absolute(p.x - cw / 2.0, p.y - ch / 2.0)
        .size(cw, ch)
        .radius(3.0)
        .origin(0.0, 0.5)
        .perspective(700.0)
        .rotate_y(p.turn)
        .scale(0.52 + 0.48 * p.depth)
        .opacity(if p.shown { 0.22 + 0.78 * p.depth } else { 0.0 })
        .blur(if selected {
            0.0
        } else {
            (1.0 - p.depth) * 4.5 + 0.2
        })
        .motion(Spring::new(0.75, 0.04))
        .padding(cw * 0.07)
        .items_center();
    if selected {
        c = c
            .gradient(Color::srgb(0xf8d483), Color::srgb(0xd8973c))
            .border(1.0, Color::srgb(0xffe4a8))
            .shadow(0.0, 46.0, Color::srgba(0xf5b83d90))
            .child(
                col()
                    .w_full()
                    .grow(1.0)
                    .radius(2.0)
                    .border(1.0, Color::srgba(0x7a4a1490))
                    .padding(cw * 0.06)
                    .items_center()
                    .justify_center()
                    .gap(cw * 0.05)
                    .child(
                        text("◇")
                            .font(sans(cw * 0.15, 400.0))
                            .color(Color::srgb(0x6a3d0e)),
                    )
                    .child(
                        text(title)
                            .font(sans(cw * 0.1, 700.0).tracking(cw * 0.008))
                            .color(Color::srgb(0x4a2a0a))
                            .align(rune::Align::Center)
                            .wrap()
                            .max_w(cw * 0.76),
                    )
                    .child(
                        text("◇")
                            .font(sans(cw * 0.15, 400.0))
                            .color(Color::srgb(0x6a3d0e)),
                    ),
            );
    } else {
        c = c
            .gradient(Color::srgba(0xa8825aa0), Color::srgba(0x4a3524b0))
            .border(1.0, Color::srgba(0xe0b8804a))
            .child(
                col()
                    .w_full()
                    .grow(1.0)
                    .radius(2.0)
                    .border(1.0, Color::srgba(0xf0d0a028))
                    .padding(cw * 0.06)
                    .items_center()
                    .justify_center()
                    .child(
                        text(title)
                            .font(sans(cw * 0.085, 600.0))
                            .color(Color::srgba(0xf6e4c4c0))
                            .align(rune::Align::Center)
                            .wrap()
                            .max_w(cw * 0.76),
                    ),
            );
    }
    let foot = row()
        .w_full()
        .pt(4.0)
        .items_center()
        .gap(4.0)
        .child(el().size(5.0, 5.0).radius(2.5).fill(if working {
            accent()
        } else {
            state_color(&x.data.status)
        }))
        .child(
            micro_text(
                x.agent.to_uppercase(),
                (cw * 0.07).max(7.0),
                if selected {
                    Color::srgb(0x5a3510)
                } else {
                    Color::srgba(0xf2e2c2a0)
                },
            )
            .truncate(),
        );
    let id = x.id.clone();
    c.child(foot)
        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
            tx.blur();
            s.select(id.clone());
        })
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let sessions = &s.frame.sessions;
    let (fw, fh) = cx
        .layout_size("orbit-field")
        .map_or((800.0, 600.0), |[w, h]| (w, h));
    let f = Field { w: fw, h: fh };
    let ordered: Vec<&Session> = s
        .order
        .iter()
        .filter_map(|k| sessions.iter().find(|x| &x.id == k))
        .collect();
    let current = s.selected_session();
    let current_id = current.map(|c| c.id.as_str()).unwrap_or("");
    let sel = ordered.iter().position(|x| x.id == current_id).unwrap_or(0);
    let n = ordered.len();
    let recent: Vec<&Action> = current
        .map(|c| actions(c).into_iter().take(SLOTS).collect())
        .unwrap_or_default();
    let elapsed = s.elapsed as f32;
    let working_now = current.is_some_and(|c| c.data.status == "Working");

    // Ring nodes: colour, filled, and whether it is the newest.
    let nodes: Vec<Option<(Color, bool, bool)>> = (0..SLOTS)
        .map(|i| {
            recent.get(i).map(|a| {
                let k = kind(a);
                let filled = i < INNER || matches!(k, Kind::Write | Kind::Failed);
                (tone(k), filled, i == 0)
            })
        })
        .collect();
    let pulse = (elapsed % 2400.0) / 2400.0;
    let nodes_glow = nodes.clone();
    let has_core = current.is_some();

    // Ring, glow and connectors on one canvas under the elements.
    let ring_canvas = canvas_with(move |[w, h], _| {
        let f = Field { w, h };
        let mut s = Shape::new();
        if !has_core {
            return s;
        }
        let [rx, ry] = f.ring_c();
        let rr = f.ring_r();
        let nr = f.node();
        let line = Color::srgba(0xd8ae7066);
        let faint_line = Color::srgba(0xd8ae7030);
        // Guides.
        s = s.stroke(ring(rx, ry, rr * 0.58, 120), 1.0, line);
        s = s.stroke(ring(rx, ry, rr * 0.54, 120), 1.0, faint_line);
        s = s.stroke(ring(rx, ry, rr * 1.13, 120), 1.0, faint_line);
        for i in 0..72 {
            let a = TAU * i as f32 / 72.0;
            let (r0, r1) = if i % 6 == 0 {
                (rr * 0.6, rr * 0.64)
            } else {
                (rr * 0.6, rr * 0.615)
            };
            s = s.line(
                [rx + r0 * a.cos(), ry + r0 * a.sin()],
                [rx + r1 * a.cos(), ry + r1 * a.sin()],
                1.0,
                rune::LineCap::Butt,
                faint_line,
            );
        }
        // Spokes between the rings.
        for (i, node) in nodes.iter().enumerate().skip(INNER) {
            let [ox, oy] = f.slot(i);
            let [ix, iy] = f.inner_of(i);
            let c = if node.is_some() { line } else { faint_line };
            s = s.line([ix, iy], [ox, oy], 1.0, rune::LineCap::Round, c);
            s = s.fill(circle(ix, iy, 1.4, 8), c);
        }
        for (i, node) in nodes.iter().enumerate() {
            let [x, y] = f.slot(i);
            match node {
                None => {
                    s = s.stroke(ring(x, y, nr * 0.35, 16), 1.0, faint_line);
                }
                Some((c, filled, newest)) => {
                    if *filled {
                        let fill = if *newest { glow() } else { *c };
                        s = s.fill(circle(x, y, nr, 32), fill);
                        s = s.stroke(
                            ring(x, y, nr, 32),
                            1.0,
                            Color {
                                a: 0.9,
                                ..Color::srgb(0xfff1d0)
                            },
                        );
                    } else {
                        s = s.fill(circle(x, y, nr, 32), Color::srgba(0x1a120ca0));
                        s = s.stroke(ring(x, y, nr, 32), 1.2, *c);
                    }
                }
            }
        }
        s
    })
    .absolute(0.0, 0.0)
    .w_full()
    .h_full()
    .a11y_hidden();

    // Light: soft discs on their own layer, blurred so they bloom behind the crisp shapes.
    let glows = canvas_with(move |[w, h], _| {
        let f = Field { w, h };
        let mut s = Shape::new();
        if n == 0 {
            return s;
        }
        let nr = f.node();
        for (i, node) in nodes_glow.iter().enumerate() {
            if let Some((c, filled, newest)) = node {
                let [x, y] = f.slot(i);
                if *newest {
                    let k = 1.0 + 0.2 * (pulse * TAU).sin();
                    s = s.fill(circle(x, y, nr * 2.4 * k, 32), Color { a: 0.75, ..glow() });
                } else if *filled {
                    s = s.fill(circle(x, y, nr * 1.5, 24), Color { a: 0.3, ..*c });
                }
            }
        }
        let [_, cy] = f.shelf_c();
        let sx = f.front_x() + f.card_w() * 0.5 + 10.0;
        s = s.fill(circle(sx + 12.0, cy, 16.0, 24), Color::srgba(0xf5b83d90));
        let [rx, ry] = f.ring_c();
        s.fill(
            circle(rx, ry, f.ring_r() * 0.5, 64),
            Color::srgba(0xf5b83d14),
        )
    })
    .absolute(0.0, 0.0)
    .w_full()
    .h_full()
    .blur(9.0)
    .a11y_hidden();

    let connectors = canvas_with(move |[w, h], _| {
        let f = Field { w, h };
        let mut s = Shape::new();
        if n == 0 {
            return s;
        }
        let line = Color::srgba(0xe0b4746e);
        let [_, cy] = f.shelf_c();
        let sx = f.front_x() + f.card_w() * 0.5 + 10.0;
        let [rx, ry] = f.ring_c();
        let rr = f.ring_r();
        let lane = cy - (f.card_h() * 0.62).min(f.h * 0.2);
        let end_x = rx - rr - f.node() - 10.0;
        let path = route(
            &[
                [sx, cy],
                [sx + 34.0, cy],
                [sx + 34.0, lane],
                [end_x - 30.0, lane],
                [end_x - 30.0, ry],
                [end_x, ry],
            ],
            12.0,
        );
        s = s.stroke(path.clone(), 1.1, line);
        s = dots_along(s, &path, 26.0, Color::srgba(0xf2dcb090));
        // A lit run leaving the card.
        s = s.line([sx, cy], [sx + 30.0, cy], 2.4, rune::LineCap::Round, glow());
        s = junction(s, sx, cy, true);
        s = junction(s, end_x, ry, false);
        s = junction(s, (sx + end_x) / 2.0, lane, false);
        // Up and out to the inspector.
        let top = (ry - rr * 1.13).max(18.0);
        let exit = route(&[[rx, top], [rx, 14.0], [w - 4.0, 14.0]], 12.0);
        s = s.stroke(exit.clone(), 1.0, Color::srgba(0xe0b47450));
        s = dots_along(s, &exit, 30.0, Color::srgba(0xf2dcb060));
        s = junction(s, rx, top, false);
        let out = route(
            &[
                [rx + rr * 1.13, ry],
                [w - 22.0, ry],
                [w - 22.0, ry + rr * 0.9],
                [w - 4.0, ry + rr * 0.9],
            ],
            10.0,
        );
        s = s.stroke(out.clone(), 1.0, Color::srgba(0xe0b47440));
        s = junction(s, rx + rr * 1.13, ry, false);
        s
    })
    .absolute(0.0, 0.0)
    .w_full()
    .h_full()
    .a11y_hidden();

    let mut field = el()
        .key("orbit-field")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .clip_soft(18.0)
        .child(glows)
        .child(connectors)
        .child(ring_canvas);

    // Cymatic core inside the ring, or alone while waiting.
    let [rx, ry] = f.ring_c();
    let rr = f.ring_r();
    let rc = if has_core { rr * 0.5 } else { fh.min(fw) * 0.3 };
    let (cxp, cyp) = if has_core {
        (rx, ry)
    } else {
        (fw / 2.0, fh / 2.0)
    };
    let energy = if working_now { 1.0 } else { 0.45 };
    field = field.child(
        cymatics(rc, elapsed / 1000.0, energy)
            .absolute(cxp - rc * 1.1, cyp - rc * 0.8)
            .size(rc * 2.2, rc * 1.6),
    );
    if n == 0 {
        field = field.child(
            col()
                .absolute(0.0, fh / 2.0 + rc * 0.5)
                .w_full()
                .items_center()
                .gap(6.0)
                .child(micro_text("AWAITING LOCAL AGENT", 11.0, ink()))
                .child(micro_text("ALGORITHM IDLE", 9.0, muted())),
        );
    }

    // Cards, far first so near ones paint over them.
    let mut order: Vec<(usize, f32)> = ordered
        .iter()
        .enumerate()
        .map(|(j, _)| (j, pose(f, j as f32 - sel as f32).depth))
        .collect();
    order.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (j, _) in order {
        let x = ordered[j];
        field = field.child(card(f, x, j as f32 - sel as f32, x.id == current_id));
    }

    // Glyph letters on the ring.
    if has_core {
        let nr = f.node();
        for (i, a) in recent.iter().enumerate() {
            let [x, y] = f.slot(i);
            let k = kind(a);
            let filled = i < INNER || matches!(k, Kind::Write | Kind::Failed);
            let color = if filled {
                Color::srgb(0x3a230c)
            } else {
                tone(k)
            };
            field = field.child(
                col()
                    .absolute(x - nr, y - nr)
                    .size(nr * 2.0, nr * 2.0)
                    .center()
                    .a11y_hidden()
                    .child(text(glyph(a)).font(sans(nr * 1.05, 650.0)).color(color)),
            );
        }
        let c = current.expect("has_core implies a session");
        let total = actions(c).len();
        field = field
            .child(
                col()
                    .absolute(rx - rr * 0.5, ry - rr * 0.47)
                    .w(rr)
                    .items_center()
                    .gap(3.0)
                    .child(micro_text(
                        format!(
                            "{}  ·  {}",
                            c.agent.to_uppercase(),
                            c.data.status.to_uppercase()
                        ),
                        9.0,
                        accent(),
                    ))
                    .child(micro_text(
                        format!("{:02}  OF  {:02}", recent.len(), total.min(99)),
                        9.0,
                        muted(),
                    )),
            )
            .child(
                row()
                    .absolute(rx - 90.0, ry + rr * 1.13 + 12.0)
                    .w(180.0)
                    .justify_center()
                    .gap(10.0)
                    .child(micro_text("DECODING", 9.0, muted()))
                    .child(micro_text(
                        if working_now { "LIVE" } else { "HELD" },
                        9.0,
                        if working_now { accent() } else { muted() },
                    )),
            );
        // Capsule over the routed lane, like an index tag.
        let [_, cy] = f.shelf_c();
        let lane = cy - (f.card_h() * 0.62).min(fh * 0.2);
        let sx = f.front_x() + f.card_w() * 0.5 + 10.0;
        let end_x = rx - rr - f.node() - 10.0;
        let pill_w = (end_x - sx - 20.0).clamp(110.0, 260.0);
        let pill_x = sx + 40.0;
        let name = c.project.to_uppercase();
        field = field.child(
            row()
                .absolute(pill_x, lane - 26.0)
                .w(pill_w)
                .h(16.0)
                .gap(6.0)
                .items_center()
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .h_full()
                        .px(7.0)
                        .radius(8.0)
                        .items_center()
                        .linear_gradient(
                            FRAC_PI_2,
                            [
                                (0.0, Color::srgb(0xfff0c8)),
                                (0.7, Color::srgb(0xf5c25a)),
                                (1.0, Color::srgba(0xf5b83d40)),
                            ],
                        )
                        .shadow(0.0, 18.0, Color::srgba(0xf5b83d70))
                        .child(micro_text(name, 8.0, Color::srgb(0x3a230c)).truncate()),
                )
                .child(
                    el().h(14.0)
                        .px(6.0)
                        .radius(7.0)
                        .fill(accent())
                        .center()
                        .child(micro_text(
                            format!("{:02}", total.min(99)),
                            8.0,
                            Color::srgb(0x3a230c),
                        )),
                ),
        );
    }

    let working = sessions
        .iter()
        .filter(|x| x.data.status == "Working")
        .count();
    let step = |key: &'static str, glyph: &'static str, target: Option<String>| {
        let enabled = target.is_some();
        el().key(key)
            .role("button")
            .label(if key == "page-prev" {
                "Previous session"
            } else {
                "Next session"
            })
            .size(22.0, 22.0)
            .center()
            .radius(11.0)
            .hover_fill(hover_bg())
            .cursor(Cursor::Pointer)
            .child(text(glyph).font(sans(15.0, 400.0)).color(if enabled {
                accent()
            } else {
                faint()
            }))
            .on_press(move |s: &mut State| {
                if let Some(t) = &target {
                    s.select(t.clone());
                }
            })
    };
    let neighbour = |d: isize| -> Option<String> {
        let i = sel as isize + d;
        (i >= 0 && (i as usize) < n).then(|| ordered[i as usize].id.clone())
    };
    let bullet = canvas_with(|[w, h], _| {
        let (x, y) = (w / 2.0, h / 2.0);
        Shape::new()
            .stroke(ring(x, y, 5.5, 24), 1.2, accent())
            .fill(circle(x, y, 2.2, 12), glow())
    })
    .size(16.0, 16.0)
    .drop_shadow(0.0, 0.0, 8.0, Color::srgba(0xf5b83dc0))
    .a11y_hidden();
    let header = row()
        .w_full()
        .px(20.0)
        .pt(16.0)
        .pb(6.0)
        .gap(10.0)
        .items_center()
        .child(bullet)
        .child(
            text("SESSION ARCHIVE")
                .font(sans(14.0, 500.0).tracking(2.4))
                .color(ink()),
        )
        .child(micro_text(
            format!("{working} WORKING  /  {} OPEN", sessions.len()),
            9.0,
            muted(),
        ))
        .child(el().grow(1.0))
        .child(step("page-prev", "‹", neighbour(-1)))
        .child(micro_text(
            if n == 0 {
                "00".to_string()
            } else {
                format!("{:02}", sel + 1)
            },
            10.0,
            accent(),
        ))
        .child(step("page-next", "›", neighbour(1)));
    let mut legend = row()
        .w_full()
        .px(20.0)
        .pb(14.0)
        .pt(4.0)
        .gap(7.0)
        .items_center();
    for (name, c, filled) in [
        ("COMMAND", cream(), true),
        ("WRITE", copper(), true),
        ("READ", tan(), false),
        ("FAILED", danger(), true),
    ] {
        let mut d = el().size(8.0, 8.0).radius(4.0);
        d = if filled { d.fill(c) } else { d.border(1.2, c) };
        legend = legend
            .child(d)
            .child(micro_text(name, 8.5, muted()).mr(8.0));
    }
    legend = legend.child(el().grow(1.0)).child(
        micro_text("INNER RING NEWEST  ·  CLOCKWISE FROM 12", 8.5, muted()).hidden(fw <= 620.0),
    );

    col()
        .key("orbit")
        .w_full()
        .h_full()
        .child(header)
        .child(field)
        .child(legend)
}
