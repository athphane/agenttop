//! Orbit, drawn as a lit archive: sessions are cards turning on a curved shelf, and the
//! selected session's recent actions sit on a ring of glyph nodes around a cymatic core.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use rune::{Color, Cursor, Cx, El, Shape, Spring, canvas_with, col, el, row, text};

use crate::sampler::Session;
use crate::sampler::log::Action;

use super::State;
use super::theme::*;

const SLOTS: usize = 48;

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

/// Field geometry shared by the canvases and the element overlay.
#[derive(Clone, Copy)]
struct Field {
    w: f32,
    h: f32,
    /// Agents on the dial.
    n: usize,
}

impl Field {
    /// Shelf radius and centre: the arc bulges right, its front card at `front_x`.
    fn shelf_r(&self) -> f32 {
        (self.h * 0.42).min(self.w * 0.3).max(80.0)
    }
    fn front_x(&self) -> f32 {
        (self.w * 0.13).max(self.card_w() * 0.8)
    }
    fn shelf_c(&self) -> [f32; 2] {
        [self.front_x() - self.shelf_r(), self.h * 0.5]
    }
    fn card_w(&self) -> f32 {
        (self.w * 0.115).clamp(70.0, 118.0)
    }
    fn card_h(&self) -> f32 {
        self.card_w() * 1.36
    }
    fn ring_r(&self) -> f32 {
        (self.h * 0.33).min(self.w * 0.15).max(70.0)
    }
    fn ring_c(&self) -> [f32; 2] {
        let left = self.front_x() + self.card_w() * 0.5 + 115.0 + self.ring_r() * 1.2;
        [left.max(self.w * 0.38), self.h * 0.48]
    }
    /// Agent node radius: smaller as the dial fills.
    fn agent_r(&self) -> f32 {
        let gap = TAU * self.ring_r() / self.n.max(1) as f32;
        (gap * 0.3).clamp(9.0, 19.0)
    }
    fn agent(&self, j: usize) -> [f32; 2] {
        let [x, y] = self.ring_c();
        let rr = self.ring_r();
        let a = -FRAC_PI_2 + TAU * j as f32 / self.n.max(1) as f32;
        [x + rr * a.cos(), y + rr * a.sin()]
    }
    /// Action node radius on the inner ring.
    fn node(&self) -> f32 {
        (self.ring_r() * 0.04).clamp(4.0, 7.5)
    }
    /// Slot `i` of the selected agent's actions: newest first, clockwise from 12 o'clock.
    fn slot(&self, i: usize) -> [f32; 2] {
        let [x, y] = self.ring_c();
        let r = self.ring_r() * 0.72;
        let a = -FRAC_PI_2 + TAU * i as f32 / SLOTS as f32;
        [x + r * a.cos(), y + r * a.sin()]
    }
    /// The session record right of the dial: x, y, width.
    fn record(&self) -> [f32; 3] {
        let x0 = self.ring_c()[0] + self.ring_r() * 1.2 + 76.0;
        let y0 = (self.h * 0.5 - 250.0).max(12.0);
        [x0, y0, (self.w - x0 - 8.0).max(120.0)]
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

fn project_name(x: &Session) -> String {
    if x.project == "~" {
        format!("~ / {}", x.data.origin)
    } else if x.project.is_empty() {
        "—".into()
    } else {
        x.project.clone()
    }
}

/// The inspector key of an action's row, and whether it lists under Files.
fn action_key(a: &Action) -> (String, bool) {
    if a.command.is_empty() {
        let path = a.files.first().map_or("", |f| f.path.as_str());
        (format!("{}-{path}", a.seq), true)
    } else {
        (format!("{}-", a.seq), false)
    }
}

/// Open an action's row in the inspector.
fn open_action(s: &mut State, tx: &mut rune::Tx, key: &str, files: bool) {
    s.detail = if files {
        super::Detail::Files
    } else {
        super::Detail::Commands
    };
    s.action_search = rune::TextEdit::default();
    s.expanded = key.to_string();
    tx.blur();
    tx.scroll_into_view(format!("action-{key}"));
}

/// What a node or list row says about its action.
fn describe(a: &Action) -> String {
    let what = if a.command.is_empty() {
        a.files
            .iter()
            .map(|f| format!("{} {}", f.operation, f.path))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        a.command.clone()
    };
    let code = a.code.map_or(String::new(), |c| format!("  ·  exit {c}"));
    format!("{what}\n{}  ·  {}{code}", super::fmt::hms(a.at), a.outcome)
}

/// A project folder and the agents working in it.
struct Folder<'a> {
    key: String,
    name: String,
    path: String,
    agents: Vec<&'a Session>,
}

fn folder_key(x: &Session) -> String {
    if x.data.cwd.is_empty() {
        project_name(x)
    } else {
        x.data.cwd.clone()
    }
}

/// Folders in the order their first agent appears.
fn folders<'a>(ordered: &[&'a Session], home: &str) -> Vec<Folder<'a>> {
    let mut out: Vec<Folder<'a>> = Vec::new();
    for x in ordered {
        let key = folder_key(x);
        if let Some(f) = out.iter_mut().find(|f| f.key == key) {
            f.agents.push(x);
            continue;
        }
        let path = if !home.is_empty() && key.starts_with(home) {
            format!("~{}", &key[home.len()..])
        } else {
            key.clone()
        };
        out.push(Folder {
            key,
            name: project_name(x),
            path,
            agents: vec![x],
        });
    }
    out
}

