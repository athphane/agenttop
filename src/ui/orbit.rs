//! Archive: sessions surround the selected session’s clockwise action history.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use rune::{Color, Cursor, Cx, El, Shape, Spring, canvas_with, col, el, row, text};

use crate::sampler::Session;
use crate::sampler::log::Action;

use super::State;
use super::growth::Sight;
use super::spawned::{Crown, Seat, cover, within};
use super::theme::*;

const SLOTS: usize = 48;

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
    /// Dial centre and radius.
    c: [f32; 2],
    r: f32,
}

impl Field {
    fn new(w: f32, h: f32) -> Field {
        Field {
            w,
            h,
            c: [w * 0.5, h * 0.5],
            r: (h * 0.175).min(w * 0.115).clamp(66.0, 160.0),
        }
    }
    fn compact(&self) -> bool {
        self.w < 900.0 || self.h < 460.0
    }
    /// Agents that fit around the dial.
    fn capacity(&self) -> usize {
        if self.compact() { 8 } else { 12 }
    }
    fn ring_r(&self) -> f32 {
        self.r
    }
    fn ring_c(&self) -> [f32; 2] {
        self.c
    }
    fn agent_r(&self) -> f32 {
        if self.compact() { 12.0 } else { 17.0 }
    }
    /// Action node radius on the inner ring.
    fn node(&self, count: usize) -> f32 {
        let r = self.ring_r();
        (r * 0.075)
            .min(0.36 * TAU * r * 0.77 / count.max(1) as f32)
            .clamp(3.5, 17.0)
    }
    fn slot(&self, i: usize, count: usize) -> [f32; 2] {
        let [x, y] = self.ring_c();
        let a = -FRAC_PI_2 + TAU * i as f32 / count.max(1) as f32;
        let r = self.ring_r() * 0.77;
        [x + r * a.cos(), y + r * a.sin()]
    }
}

