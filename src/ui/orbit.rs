//! Archive: sessions surround the selected session’s clockwise action history.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use rune::{Color, Cursor, Cx, El, Shape, Spring, canvas_with, col, el, row, text};

use crate::sampler::Session;
use crate::sampler::log::Action;

use super::State;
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
    /// Agents on the dial.
    n: usize,
}

impl Field {
    fn compact(&self) -> bool {
        self.w < 790.0
    }
    fn ring_r(&self) -> f32 {
        let margin = if self.compact() { 134.0 } else { 156.0 };
        (self.h * 0.5 - 73.0).min(self.w * 0.5 - margin).max(80.0)
    }
    fn ring_c(&self) -> [f32; 2] {
        [self.w * 0.5, self.h * 0.5]
    }
    fn agent_r(&self) -> f32 {
        let gap = TAU * self.ring_r() / self.n.max(1) as f32;
        (gap * 0.3).min(self.ring_r() * 0.065).clamp(10.0, 18.0)
    }
    fn agent(&self, j: usize) -> [f32; 2] {
        let [x, y] = self.ring_c();
        let rr = self.ring_r();
        let a = -FRAC_PI_2 + TAU * j as f32 / self.n.max(1) as f32;
        [x + rr * a.cos(), y + rr * a.sin()]
    }
    /// Action node radius on the inner ring.
    fn node(&self, count: usize) -> f32 {
        let r = self.ring_r();
        (r * 0.061)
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

fn bloom(x: f32, y: f32, r: f32, tint: Color) -> El {
    let alpha = |k: f32| Color {
        a: tint.a * k,
        ..tint
    };
    el().absolute(x - r, y - r)
        .size(2.0 * r, 2.0 * r)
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

fn usage(s: &State, x: &Session) -> (String, String) {
    let resources = s.host_of(x.pid).map_or_else(
        || "—   ·   —".into(),
        |host| {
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
            format!("{cpu}  ·  {memory}{shared}")
        },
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
    // Keep each resource readout beside its agent. The arrows traverse all pages.
    let capacity = if fh < 460.0 || fw < 630.0 { 8 } else { 12 };
    let start = sel / capacity * capacity;
    let visible = &ordered[start..total_agents.min(start + capacity)];
    let n = visible.len();
    let f = Field { w: fw, h: fh, n };
    let recent: Vec<&Action> = current
        .map(|c| c.live.iter().chain(&c.actions).take(SLOTS).collect())
        .unwrap_or_default();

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
                x.subagents.iter().filter(|a| a.status == "Working").count(),
                x.data
                    .context
                    .zip(x.data.limit)
                    .filter(|(_, l)| *l > 0)
                    .map(|(c, l)| (c as f32 / l as f32).clamp(0.0, 1.0)),
            )
        })
        .collect();
    let agents_glow = agents.clone();

    // Dial: guides, spokes from the core to each agent, agent discs and action nodes.
    let dial = canvas_with(move |[w, h], _| {
        let f = Field { w, h, n };
        let mut s = Shape::new();
        if n == 0 {
            return s;
        }
        let [rx, ry] = f.ring_c();
        let rr = f.ring_r();
        let line = Color::srgba(0xffcb7c54);
        let faint_line = Color::srgba(0xe8ba7b45);
        // Two glass rims. The exposed perimeter stays clear between agents.
        s = s.fill(circle(rx, ry, rr * 0.50, 96), Color::srgba(0x100e1048));
        s = s.stroke(ring(rx, ry, rr * 0.50, 112), 0.85, line);
        s = s.stroke(ring(rx, ry, rr * 0.44, 112), 0.85, Color::srgba(0xffb24842));
        let ar = f.agent_r();
        for (j, (lit, selected)) in agents.iter().enumerate() {
            let [x, y] = f.agent(j);
            let a = -FRAC_PI_2 + TAU * j as f32 / n as f32;
            let inner = [rx + rr * 0.815 * a.cos(), ry + rr * 0.815 * a.sin()];
            s = s.fill(
                circle(rx + rr * 0.86 * a.cos(), ry + rr * 0.86 * a.sin(), 1.25, 10),
                if *lit || *selected { cream() } else { tan() },
            );
            let spoke = if *selected {
                Color::srgba(0xf5c25acc)
            } else if *lit {
                line
            } else {
                faint_line
            };
            s = s.line(
                inner,
                [x - ar * a.cos(), y - ar * a.sin()],
                if *selected { 1.2 } else { 0.8 },
                rune::LineCap::Round,
                spoke,
            );
            if *selected {
                s = s.stroke(ring(x, y, ar + 3.0, 32), 1.2, glow());
                s = s.stroke(ring(x, y, ar + 12.0, 36), 1.0, Color::srgba(0xf5b83d60));
            }
            let (done, total, children, context) = progress[j];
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
            for i in 0..children.min(6) {
                let theta = a + 1.1 + i as f32 * 0.25;
                s = s.fill(
                    circle(
                        x + (ar + 10.0) * theta.cos(),
                        y + (ar + 10.0) * theta.sin(),
                        2.4,
                        12,
                    ),
                    glow(),
                );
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
    })
    .absolute(0.0, 0.0)
    .w_full()
    .h_full()
    .a11y_hidden();

    let [cx, cy] = f.ring_c();
    let rr = f.ring_r();
    let mut glows = el().absolute(0.0, 0.0).w_full().h_full().a11y_hidden();
    // The latest event lights the surrounding sector. Older nodes retain a warm rim.
    if count > 0 {
        glows = glows.child(bloom(
            cx - rr * 0.54,
            cy - rr * 0.53,
            rr * 0.94,
            Color::srgba(0xffb43582),
        ));
    }
    for (i, (lit, selected)) in agents_glow.iter().enumerate() {
        let [x, y] = f.agent(i);
        let r = f.agent_r();
        glows = glows.child(bloom(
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
        ));
        if *selected {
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

    let mut field = el()
        .key("orbit-field")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .clip_soft(7.0)
        .child(glows)
        .child(dial);

    let [rx, ry] = f.ring_c();
    if n == 0 {
        field = field.child(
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
    let ar = f.agent_r();
    for (j, x) in visible.iter().enumerate() {
        let [px, py] = f.agent(j);
        let selected = x.id == current_id;
        let lit = selected || x.data.status == "Working";
        let a = -FRAC_PI_2 + TAU * j as f32 / n.max(1) as f32;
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
        field = field.child(
            col()
                .key(format!("agent-{}", x.id))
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
                .absolute(px - ar, py - ar)
                .size(ar * 2.0, ar * 2.0)
                .radius(ar)
                .gradient(
                    if selected {
                        Color::srgb(0xffefba)
                    } else if lit {
                        Color::srgba(0xca7526e0)
                    } else {
                        Color::srgba(0x663d2260)
                    },
                    if selected {
                        Color::srgb(0xe4962d)
                    } else if lit {
                        Color::srgba(0x7d390ac0)
                    } else {
                        Color::srgba(0x28191770)
                    },
                )
                .border(
                    1.1,
                    if lit {
                        cream()
                    } else {
                        Color::srgba(0xffe4bccc)
                    },
                )
                .scale(if selected { 1.08 } else { 1.0 })
                .motion(Spring::new(0.38, 0.06))
                .center()
                .hover_scale(1.15)
                .cursor(Cursor::Pointer)
                .child(
                    text(agent_mark(&x.agent))
                        .font(sans(ar * 0.7, 500.0))
                        .color(if selected {
                            Color::srgb(0x452604)
                        } else {
                            cream()
                        }),
                )
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    tx.blur();
                    if s.selected_session().is_some_and(|x| x.id == id) {
                        s.toggle_tree();
                    }
                    s.select(id.clone());
                }),
        );
        // Label outside the dial, on the node's own bearing.
        let lw = if f.compact() { 96.0 } else { 108.0 };
        let reach = rr + ar + 19.0;
        let (lx, ly) = (rx + reach * a.cos(), ry + reach * a.sin());
        let (left, align) = if a.cos() > 0.25 {
            (lx + 6.0, rune::Align::Start)
        } else if a.cos() < -0.25 {
            (lx - lw - 6.0, rune::Align::End)
        } else {
            (lx - lw / 2.0, rune::Align::Center)
        };
        let top = if a.sin() < -0.6 {
            ly - 23.0
        } else if a.sin() > 0.6 {
            ly
        } else {
            ly - 11.0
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
                        .font(micro(if f.compact() { 8.5 } else { 9.5 }))
                        .color(name_c)
                        .align(align)
                        .truncate()
                        .w_full(),
                )
                .child(
                    text(resources)
                        .font(mono_font(if f.compact() { 9.0 } else { 10.0 }))
                        .color(ink())
                        .align(align)
                        .truncate()
                        .w_full(),
                ),
        );
    }

    if let Some(c) = current {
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
            field = field.child(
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
            format!("{} SUBAGENTS", c.subagents.len())
        } else {
            format!("{}/{} TASKS", c.data.done(), c.data.tasks.len())
        };
        field = field.child(
            col()
                .key("core-detail")
                .role("button")
                .label("View tasks and subagents")
                .help("Open tasks and subagents")
                .focusable(true)
                .cursor(Cursor::Pointer)
                .absolute(rx - rr * 0.5, ry - 20.0)
                .w(rr)
                .items_center()
                .gap(4.0)
                .child(
                    text(project_name(c).to_uppercase())
                        .font(micro(if rr < 150.0 { 9.0 } else { 11.0 }))
                        .color(cream())
                        .truncate()
                        .max_w(rr * 0.94),
                )
                .child(micro_text(
                    c.data.status.to_uppercase(),
                    8.5,
                    state_color(&c.data.status),
                ))
                .child(micro_text(task_label, 8.0, subtle()))
                .on_press(|s: &mut State| {
                    s.inspect = true;
                    s.detail = super::Detail::Tasks;
                }),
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
    let mut legend = row()
        .w_full()
        .px(20.0)
        .pb(14.0)
        .pt(4.0)
        .gap(7.0)
        .items_center();
    for (name, c) in [
        ("COMMAND", cream()),
        ("WRITE", copper()),
        ("READ", tan()),
        ("FAILED", danger()),
    ] {
        let d = el().size(7.0, 7.0).radius(3.5).fill(c);
        legend = legend
            .child(d)
            .child(micro_text(name, 8.5, subtle()).mr(8.0));
    }
    legend = legend.child(el().grow(1.0)).child(
        micro_text("CPU %   ·   RAM     /     ARC   CONTEXT", 8.5, subtle()).hidden(fw <= 760.0),
    );

    col()
        .key("orbit")
        .w_full()
        .h_full()
        .child(header)
        .child(field)
        .child(legend)
}