/// One folder as a card on the shelf.
fn folder_card(f: Field, folder: &Folder, d: f32, selected: bool, now: i64) -> El {
    let p = pose(f, d);
    let (cw, ch) = (f.card_w(), f.card_h());
    let working = folder
        .agents
        .iter()
        .filter(|x| x.data.status == "Working")
        .count();
    let last = folder.agents.iter().map(|x| x.data.last).max().unwrap_or(0);
    let age = super::fmt::age(now, last);
    let title = folder.name.to_uppercase().replace(['-', '_'], " ");
    let count = folder.agents.len();
    let agents = format!("{count} AGENT{}", if count == 1 { "" } else { "S" });
    let (ink_c, soft_c) = if selected {
        (Color::srgb(0x4a2a0a), Color::srgb(0x6a3d0e))
    } else {
        (Color::srgba(0xf6e4c4e0), Color::srgba(0xf2e2c2a0))
    };
    let face = col()
        .w_full()
        .grow(1.0)
        .radius(2.0)
        .border(
            1.0,
            if selected {
                Color::srgba(0x7a4a1490)
            } else {
                Color::srgba(0xf0d0a028)
            },
        )
        .padding(cw * 0.06)
        .items_center()
        .justify_center()
        .gap(cw * 0.04)
        .child(text("▱").font(sans(cw * 0.13, 400.0)).color(soft_c))
        .child(
            text(title)
                .font(sans(cw * 0.1, 700.0).tracking(cw * 0.006))
                .color(ink_c)
                .align(rune::Align::Center)
                .wrap()
                .max_lines(3)
                .max_w(cw * 0.8),
        )
        .child(micro_text(agents, (cw * 0.068).max(7.0), soft_c))
        .child(micro_text(
            age.to_uppercase(),
            (cw * 0.068).max(7.0),
            soft_c,
        ));
    let foot = row()
        .w_full()
        .pt(4.0)
        .items_center()
        .gap(4.0)
        .child(
            el().size(5.0, 5.0)
                .radius(2.5)
                .fill(if working > 0 { accent() } else { muted() }),
        )
        .child(
            micro_text(
                if working > 0 {
                    format!("{working} WORKING")
                } else {
                    "QUIET".into()
                },
                (cw * 0.07).max(7.0),
                soft_c,
            )
            .truncate(),
        );
    let mut c = col()
        .key(format!("folder-{}", folder.key))
        .role("button")
        .label(format!(
            "Folder {}, {count} agents, {working} working",
            folder.name
        ))
        .help(format!(
            "{}\n{count} agents  ·  {working} working  ·  last {age}",
            folder.path
        ))
        .focusable(true)
        .cursor(Cursor::Pointer)
        .absolute(p.x - cw / 2.0, p.y - ch / 2.0)
        .size(cw, ch)
        .radius(3.0)
        .origin(0.0, 0.5)
        .perspective(700.0)
        .rotate_y(p.turn)
        .scale(0.55 + 0.45 * p.depth)
        .opacity(if p.shown { 0.3 + 0.7 * p.depth } else { 0.0 })
        .blur(if selected { 0.0 } else { (1.0 - p.depth) * 2.6 })
        .motion(Spring::new(0.75, 0.04))
        .padding(cw * 0.07)
        .items_center();
    c = if selected {
        c.gradient(Color::srgb(0xf8d483), Color::srgb(0xd8973c))
            .border(1.0, Color::srgb(0xffe4a8))
            .shadow(0.0, 46.0, Color::srgba(0xf5b83d90))
    } else {
        c.gradient(Color::srgba(0xa8825ab0), Color::srgba(0x4a3524c0))
            .border(1.0, Color::srgba(0xe0b8805a))
            .hover_border(Color::srgb(0xf5c25a))
    };
    // Pressing a folder picks its busiest agent: working first, then most recent.
    let target = folder
        .agents
        .iter()
        .max_by_key(|x| (x.data.status == "Working", x.data.last))
        .map(|x| x.id.clone())
        .unwrap_or_default();
    c.child(face)
        .child(foot)
        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
            tx.blur();
            s.select(target.clone());
        })
}