pub fn bloom(x: f32, y: f32, r: f32, tint: Color) -> El {
    let alpha = |k: f32| Color {
        a: tint.a * k,
        ..tint
    };
    el().absolute(x - r, y - r)
        .size(2.0 * r, 2.0 * r)
        .motion(Spring::NONE)
        .transition(rune::Transition::none())
        .radial_gradient(
            [0.5, 0.5],
            [r, r],
            [
                (0.0, alpha(1.0)),
                (0.18, alpha(0.84)),
                (0.39, alpha(0.33)),
                (0.68, alpha(0.06)),
                (1.0, alpha(0.0)),
            ],
        )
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
    s.inspect = true;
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

/// A short mark for an agent on the dial.
fn agent_mark(agent: &str) -> String {
    match agent.to_lowercase().as_str() {
        "claude" => "CL".into(),
        "codex" => "CX".into(),
        "gemini" => "GM".into(),
        other => other.chars().take(2).collect::<String>().to_uppercase(),
    }
}

/// CPU and memory of an agent with everything it has started. A star marks a process that several
/// agents share.
fn load(s: &State, x: &Session) -> Option<(String, String)> {
    let host = s.host_of(x.pid)?;
    let shared = if host.count > 1 { "*" } else { "" };
    let cpu = if s.frame.cpu.is_none() {
        "—".to_string()
    } else if host.cpu >= 10.0 {
        format!("{:.0}%", host.cpu)
    } else {
        format!("{:.1}%", host.cpu)
    };
    let memory = if host.rss >= 1000 << 20 {
        format!("{:.1}G", host.rss as f64 / (1u64 << 30) as f64)
    } else {
        format!("{}M", host.rss >> 20)
    };
    Some((cpu, format!("{memory}{shared}")))
}

fn usage(s: &State, x: &Session) -> (String, String) {
    let resources = load(s, x).map_or_else(
        || "—   ·   —".into(),
        |(cpu, memory)| format!("{cpu}  ·  {memory}"),
    );
    let usage = match (x.data.context, x.data.limit) {
        (Some(ctx), Some(limit)) if limit > 0 => {
            format!("CTX {:.0}%", 100.0 * ctx as f64 / limit as f64)
        }
        _ if x.data.tokens.is_some() => format!("{} TOK", super::fmt::count(x.data.tokens)),
        _ => super::fmt::age(s.frame.at, x.data.last),
    };
    (resources, usage)
}

/// How many agents ended unseen. Pressing it opens the next one, failures first.
fn alerts(s: &State) -> El {
    let failed = s.alerts.values().filter(|f| **f).count();
    let finished = s.alerts.len() - failed;
    let next = s
        .order
        .iter()
        .filter(|id| s.alerts.contains_key(*id))
        .max_by_key(|id| s.alerts[*id])
        .cloned();
    let caption = match (failed, finished) {
        (0, n) => format!("{n} FINISHED"),
        (n, 0) => format!("{n} FAILED"),
        (a, b) => format!("{a} FAILED  /  {b} FINISHED"),
    };
    let tint = if failed > 0 { danger() } else { glow() };
    row()
        .key("alerts")
        .hidden(next.is_none())
        .role("button")
        .label(format!("{caption}. Open next"))
        .help("Open next")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .px(9.0)
        .py(4.0)
        .radius(10.0)
        .border(1.0, Color { a: 0.6, ..tint })
        .hover_fill(hover_bg())
        .child(micro_text(caption, 9.0, tint))
        .on_press(move |s: &mut State| {
            if let Some(id) = &next {
                s.select(id.clone());
            }
        })
}

/// The window onto the field. The wheel or a pinch zooms at the pointer, a drag moves the field,
/// and a double click shows all of it.
fn viewport(s: &State, world: El) -> El {
    // The view is built again only when names come or go, or the edges change.
    fn zoom(s: &mut State, tx: &mut rune::Tx, factor: f32, at: [f32; 2]) -> bool {
        if !s.camera.zoom(factor, Some(at)) {
            tx.live_only();
        }
        true
    }
    let step = |key: &'static str, glyph: &'static str, words: &'static str, factor: f32| {
        el().key(key)
            .role("button")
            .label(words)
            .help(words)
            .size(26.0, 26.0)
            .center()
            .radius(13.0)
            .hover_fill(hover_bg())
            .cursor(Cursor::Pointer)
            .child(text(glyph).font(sans(15.0, 400.0)).color(accent()))
            .on_press(move |s: &mut State| _ = s.camera.zoom(factor, None))
    };
    let controls = row()
        .key("zoom")
        .pin(None, None, Some(18.0), Some(10.0))
        .items_center()
        .gap(2.0)
        .radius(13.0)
        .fill(Color::srgba(0x120d0ab0))
        .child(step("zoom-out", "−", "Zoom out  (-)", 0.8))
        .child(
            el().key("zoom-all")
                .role("button")
                .label("Show everything")
                .help("Show everything  (0)")
                .size(46.0, 26.0)
                .center()
                .radius(13.0)
                .hover_fill(hover_bg())
                .cursor(Cursor::Pointer)
                .child(
                    text(s.camera.caption.get().to_string())
                        .font(micro(9.0))
                        .color(muted())
                        .w_full()
                        .align(rune::Align::Center)
                        .live_text(&s.camera.caption),
                )
                .on_press(|s: &mut State| s.camera.reset()),
        )
        .child(step("zoom-in", "+", "Zoom in  (+)", 1.25));
    el().key("orbit-field")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_wheel(|s: &mut State, e: rune::WheelEvent, tx| {
            zoom(s, tx, (e.dy * 0.0022).clamp(-0.5, 0.5).exp(), [e.x, e.y])
        })
        .on_magnify(|s: &mut State, e: rune::MagnifyEvent, tx| {
            zoom(s, tx, (1.0 + e.delta).max(0.2), [e.x, e.y])
        })
        .on_drag(|s: &mut State, d: &mut rune::Drag, tx| match d.phase {
            rune::Phase::Down if d.clicks == 2 => s.camera.reset(),
            rune::Phase::Down => {
                s.camera.hold();
                tx.live_only();
            }
            _ => {
                let moved = d.clicks < 2 && (d.dx, d.dy) != (0.0, 0.0);
                if !(moved && s.camera.drag(d.dx, d.dy)) {
                    tx.live_only();
                }
            }
        })
        .child(
            // What runs out of the window fades away.
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .clip_soft(if s.camera.moved() { 44.0 } else { 7.0 })
                .child(world),
        )
        .child(controls)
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
    let total_agents = ordered.len();
    let current = s.selected_session();
    let current_id = current.map(|c| c.id.as_str()).unwrap_or("");
    let sel = ordered.iter().position(|x| x.id == current_id).unwrap_or(0);
    let mut f = Field::new(fw, fh);
    // Agents stand around the dial. The arrows traverse all pages.
    let capacity = f.capacity();
    let start = sel / capacity * capacity;
    let visible = &ordered[start..total_agents.min(start + capacity)];
    let n = visible.len();
    let t = if cx.is_reduced_motion() {
        1.0
    } else {
        s.stirred()
    };
    let mut motion = s.motion.borrow_mut();
    motion.begin(s.stirs, s.inspect, t);
    let mut growth = s.growth.borrow_mut();
    growth.begin(s.clock, cx.is_reduced_motion());
    f.c = motion.glide("core", f.c);
    f.r = motion.glide("core-radius", [f.r, 0.0])[0];
    let ar = f.agent_r();
    // The layout is settled for the dial at rest, and then everything glides to its place.
    let still = Field::new(fw, fh);
    let name_size = if f.compact() { 8.5 } else { 9.5 };
    let names: Vec<f32> = visible
        .iter()
        .map(|x| {
            (project_name(x).chars().count() as f32 * name_size * 0.76 + 3.0).clamp(78.0, 118.0)
        })
        .collect();
    let ids: Vec<&str> = visible.iter().map(|x| x.id.as_str()).collect();
    let mut garden = std::mem::take(&mut motion.garden);
    garden.plan([fw, fh], still.r, ar, &ids, &names);
    let seats: Vec<Seat> = visible
        .iter()
        .enumerate()
        .map(|(index, x)| Seat {
            session: x,
            index,
            node: motion.glide(&format!("agent-{}", x.id), garden.hubs[index].at),
            r: ar,
            working: x.data.status == "Working",
        })
        .collect();
    let places: Vec<[f32; 2]> = seats.iter().map(|seat| seat.node).collect();
    let mut crown = Crown::default();
    let sights: Vec<Sight> = seats
        .iter()
        .map(|seat| crown.grow(s, &mut garden, seat, &mut motion, &mut growth))
        .collect();
    // Agents on another page have not gone.
    growth.end(|id| s.order.iter().any(|k| k == id) && !ids.contains(&id));
    let open: Vec<f32> = sights.iter().map(|x| x.open).collect();
    let rims: Vec<[f32; 2]> = garden
        .hubs
        .iter()
        .zip(visible)
        .map(|(h, x)| motion.glide(&format!("rim-{}", x.id), [h.bearing, h.half]))
        .collect();
    // Names move with their agent, and glide when they change sides.
    let labels: Vec<[f32; 3]> = garden
        .hubs
        .iter()
        .zip(&seats)
        .map(|(h, seat)| {
            let [left, top, wide, _] = h.name;
            let off = [left - h.at[0], top - h.at[1]];
            let off = motion.glide(&format!("name-{}", seat.session.id), off);
            [seat.node[0] + off[0], seat.node[1] + off[1], wide]
        })
        .collect();
    motion.garden = garden;
    motion.end();
    drop(motion);
    let recent: Vec<&Action> = current
        .map(|c| c.live.iter().chain(&c.actions).take(SLOTS).collect())
        .unwrap_or_default();

    let flags: Vec<Option<bool>> = visible
        .iter()
        .map(|x| s.alerts.get(&x.id).copied())
        .collect();
    let agents: Vec<_> = visible
        .iter()
        .map(|x| (x.data.status == "Working", x.id == current_id))
        .collect();
    let count = recent.len();
    let nodes_glow: Vec<_> = recent.iter().map(|a| tone(kind(a))).collect();

    let progress: Vec<_> = visible
        .iter()
        .map(|x| {
            (
                x.data.done(),
                x.data.tasks.len(),
                x.data
                    .context
                    .zip(x.data.limit)
                    .filter(|(_, l)| *l > 0)
                    .map(|(c, l)| (c as f32 / l as f32).clamp(0.0, 1.0)),
            )
        })
        .collect();
    let agents_glow = agents.clone();
    let at = places.clone();

    // Dial: guides, spokes from the core to each agent, agent discs and action nodes.
    let dial = canvas_with(move |_, _| {
        let mut s = Shape::new();
        if n == 0 {
            return s;
        }
        let [rx, ry] = f.ring_c();
        let rr = f.ring_r();
        let line = Color::srgba(0xffcb7c54);
        // Two glass rims. The exposed perimeter stays clear between agents.
        s = s.fill(circle(rx, ry, rr * 0.50, 96), Color::srgba(0x100e1048));
        s = s.stroke(ring(rx, ry, rr * 0.50, 112), 0.85, line);
        s = s.stroke(ring(rx, ry, rr * 0.44, 112), 0.85, Color::srgba(0xffb24842));
        // The rim: one part for each agent, lit while it works.
        for (j, [bearing, half]) in rims.iter().enumerate() {
            let (working, selected) = agents[j];
            let half = (half * open[j].min(1.0) - 0.022).max(0.02);
            let path = |r: f32| arc(rx, ry, r, bearing - half, bearing + half, 48);
            let tint = match (flags[j], selected, working) {
                (Some(true), ..) => danger(),
                (_, true, _) => Color::srgb(0xffecc4),
                (_, _, true) => Color::srgb(0xf7b51e),
                _ => Color::srgb(0x6a5138),
            };
            if selected || working {
                s = s.stroke(path(rr), 15.0, Color { a: 0.16, ..tint });
            }
            s = s.stroke(path(rr), 6.0, tint);
        }
        let ar = f.agent_r();
        for (j, (_, selected)) in agents.iter().enumerate() {
            let [x, y] = at[j];
            // Rings open with their agent.
            let ar = ar * open[j];
            if open[j] < 0.2 {
                continue;
            }
            if *selected {
                s = s.stroke(ring(x, y, ar + 3.0, 32), 1.2, glow());
                s = s.stroke(ring(x, y, ar + 12.0, 36), 1.0, Color::srgba(0xf5b83d60));
            }
            if let Some(failed) = flags[j] {
                let tint = if failed { danger() } else { glow() };
                s = s.fill(circle(x, y, ar + 6.0, 36), Color { a: 0.22, ..tint });
                s = s.stroke(ring(x, y, ar + 6.0, 40), 2.4, tint);
            }
            let (done, total, context) = progress[j];
            if let Some(frac) = context {
                s = s.stroke(
                    arc(x, y, ar + 7.0, PI * 0.72, PI * 0.72 + PI * 1.56, 28),
                    1.5,
                    rule(),
                );
                if frac > 0.0 {
                    s = s.stroke(
                        arc(x, y, ar + 7.0, PI * 0.72, PI * 0.72 + PI * 1.56 * frac, 28),
                        1.15,
                        if frac > 0.85 {
                            copper()
                        } else {
                            Color::srgba(0xffdb94c0)
                        },
                    );
                }
            }
            if total > 0 {
                s = s.stroke(ring(x, y, ar + 4.0, 48), 1.0, rule());
                if done > 0 {
                    s = s.stroke(
                        arc(
                            x,
                            y,
                            ar + 4.0,
                            -FRAC_PI_2,
                            TAU * done as f32 / total as f32 - FRAC_PI_2,
                            48,
                        ),
                        2.0,
                        accent(),
                    );
                }
            }
        }
        let nr = f.node(count);
        for i in 0..count {
            let [x, y] = f.slot(i, count);
            let point = |r: f32| [rx + (x - rx) * r, ry + (y - ry) * r];
            let [dx, dy] = point(0.50 / 0.77);
            s = s.fill(
                circle(dx, dy, if i == 0 { 1.6 } else { 0.95 }, 8),
                if i == 0 { cream() } else { tan() },
            );
            for r in [0.84, 0.89] {
                let [px, py] = point(r);
                s = s.fill(
                    circle(px, py, if i == 0 { 1.7 } else { 1.0 }, 8),
                    if i == 0 { glow() } else { tan() },
                );
            }
            if i == 0 {
                s = s.stroke(ring(x, y, nr + 3.0, 32), 1.0, glow());
            }
        }
        s
    });
    let dial = cover(dial);

    let [cx, cy] = f.ring_c();
    let rr = f.ring_r();
    let mut glows = el().absolute(0.0, 0.0).w_full().h_full().a11y_hidden();
    // The latest event lights the surrounding sector. Older nodes retain a warm rim.
    if count > 0 {
        glows = glows.child(bloom(
            cx - rr * 0.54,
            cy - rr * 0.53,
            rr * 0.8,
            Color::srgba(0xffb43548),
        ));
    }
    for (i, (lit, selected)) in agents_glow.iter().enumerate() {
        let [x, y] = places[i];
        let r = f.agent_r();
        let halo = bloom(
            x,
            y,
            3.8 * r,
            Color::srgba(if *selected {
                0xffbf4df0
            } else if *lit {
                0xffae4088
            } else {
                0xe2933c52
            }),
        );
        glows = glows.child(if sights[i].still {
            halo
        } else {
            halo.live_opacity(&sights[i].fade)
        });
        if *selected && sights[i].still {
            glows = glows.child(bloom(x, y, 3.3 * r, cream()).live_opacity(&s.flash));
        }
    }
    for (i, c) in nodes_glow.iter().enumerate() {
        let [x, y] = f.slot(i, count);
        let r = f.node(count);
        let light = if *c == danger() {
            danger()
        } else {
            Color::srgb(0xffba4b)
        };
        let strength = 1.0 - i as f32 / count as f32;
        let offset = 0.9 * r / (rr * 0.77);
        glows = glows
            .child(bloom(
                x,
                y,
                r * 5.2,
                Color {
                    a: 0.27 + 0.42 * strength,
                    ..light
                },
            ))
            .child(bloom(
                x + (cx - x) * offset,
                y + (cy - y) * offset,
                r * 1.85,
                Color {
                    a: 0.78 + 0.2 * strength,
                    ..if *c == danger() {
                        copper()
                    } else {
                        Color::srgb(0xffd17a)
                    }
                },
            ));
    }

    s.camera.field.set([fw, fh]);
    let (pan, zoom) = s.camera.bindings();
    let mut world = el()
        .key("world")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .live_offset(pan)
        .live_scale(zoom)
        .child(glows)
        .children(crown.finish(s, &growth))
        .child(dial);

    let [rx, ry] = f.ring_c();
    if n == 0 {
        world = world.child(
            col()
                .absolute(0.0, fh / 2.0 - 18.0)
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

    // Agents on the dial: press to select, hover for details.
    for (j, x) in visible.iter().enumerate() {
        let [px, py] = places[j];
        let selected = x.id == current_id;
        let lit = selected || x.data.status == "Working";
        let project = project_name(x);
        let age = super::fmt::age(now, x.data.last);
        let id = x.id.clone();
        let (resources, usage) = usage(s, x);
        let group = s.host_of(x.pid).map_or("", |host| {
            if host.count > 1 {
                " (shared process)"
            } else {
                ""
            }
        });
        let hub = col()
            .role("button")
            .label(format!(
                "{project}, {} {}, CPU / RAM {resources}{group}, {usage}",
                x.agent, x.data.status
            ))
            .help(format!(
                "{project}\n{} · {} · {age}\nCPU / RAM  {resources}{group} · {usage}\n{}",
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
            .absolute(0.0, 0.0)
            .size(ar * 2.0, ar * 2.0)
            .radius(ar)
            .fill(Color::srgb(match (selected, lit) {
                (true, _) => 0xfff1d6,
                (_, true) => 0xf7b51e,
                _ => 0x18100b,
            }))
            .border(
                1.3,
                if lit {
                    Color::srgb(0xffecc4)
                } else {
                    Color::srgba(0xe2c094c0)
                },
            )
            .scale(if selected { 1.08 } else { 1.0 })
            .motion(Spring::new(0.38, 0.06))
            .center()
            .hover_scale(1.15)
            .cursor(Cursor::Pointer)
            .child(
                text(agent_mark(&x.agent))
                    .font(mono_font(ar * 0.68))
                    .color(if lit { Color::srgb(0x2a1a0c) } else { cream() }),
            )
            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                tx.blur();
                if s.selected_session().is_some_and(|x| x.id == id) {
                    s.toggle_tree();
                }
                s.select(id.clone());
            });
        // It opens within a frame of its own, for its size says whether it is selected.
        let sight = &sights[j];
        let frame = el()
            .key(format!("agent-{}", x.id))
            .absolute(px - ar, py - ar)
            .size(ar * 2.0, ar * 2.0)
            .motion(Spring::NONE)
            .transition(rune::Transition::none())
            .child(hub);
        world = world.child(if sight.still {
            frame
        } else {
            frame.live_scale(&sight.scale).live_opacity(&sight.fade)
        });
        let [left, top, lw] = labels[j];
        let align = if left > px {
            rune::Align::Start
        } else if left + lw < px {
            rune::Align::End
        } else {
            rune::Align::Center
        };
        let (name_c, ended) = match s.alerts.get(&x.id) {
            Some(true) => (danger(), Some("FAILED")),
            Some(false) => (glow(), Some("FINISHED")),
            None => (if lit { glow() } else { subtle() }, None),
        };
        // Its load, brighter while it is at work. How it ended comes first.
        let figure = |words: String, color: Color| {
            text(words)
                .font(mono_font(if f.compact() { 8.5 } else { 9.5 }))
                .color(color)
                .motion(Spring::NONE)
        };
        let mut figures = row().motion(Spring::NONE).gap(7.0);
        let load = load(s, x);
        if let Some(words) = ended {
            figures = figures.child(figure(words.into(), name_c));
        } else if let Some((cpu, _)) = &load {
            let hot = s.host_of(x.pid).is_some_and(|h| h.cpu >= 10.0);
            figures = figures.child(figure(cpu.clone(), if hot { glow() } else { subtle() }));
        }
        if let Some((_, memory)) = load {
            figures = figures.child(figure(memory, if lit { cream() } else { subtle() }));
        }
        let owner = x.id.clone();
        let name = col()
            .key(format!("name-{}", x.id))
            .absolute(left, top)
            .w(lw)
            .motion(Spring::NONE)
            .gap(2.0)
            .a11y_hidden()
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut State| s.select(owner.clone()))
            // It passes out of sight behind its agent.
            .opacity(
                ((within([left, top, lw, 26.0], [px, py]) - ar * 0.7) / (ar * 0.6)).clamp(0.0, 1.0),
            )
            .child(
                text(project.to_uppercase())
                    .font(micro(name_size))
                    .color(name_c)
                    .align(align)
                    .truncate()
                    .w_full(),
            )
            .child(
                match align {
                    rune::Align::Start => col().items_start(),
                    rune::Align::End => col().items_end(),
                    _ => col().items_center(),
                }
                .w_full()
                .child(figures),
            );
        world = world.child(if sight.still {
            name
        } else {
            name.live_opacity(&sight.fade)
        });
    }

    if let Some(c) = current {
        // Text in the core grows with the dial.
        let big = (rr / 150.0).clamp(1.0, 1.55);
        // The selected agent's actions: hover to read, press to open in the inspector.
        let nr = f.node(count);
        for (i, a) in recent.iter().enumerate() {
            let [x, y] = f.slot(i, count);
            let (key, files) = action_key(a);
            let open = s.expanded == key;
            let mark = match kind(a) {
                Kind::Command => ">",
                Kind::Read => "R",
                Kind::Write => "W",
                Kind::Failed => "!",
            };
            let node_key = key.clone();
            world = world.child(
                el().key(format!("node-{}-{key}", c.id))
                    .transition(rune::Transition::scale(0.78).combined(rune::Transition::opacity()))
                    .enter_delay(0.14 * i as f32 / count as f32)
                    .role("button")
                    .label(format!("Open action {}", i + 1))
                    .help(describe(a))
                    .absolute(x - nr - 2.0, y - nr - 2.0)
                    .center()
                    .child(
                        el().size(nr * 2.0, nr * 2.0)
                            .radius(nr)
                            .center()
                            .gradient(
                                if kind(a) == Kind::Failed {
                                    danger()
                                } else {
                                    Color::srgb(0xfff9eb)
                                },
                                if kind(a) == Kind::Command {
                                    Color::srgb(0xffe7b8)
                                } else {
                                    tone(kind(a))
                                },
                            )
                            .child(
                                text(mark)
                                    .font(mono_font(nr * 0.82))
                                    .color(Color::srgb(0x552e17))
                                    .hidden(nr < 7.0),
                            ),
                    )
                    .hover_scale(1.18)
                    .motion(Spring::new(0.4, 0.04))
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
        let task_label = if c.data.tasks.is_empty() && c.subagents.is_empty() {
            format!("{count} ACTIONS")
        } else if c.data.tasks.is_empty() {
            match c.subagents.len() {
                1 => "1 SUBAGENT".to_string(),
                n => format!("{n} SUBAGENTS"),
            }
        } else {
            format!("{}/{} TASKS", c.data.done(), c.data.tasks.len())
        };
        world = world.child(
            col()
                .key("core-detail")
                .role("button")
                .label("View tasks and subagents")
                .help("Open tasks and subagents")
                .focusable(true)
                .cursor(Cursor::Pointer)
                .absolute(rx - rr * 0.5, ry - 28.0 * big)
                .w(rr)
                .items_center()
                .gap(4.0)
                .child(
                    text(project_name(c).to_uppercase())
                        .font(micro(if rr < 150.0 { 9.0 } else { 10.0 * big }))
                        .color(cream())
                        .truncate()
                        .max_w(rr * 0.94),
                )
                .child(micro_text(
                    c.data.status.to_uppercase(),
                    8.5 * big,
                    state_color(&c.data.status),
                ))
                .child(
                    text(usage(s, c).0)
                        .font(mono_font(9.0 * big))
                        .color(ink())
                        .hidden(rr < 80.0),
                )
                .child(micro_text(task_label, 8.0 * big, subtle()))
                .on_press(|s: &mut State| {
                    s.inspect = true;
                    s.detail = super::Detail::Tasks;
                }),
        );
    }
    let field = viewport(s, world);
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
        (i >= 0 && (i as usize) < total_agents).then(|| ordered[i as usize].id.clone())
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
        .child(micro_text(
            format!("{working} WORKING  /  {total_agents} AGENTS"),
            9.0,
            muted(),
        ))
        .child(alerts(s))
        .child(el().grow(1.0))
        .child(step("page-prev", "‹", neighbour(-1)))
        .child(micro_text(
            if n == 0 {
                "00 / 00".to_string()
            } else {
                format!("{:02} / {total_agents:02}", sel + 1)
            },
            10.0,
            accent(),
        ))
        .child(step("page-next", "›", neighbour(1)))
        .child(
            super::button(
                "branches",
                "Tree",
                s.inspect && s.detail == super::Detail::Tree,
                false,
            )
            .help("Show subagents and processes")
            .on_press(|s: &mut State| {
                s.toggle_tree();
            }),
        )
        .child(
            super::button(
                "inspect",
                if s.inspect { "Close" } else { "Details" },
                s.inspect,
                true,
            )
            .on_press(|s: &mut State| s.inspect = !s.inspect),
        );
    col()
        .key("orbit")
        .w_full()
        .h_full()
        .child(header)
        .child(field)
}