/// A short mark for an agent on the dial.
fn agent_mark(agent: &str) -> String {
    match agent.to_lowercase().as_str() {
        "claude" => "CL".into(),
        "codex" => "CX".into(),
        "gemini" => "GM".into(),
        other => other.chars().take(2).collect::<String>().to_uppercase(),
    }
}

/// A label and value on one line of the record.
fn field_row(name: &str, value: String, color: Color) -> El {
    row()
        .w_full()
        .h(17.0)
        .items_center()
        .gap(8.0)
        .child(micro_text(name, 8.5, muted()).w(54.0))
        .child(
            text(value)
                .font(mono_font(11.0))
                .color(color)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
}

/// The selected session's record: identity, usage and its newest actions as a list.
fn record(s: &State, c: &Session, recent: &[&Action], width: f32, rows: usize) -> El {
    let now = s.frame.at;
    let total = actions(c).len();
    let host = s.host_of(c.pid);
    let name = project_name(c).to_uppercase();
    let dash = |v: &str| {
        if v.is_empty() {
            "—".to_string()
        } else {
            v.to_string()
        }
    };
    let pill = row()
        .w_full()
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
        );
    let mut body = col()
        .w(width)
        .gap(2.0)
        .child(pill)
        .child(el().h(8.0))
        .child(field_row(
            "AGENT",
            format!("{}  ·  {}", c.agent, dash(&c.data.origin)),
            ink(),
        ))
        .child(field_row(
            "STATUS",
            format!(
                "{}  ·  {}",
                c.data.status,
                super::fmt::age(now, c.data.last)
            ),
            state_color(&c.data.status),
        ))
        .child(field_row("MODEL", dash(&c.data.model), ink()))
        .child(field_row("BRANCH", dash(&c.data.branch), ink()))
        .child(field_row("TOKENS", super::fmt::count(c.data.tokens), ink()));
    if let Some(ctx) = c.data.context {
        let frac = c
            .data
            .limit
            .filter(|l| *l > 0)
            .map(|l| (ctx as f32 / l as f32).clamp(0.0, 1.0));
        let value = match c.data.limit {
            Some(l) => format!(
                "{} / {}",
                super::fmt::count(Some(ctx)),
                super::fmt::count(Some(l))
            ),
            None => super::fmt::count(Some(ctx)),
        };
        body = body.child(field_row("CONTEXT", value, ink()));
        if let Some(frac) = frac {
            body = body.child(
                el().w_full()
                    .h(3.0)
                    .mt(2.0)
                    .mb(3.0)
                    .radius(1.5)
                    .fill(Color::srgba(0xf5b83d26))
                    .child(
                        el().w(width * frac)
                            .h_full()
                            .radius(1.5)
                            .fill(if frac > 0.85 { danger() } else { accent() })
                            .shadow(0.0, 8.0, Color::srgba(0xf5b83d90)),
                    ),
            );
        }
    }
    if let Some(h) = host {
        body = body
            .child(field_row(
                "PROCESS",
                format!("{:.0}% CPU  ·  {}", h.cpu, super::fmt::mem(h.rss)),
                ink(),
            ))
            .child(field_row(
                "PID",
                format!("{}  ·  {} in group", h.pid, h.members.len()),
                ink(),
            ));
    }
    body = body
        .child(el().h(10.0))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(micro_text("RECENT ELEMENTS", 8.5, accent()))
                .child(el().h(1.0).grow(1.0).fill(rule())),
        )
        .child(el().h(4.0));
    if recent.is_empty() {
        body = body.child(micro_text("NO LOGGED ACTIONS", 8.5, faint()));
    }
    for (i, a) in recent.iter().take(rows).enumerate() {
        let k = kind(a);
        let (key, files) = action_key(a);
        let open = s.expanded == key;
        let what = if a.command.is_empty() {
            a.files
                .first()
                .map(|f| {
                    format!(
                        "{} {}",
                        f.operation.to_lowercase(),
                        f.path.rsplit(['/', '\\']).next().unwrap_or("")
                    )
                })
                .unwrap_or_default()
        } else {
            a.command.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let fade = 1.0 - 0.09 * i as f32;
        let row_key = key.clone();
        body = body.child(
            row()
                .key(format!("rec-{key}"))
                .role("button")
                .label(format!("Open {what}"))
                .help(describe(a))
                .w_full()
                .h(20.0)
                .px(4.0)
                .gap(7.0)
                .items_center()
                .radius(3.0)
                .fill(if open {
                    row_picked()
                } else {
                    Color::TRANSPARENT
                })
                .hover_fill(row_hover())
                .cursor(Cursor::Pointer)
                .opacity(fade)
                .child(el().size(6.0, 6.0).radius(3.0).fill(tone(k)))
                .child(micro_text(super::fmt::hms(a.at), 8.5, muted()))
                .child(
                    text(what)
                        .font(mono_font(10.5))
                        .color(if i == 0 { glow() } else { ink() })
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    open_action(s, tx, &row_key, files);
                }),
        );
    }
    body
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let sessions = &s.frame.sessions;
    let now = s.frame.at;
    let (fw, fh) = cx
        .layout_size("orbit-field")
        .map_or((800.0, 600.0), |[w, h]| (w, h));
    let ordered: Vec<&Session> = s
        .order
        .iter()
        .filter_map(|k| sessions.iter().find(|x| &x.id == k))
        .collect();
    let n = ordered.len();
    let f = Field { w: fw, h: fh, n };
    let current = s.selected_session();
    let current_id = current.map(|c| c.id.as_str()).unwrap_or("");
    let sel = ordered.iter().position(|x| x.id == current_id).unwrap_or(0);
    let shelf = folders(&ordered, &s.frame.home);
    let current_folder = current.map(folder_key).unwrap_or_default();
    let sel_folder = shelf
        .iter()
        .position(|x| x.key == current_folder)
        .unwrap_or(0);
    let recent: Vec<&Action> = current
        .map(|c| actions(c).into_iter().take(SLOTS).collect())
        .unwrap_or_default();
    let elapsed = s.elapsed as f32;
    let working_now = current.is_some_and(|c| c.data.status == "Working");
    let pulse = (elapsed % 2400.0) / 2400.0;

    // Per agent: colour, lit (working), selected, in the selected folder.
    let agents: Vec<(Color, bool, bool, bool)> = ordered
        .iter()
        .map(|x| {
            (
                state_color(&x.data.status),
                x.data.status == "Working",
                x.id == current_id,
                folder_key(x) == current_folder,
            )
        })
        .collect();
    let nodes: Vec<Option<(Color, bool)>> = (0..SLOTS)
        .map(|i| recent.get(i).map(|a| (tone(kind(a)), i == 0)))
        .collect();
    let has_core = current.is_some();
    let agents_glow = agents.clone();
    let nodes_glow = nodes.clone();

    // Dial: guides, spokes from the core to each agent, agent discs and action nodes.
    let dial = canvas_with(move |[w, h], _| {
        let f = Field { w, h, n };
        let mut s = Shape::new();
        if n == 0 {
            return s;
        }
        let [rx, ry] = f.ring_c();
        let rr = f.ring_r();
        let line = Color::srgba(0xd8ae7066);
        let faint_line = Color::srgba(0xd8ae7030);
        s = s.stroke(ring(rx, ry, rr, 160), 1.0, line);
        s = s.stroke(ring(rx, ry, rr * 1.16, 160), 1.0, faint_line);
        s = s.stroke(ring(rx, ry, rr * 0.58, 120), 1.0, line);
        s = s.stroke(ring(rx, ry, rr * 0.54, 120), 1.0, faint_line);
        for i in 0..96 {
            let a = TAU * i as f32 / 96.0;
            let r1 = if i % 8 == 0 { rr * 1.2 } else { rr * 1.175 };
            s = s.line(
                [rx + rr * 1.16 * a.cos(), ry + rr * 1.16 * a.sin()],
                [rx + r1 * a.cos(), ry + r1 * a.sin()],
                1.0,
                rune::LineCap::Butt,
                faint_line,
            );
        }
        let ar = f.agent_r();
        for (j, (c, lit, selected, near)) in agents.iter().enumerate() {
            let [x, y] = f.agent(j);
            let a = -FRAC_PI_2 + TAU * j as f32 / n as f32;
            let inner = [rx + rr * 0.6 * a.cos(), ry + rr * 0.6 * a.sin()];
            let spoke = if *selected {
                Color::srgba(0xf5c25acc)
            } else if *near {
                line
            } else {
                faint_line
            };
            s = s.line(
                inner,
                [x - ar * a.cos(), y - ar * a.sin()],
                if *selected { 1.6 } else { 1.0 },
                rune::LineCap::Round,
                spoke,
            );
            if *selected {
                s = s.stroke(ring(x, y, ar + 6.0, 48), 1.2, glow());
                s = s.stroke(ring(x, y, ar + 10.0, 48), 1.0, Color::srgba(0xf5b83d60));
            }
            if *lit || *selected {
                let fill = if *selected { glow() } else { cream() };
                s = s.fill(circle(x, y, ar, 48), fill);
                s = s.stroke(ring(x, y, ar, 48), 1.0, Color::srgba(0xfff1d0e6));
            } else {
                s = s.fill(circle(x, y, ar, 48), Color::srgba(0x1a120cd0));
                s = s.stroke(ring(x, y, ar, 48), 1.3, *c);
            }
        }
        let nr = f.node();
        for (i, node) in nodes.iter().enumerate() {
            let [x, y] = f.slot(i);
            match node {
                None => s = s.fill(circle(x, y, 1.3, 8), faint_line),
                Some((c, newest)) => {
                    s = s.fill(circle(x, y, nr, 24), if *newest { glow() } else { *c });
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
        let f = Field { w, h, n };
        let mut s = Shape::new();
        if n == 0 {
            return s;
        }
        let ar = f.agent_r();
        for (j, (c, lit, selected, _)) in agents_glow.iter().enumerate() {
            let [x, y] = f.agent(j);
            if *selected {
                let k = 1.0 + 0.18 * (pulse * TAU).sin();
                s = s.fill(circle(x, y, ar * 2.3 * k, 40), Color { a: 0.8, ..glow() });
            } else if *lit {
                s = s.fill(circle(x, y, ar * 1.8, 32), Color { a: 0.5, ..*c });
            }
        }
        let nr = f.node();
        for (i, node) in nodes_glow.iter().enumerate() {
            if let Some((c, newest)) = node {
                let [x, y] = f.slot(i);
                let (r, a) = if *newest {
                    (nr * 3.0, 0.8)
                } else {
                    (nr * 1.6, 0.3)
                };
                s = s.fill(circle(x, y, r, 24), Color { a, ..*c });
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
        let f = Field { w, h, n };
        let mut s = Shape::new();
        if n == 0 {
            return s;
        }
        let line = Color::srgba(0xe0b4746e);
        let [_, cy] = f.shelf_c();
        let sx = f.front_x() + f.card_w() * 0.5 + 10.0;
        let [rx, ry] = f.ring_c();
        let rr = f.ring_r();
        // Folder card to the dial.
        let lane = cy - (f.card_h() * 0.62).min(f.h * 0.2);
        let end_x = rx - rr * 1.16;
        let to_dial = route(
            &[
                [sx, cy],
                [sx + 22.0, cy],
                [sx + 22.0, lane],
                [end_x - 26.0, lane],
                [end_x - 26.0, ry],
                [end_x, ry],
            ],
            12.0,
        );
        s = s.stroke(to_dial.clone(), 1.1, line);
        s = dots_along(s, &to_dial, 26.0, Color::srgba(0xf2dcb090));
        s = s.line([sx, cy], [sx + 18.0, cy], 2.4, rune::LineCap::Round, glow());
        s = junction(s, sx, cy, true);
        s = junction(s, end_x, ry, false);
        // Dial to the record's tag.
        let [x0, y0, _] = f.record();
        let pill_y = y0 + 8.0;
        let from = rx + rr * 1.16;
        let to_record = route(
            &[
                [from, ry],
                [x0 - 26.0, ry],
                [x0 - 26.0, pill_y],
                [x0 - 10.0, pill_y],
            ],
            12.0,
        );
        s = s.stroke(to_record.clone(), 1.0, line);
        s = dots_along(s, &to_record, 26.0, Color::srgba(0xf2dcb070));
        s = junction(s, from, ry, false);
        junction(s, x0 - 10.0, pill_y, false)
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
        .child(dial);

    // Cymatic core inside the dial, or alone while waiting. Recent work stirs it.
    let [rx, ry] = f.ring_c();
    let rr = f.ring_r();
    let rc = if has_core { rr * 0.5 } else { fh.min(fw) * 0.3 };
    let (cxp, cyp) = if has_core {
        (rx, ry)
    } else {
        (fw / 2.0, fh / 2.0)
    };
    let busy = recent.iter().filter(|a| now - a.at < 120).count() as f32;
    let energy = if working_now {
        (0.7 + busy * 0.05).min(1.3)
    } else {
        0.4
    };
    field = field.child(
        cymatics(rc, elapsed / 1000.0, energy)
            .absolute(cxp - rc * 1.1, cyp - rc * 0.45)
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
                .child(micro_text(
                    "START CODEX, CLAUDE CODE OR ANOTHER AGENT",
                    9.0,
                    muted(),
                )),
        );
    }

    // Folder cards, far first so near ones paint over them.
    let mut order: Vec<(usize, f32)> = (0..shelf.len())
        .map(|j| (j, pose(f, j as f32 - sel_folder as f32).depth))
        .collect();
    order.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (j, _) in order {
        field = field.child(folder_card(
            f,
            &shelf[j],
            j as f32 - sel_folder as f32,
            j == sel_folder,
            now,
        ));
    }

    // Agents on the dial: press to select, hover for details.
    let ar = f.agent_r();
    for (j, x) in ordered.iter().enumerate() {
        let [px, py] = f.agent(j);
        let selected = x.id == current_id;
        let lit = selected || x.data.status == "Working";
        let a = -FRAC_PI_2 + TAU * j as f32 / n.max(1) as f32;
        let project = project_name(x);
        let age = super::fmt::age(now, x.data.last);
        let id = x.id.clone();
        field = field.child(
            col()
                .key(format!("agent-{}", x.id))
                .role("button")
                .label(format!("{project}, {} {}", x.agent, x.data.status))
                .help(format!(
                    "{project}\n{} · {} · {age}\n{}",
                    x.agent,
                    x.data.status,
                    if x.data.model.is_empty() {
                        "—"
                    } else {
                        &x.data.model
                    }
                ))
                .a11y_selected(selected)
                .focusable(true)
                .absolute(px - ar, py - ar)
                .size(ar * 2.0, ar * 2.0)
                .radius(ar)
                .center()
                .hover_scale(1.15)
                .cursor(Cursor::Pointer)
                .child(
                    text(agent_mark(&x.agent))
                        .font(sans(ar * 0.72, 700.0))
                        .color(if lit {
                            Color::srgb(0x3a230c)
                        } else {
                            state_color(&x.data.status)
                        }),
                )
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    tx.blur();
                    s.select(id.clone());
                }),
        );
        // Label outside the dial, on the node's own bearing.
        let lw = 110.0;
        let reach = rr + ar + 18.0;
        let (lx, ly) = (rx + reach * a.cos(), ry + reach * a.sin());
        let (left, align) = if a.cos() > 0.25 {
            (lx, rune::Align::Start)
        } else if a.cos() < -0.25 {
            (lx - lw, rune::Align::End)
        } else {
            (lx - lw / 2.0, rune::Align::Center)
        };
        let top = if a.sin() < -0.6 {
            ly - 24.0
        } else if a.sin() > 0.6 {
            ly
        } else {
            ly - 12.0
        };
        let name_c = if selected {
            glow()
        } else if lit {
            ink()
        } else {
            subtle()
        };
        field = field.child(
            col()
                .absolute(left, top)
                .w(lw)
                .gap(1.0)
                .a11y_hidden()
                .child(
                    text(project.to_uppercase())
                        .font(micro(8.5))
                        .color(name_c)
                        .align(align)
                        .truncate()
                        .w_full(),
                )
                .child(
                    text(format!(
                        "{} · {}",
                        x.data.status.to_uppercase(),
                        age.to_uppercase()
                    ))
                    .font(micro(7.5))
                    .color(if x.data.status == "Working" {
                        accent()
                    } else {
                        muted()
                    })
                    .align(align)
                    .truncate()
                    .w_full(),
                ),
        );
    }

    if let Some(c) = current {
        // The selected agent's actions: hover to read, press to open in the inspector.
        let nr = f.node();
        for (i, a) in recent.iter().enumerate() {
            let [x, y] = f.slot(i);
            let (key, files) = action_key(a);
            let open = s.expanded == key;
            let node_key = key.clone();
            field = field.child(
                el().key(format!("node-{key}"))
                    .role("button")
                    .label(format!("Open action {}", i + 1))
                    .help(describe(a))
                    .absolute(x - nr - 2.0, y - nr - 2.0)
                    .size(nr * 2.0 + 4.0, nr * 2.0 + 4.0)
                    .radius(nr + 2.0)
                    .border(
                        if open { 1.5 } else { 0.0 },
                        if open { glow() } else { Color::TRANSPARENT },
                    )
                    .hover_border(glow())
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                        open_action(s, tx, &node_key, files);
                    }),
            );
        }
        let total = actions(c).len();
        let last = recent
            .first()
            .map_or("—".to_string(), |a| super::fmt::age(now, a.at));
        field = field
            .child(
                col()
                    .absolute(rx - rr * 0.5, ry - rr * 0.4)
                    .w(rr)
                    .items_center()
                    .gap(3.0)
                    .child(
                        text(project_name(c).to_uppercase())
                            .font(sans(11.0, 600.0).tracking(1.6))
                            .color(glow())
                            .truncate()
                            .max_w(rr * 0.95),
                    )
                    .child(micro_text(
                        format!(
                            "{}  ·  {}",
                            c.agent.to_uppercase(),
                            c.data.status.to_uppercase()
                        ),
                        8.5,
                        accent(),
                    ))
                    .child(micro_text(
                        format!(
                            "{:02} SHOWN  ·  LAST {}",
                            recent.len().min(total),
                            last.to_uppercase()
                        ),
                        8.0,
                        muted(),
                    )),
            )
            .child(
                row()
                    .absolute(rx - 90.0, ry + rr * 1.2 + 62.0)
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
        let [x0, y0, rw] = f.record();
        let rows = (((fh - y0 - 230.0) / 20.0).floor() as usize).clamp(3, 12);
        field = field.child(record(s, c, &recent, rw, rows).absolute(x0, y0));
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
                "Previous agent"
            } else {
                "Next agent"
            })
            .help(if key == "page-prev" {
                "Previous agent  (↑)"
            } else {
                "Next agent  (↓)"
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
            text("AGENT ARCHIVE")
                .font(sans(14.0, 500.0).tracking(2.4))
                .color(ink()),
        )
        .child(micro_text(
            format!(
                "{working} WORKING  /  {n} AGENTS  /  {} FOLDERS",
                shelf.len()
            ),
            9.0,
            muted(),
        ))
        .child(el().grow(1.0))
        .child(step("page-prev", "‹", neighbour(-1)))
        .child(micro_text(
            if n == 0 {
                "00 / 00".to_string()
            } else {
                format!("{:02} / {n:02}", sel + 1)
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
        ("READ", tan(), true),
        ("FAILED", danger(), true),
    ] {
        let mut d = el().size(8.0, 8.0).radius(4.0);
        d = if filled { d.fill(c) } else { d.border(1.2, c) };
        legend = legend
            .child(d)
            .child(micro_text(name, 8.5, muted()).mr(8.0));
    }
    legend = legend.child(el().grow(1.0)).child(
        micro_text(
            "FOLDERS LEFT  ·  AGENTS ON THE DIAL  ·  THEIR ACTIONS INSIDE",
            8.5,
            muted(),
        )
        .hidden(fw <= 760.0),
    );

    col()
        .key("orbit")
        .w_full()
        .h_full()
        .child(header)
        .child(field)
        .child(legend)
}
