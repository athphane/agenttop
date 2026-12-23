//! What agents have spawned, drawn as branches growing out of their node on the dial.

use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;

use rune::{Color, Cursor, El, LineCap, Shape, canvas_with, canvas_with_live, el, row, text};

use super::{Detail, State, theme::*};
use crate::sampler::{Frame, Host, Member, Session, is_launcher};

const LEAF: f32 = 18.0;
const PARENT: f32 = 32.0;
/// The most dots that stand for branches without room of their own.
const STRING: usize = 12;

/// A subagent, or a process with everything beneath it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    name: String,
    /// A subagent's type. Empty for processes.
    detail: String,
    /// The subagent's own session on the dial.
    session: Option<String>,
    agent: bool,
    working: bool,
    /// Size, activity and kind of the entries that did not fit, which this stands for.
    rest: Vec<(f32, bool, bool)>,
    cpu: f32,
    rss: u64,
    copies: usize,
    kids: Vec<Node>,
}

impl Node {
    /// Whether it or anything beneath it is working.
    fn busy(&self) -> bool {
        self.working || self.cpu >= 1.0 || self.kids.iter().any(Node::busy)
    }
    fn total(&self) -> u64 {
        self.rss + self.kids.iter().map(Node::total).sum::<u64>()
    }
    fn height(&self, levels: usize) -> f32 {
        if levels <= 1 || self.kids.is_empty() {
            return LEAF;
        }
        // A parent's label sits above its branch, so an only child needs a taller row.
        let kids: f32 = self.kids.iter().map(|k| k.height(levels - 1)).sum();
        kids.max(PARENT)
    }
    /// Takes in another process that is the same tool.
    fn absorb(&mut self, other: Node) {
        self.cpu += other.cpu;
        self.rss += other.rss;
        for kid in other.kids {
            add(&mut self.kids, kid);
        }
    }
}

/// Adds a process, folding repeats of one tool together.
fn add(all: &mut Vec<Node>, node: Node) {
    if let Some(same) = all.iter_mut().find(|n| n.name == node.name) {
        same.copies += node.copies;
        same.absorb(node);
    } else {
        all.push(node);
    }
}

/// Turns depth-first members into a tree of tools, without the wrappers that start them.
fn grow(members: &[Member]) -> Vec<Node> {
    let mut all = Vec::new();
    let mut i = 0;
    while i < members.len() {
        let head = &members[i];
        let mut end = i + 1;
        while end < members.len() && members[end].depth > head.depth {
            end += 1;
        }
        let kids = grow(&members[i + 1..end]);
        i = end;
        // Windows gives every console program a console host. It is not a tool.
        if head.name.eq_ignore_ascii_case("conhost") {
            continue;
        }
        let mut node = Node {
            name: head.label().to_string(),
            cpu: head.cpu,
            rss: head.rss,
            copies: 1,
            ..Default::default()
        };
        for kid in kids {
            if kid.name == node.name {
                node.absorb(kid);
            } else {
                add(&mut node.kids, kid);
            }
        }
        // A tool that starts itself again through one helper is still one tool.
        while let [via] = &node.kids[..]
            && let [again] = &via.kids[..]
            && again.name == node.name
        {
            let mut via = node.kids.remove(0);
            let again = via.kids.remove(0);
            node.absorb(via);
            node.absorb(again);
        }
        // A launcher whose arguments name nothing stands for the one tool it runs.
        if head.title.is_none() && is_launcher(&head.name) && node.kids.len() == 1 {
            let mut tool = node.kids.remove(0);
            tool.cpu += node.cpu;
            tool.rss += node.rss;
            node = tool;
        }
        add(&mut all, node);
    }
    order(&mut all);
    all
}

/// Largest first. Coarse memory steps keep branches from trading places every second.
fn order(all: &mut [Node]) {
    all.sort_by(|a, b| (b.total() >> 25, &a.name).cmp(&(a.total() >> 25, &b.name)));
}

fn processes(host: &Host) -> Vec<Node> {
    let mut all = Vec::new();
    for family in host.members.chunk_by(|_, m| m.depth > 0) {
        for node in grow(&family[1..]) {
            add(&mut all, node);
        }
    }
    order(&mut all);
    all
}

/// Subagents, working ones first.
fn subagents(x: &Session) -> Vec<Node> {
    let mut all: Vec<Node> = x
        .subagents
        .iter()
        .map(|a| Node {
            name: if a.description.is_empty() {
                a.name.clone()
            } else {
                a.description.clone()
            },
            detail: a.name.clone(),
            session: a.session.clone(),
            agent: true,
            working: a.status == "Working",
            copies: 1,
            ..Default::default()
        })
        .collect();
    all.sort_by_key(|n| !n.working);
    all
}

/// What each session has spawned, by session. Sessions that share a process group cannot be told
/// apart, so its processes grow from the first of them only.
pub fn trees(frame: &Frame) -> HashMap<String, Vec<Node>> {
    let mut claimed = HashSet::new();
    frame
        .sessions
        .iter()
        .map(|x| {
            let mut nodes = subagents(x);
            if let Some(host) = frame.hosts.iter().find(|h| h.pid == x.pid)
                && claimed.insert(host.pid)
            {
                nodes.extend(processes(host));
            }
            (x.id.clone(), nodes)
        })
        .collect()
}

/// A dot's radius grows with the logarithm of memory: 8 MiB is small, 1 GiB is large.
fn dot_size(rss: u64) -> f32 {
    let mib = (rss >> 20).max(1) as f32;
    (1.2 + mib.log2() * 0.36).clamp(1.9, 5.0)
}

fn path(parent: &str, node: &Node) -> String {
    let kind = if node.agent { "@" } else { "" };
    format!("{parent}/{kind}{}", node.name)
}

/// The key of everything every agent has spawned, in drawing order.
pub fn keys(order: &[String], trees: &HashMap<String, Vec<Node>>) -> Vec<String> {
    fn walk(nodes: &[Node], parent: &str, out: &mut Vec<String>) {
        for n in nodes {
            let key = path(parent, n);
            walk(&n.kids, &key, out);
            out.push(key);
        }
    }
    let mut out = Vec::new();
    for id in order {
        walk(trees.get(id).map_or(&[], Vec::as_slice), id, &mut out);
    }
    out
}

/// The strip of the window one agent's branches may fill.
#[derive(Clone, Copy, Debug)]
pub struct Ground {
    /// The end of the agent's trunk, where its branches part.
    pub hub: [f32; 2],
    /// 1 when branches grow right, -1 when they grow left.
    pub dir: f32,
    /// Space from the hub outward, and up and down in total.
    pub width: f32,
    pub height: f32,
}

impl Ground {
    /// Distance from the hub to the first branches, and between generations.
    fn steps(&self) -> (f32, f32) {
        if self.width >= 420.0 {
            (74.0, 130.0)
        } else if self.width >= 260.0 {
            (52.0, 104.0)
        } else {
            (34.0, 92.0)
        }
    }
    /// How many generations fit across, at least one.
    fn levels(&self) -> usize {
        let (first, step) = self.steps();
        (1 + ((self.width - first - 112.0) / step).max(0.0) as usize).min(4)
    }
}

fn tall(nodes: &[Node], levels: usize) -> f32 {
    nodes.iter().map(|n| n.height(levels)).sum()
}

/// The height at which all of an agent's branches show.
pub fn wanted(nodes: &[Node], ground: &Ground) -> f32 {
    tall(nodes, ground.levels())
}

/// Shares `room` between strips that each need at least `least` and would like `want`, in
/// proportion to their weight. What nobody wants is left for spacing.
pub fn share(room: f32, least: f32, wants: &[(f32, f32)]) -> Vec<f32> {
    let least = least.min(room / wants.len().max(1) as f32);
    let mut got = vec![least; wants.len()];
    let mut left = room - least * wants.len() as f32;
    for _ in 0..wants.len() {
        let open: Vec<usize> = (0..wants.len())
            .filter(|&i| wants[i].0 > got[i] + 0.01)
            .collect();
        let weight: f32 = open.iter().map(|&i| wants[i].1).sum();
        if open.is_empty() || left < 0.5 {
            break;
        }
        let pool = left;
        for i in open {
            let more = (pool * wants[i].1 / weight).min(wants[i].0 - got[i]);
            got[i] += more;
            left -= more;
        }
    }
    got
}

struct Branch {
    node: Node,
    /// Its session and path of names, which outlive changes of order.
    key: String,
    busy: bool,
    depth: usize,
    parent: Option<usize>,
    /// Whether its children are drawn, so its label sits above the branch.
    opens: bool,
    at: [f32; 2],
}

/// Lays nodes out depth first from `top`; a parent sits midway between its children.
fn lay(
    nodes: Vec<Node>,
    levels: usize,
    root: &str,
    parent: Option<usize>,
    top: &mut f32,
    out: &mut Vec<Branch>,
) {
    for mut node in nodes {
        let depth = parent.map_or(0, |p| out[p].depth + 1);
        let height = node.height(levels);
        let start = *top;
        *top += height;
        let busy = node.busy();
        let kids = if levels > 1 {
            std::mem::take(&mut node.kids)
        } else {
            vec![]
        };
        let me = out.len();
        let key = path(parent.map_or(root, |p| &out[p].key), &node);
        out.push(Branch {
            node,
            key,
            busy,
            depth,
            parent,
            opens: !kids.is_empty(),
            at: [0.0, start + height * 0.5],
        });
        if kids.is_empty() {
            continue;
        }
        let mut inner = start + height - tall(&kids, levels - 1);
        lay(kids, levels - 1, root, Some(me), &mut inner, out);
        let mut own = out.iter().filter(|b| b.parent == Some(me)).map(|b| b.at[1]);
        let first = own.next().unwrap_or(0.0);
        let last = own.next_back().unwrap_or(first);
        out[me].at[1] = (first + last) * 0.5;
    }
}

/// Keeps as many nodes as fit in `room` points. One last row stands for the others.
fn trim(nodes: &mut Vec<Node>, levels: usize, room: f32) {
    if nodes.is_empty() || tall(nodes, levels) <= room {
        return;
    }
    let mut used = LEAF;
    let keep = nodes
        .iter()
        .take_while(|n| {
            used += n.height(levels);
            used <= room
        })
        .count();
    let hidden = nodes.split_off(keep);
    nodes.push(Node {
        name: format!("+{}", hidden.len()),
        rest: hidden
            .iter()
            .map(|n| (dot_size(n.rss), n.busy(), n.agent))
            .collect(),
        copies: 1,
        ..Default::default()
    });
}

/// Places every branch that fits in the ground.
fn place(id: &str, mut nodes: Vec<Node>, g: &Ground) -> Vec<Branch> {
    let (first, step) = g.steps();
    let mut levels = g.levels();
    while levels > 1 && tall(&nodes, levels) > g.height {
        levels -= 1;
    }
    trim(&mut nodes, levels, g.height);
    let height = tall(&nodes, levels);
    let mut top = g.hub[1] - height * 0.5;
    let mut all = Vec::new();
    lay(nodes, levels, id, None, &mut top, &mut all);
    let open = (g.height * 0.94 / height.max(1.0)).clamp(1.0, 1.35);
    // Each crown is rounded: outer branches are shorter than those straight ahead.
    let half = (height * open * 0.5).max(40.0) * 1.04;
    for b in &mut all {
        let y = (b.at[1] - g.hub[1]) * open;
        let bow = (1.0 - (y / half).powi(2)).max(0.0).sqrt();
        let out = first * (0.7 + 0.3 * bow) + b.depth as f32 * step;
        b.at = [g.hub[0] + g.dir * out, g.hub[1] + y];
    }
    all
}

fn curve(a: [f32; 2], c: [f32; 2], d: [f32; 2], b: [f32; 2]) -> Vec<[f32; 2]> {
    const STEPS: usize = 14;
    (0..=STEPS)
        .map(|i| {
            let t = i as f32 / STEPS as f32;
            let u = 1.0 - t;
            let mix = |k: usize| {
                u * u * u * a[k]
                    + 3.0 * u * u * t * c[k]
                    + 3.0 * u * t * t * d[k]
                    + t * t * t * b[k]
            };
            [mix(0), mix(1)]
        })
        .collect()
}

/// A wire that leaves and arrives level.
fn wire(from: [f32; 2], to: [f32; 2]) -> Vec<[f32; 2]> {
    let mid = (from[0] + to[0]) * 0.5;
    curve(from, [mid, from[1]], [mid, to[1]], to)
}

/// The point a fraction `t` along evenly stepped points.
fn along(points: &[[f32; 2]], t: f32) -> [f32; 2] {
    let k = t.clamp(0.0, 1.0) * (points.len() - 1) as f32;
    let i = (k as usize).min(points.len() - 2);
    let (a, b, f) = (points[i], points[i + 1], k - i as f32);
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
}

fn memory(rss: u64) -> String {
    if rss >= 1000 << 20 {
        format!("{:.1}G", rss as f64 / (1u64 << 30) as f64)
    } else {
        format!("{}M", rss >> 20)
    }
}

/// How brightly a wire is drawn.
#[derive(Clone, Copy, PartialEq)]
enum Light {
    /// Belongs to an agent that is not working.
    Dim,
    /// Belongs to a working agent.
    Warm,
    /// Work is happening at the end of it.
    Lit,
}

struct Wire {
    path: Vec<[f32; 2]>,
    grown: f32,
    light: Light,
    width: f32,
    /// Where it lies on the way out from the dial's centre, for light that moves along it.
    order: f32,
}

struct Dot {
    at: [f32; 2],
    size: f32,
    light: Light,
    agent: bool,
    grown: f32,
}

/// Where one agent sits, and what its strip holds.
pub struct Seat<'a> {
    pub session: &'a Session,
    pub node: [f32; 2],
    /// Distance from the node's centre at which its trunk starts.
    pub edge: f32,
    pub ground: Ground,
    pub working: bool,
}

/// Every agent's branches, gathered so that one canvas draws them all.
#[derive(Default)]
pub struct Crown {
    wires: Vec<Wire>,
    dots: Vec<Dot>,
    glows: Vec<El>,
    labels: Vec<El>,
    /// Nodes that send out rings while they work.
    pings: Vec<([f32; 2], f32)>,
}

impl Crown {
    /// Adds the wire from the dial's centre to an agent.
    pub fn spoke(&mut self, from: [f32; 2], to: [f32; 2], node: [f32; 2], working: bool) {
        self.wires.push(Wire {
            path: wire(from, to),
            grown: 1.0,
            light: if working { Light::Lit } else { Light::Dim },
            width: if working { 1.4 } else { 0.8 },
            order: 0.0,
        });
        if working {
            self.pings.push((node, 26.0));
        }
    }

    /// Adds one agent's trunk and branches.
    pub fn grow(&mut self, s: &State, seat: &Seat, motion: &mut Motion) {
        let x = seat.session;
        let g = &seat.ground;
        let nodes = s.trees.get(&x.id).cloned().unwrap_or_default();
        if nodes.is_empty() {
            return;
        }
        let base = if seat.working {
            Light::Warm
        } else {
            Light::Dim
        };
        let busy = nodes.iter().any(Node::busy);
        self.wires.push(Wire {
            path: wire([seat.node[0] + g.dir * seat.edge, seat.node[1]], g.hub),
            grown: 1.0,
            light: if busy { Light::Lit } else { base },
            width: 1.5,
            order: 1.0,
        });
        let mut all = place(&x.id, nodes, g);
        for b in &mut all {
            b.at = motion.glide(&b.key, b.at);
        }
        let stirred = s.stirred();
        let count = all.len() as f32;
        let edge = g.hub[0] + g.dir * g.width;
        for (i, b) in all.iter().enumerate() {
            // Growth runs outward by generation, and down the crown within one.
            let grown = if s.sprouts.contains(&b.key) {
                let delay = (0.3 + 0.1 * b.depth as f32 + 0.15 * i as f32 / count).min(0.6);
                let t = ((stirred - delay) / 0.4).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            } else {
                1.0
            };
            let from = b.parent.map_or(g.hub, |p| all[p].at);
            let light = if b.busy { Light::Lit } else { base };
            self.wires.push(Wire {
                path: wire(from, b.at),
                grown,
                light,
                width: if b.busy { 1.5 } else { 0.9 },
                order: 2.0 + b.depth as f32,
            });
            let size = if b.node.agent {
                4.4
            } else {
                dot_size(b.node.rss)
            };
            if b.busy {
                self.glows.push(super::orbit::bloom(
                    b.at[0],
                    b.at[1],
                    size * 4.0 + if b.node.agent { 14.0 } else { 6.0 },
                    Color {
                        a: 0.8 * grown,
                        ..glow()
                    },
                ));
            }
            if b.node.rest.is_empty() {
                self.dots.push(Dot {
                    at: b.at,
                    size,
                    light,
                    agent: b.node.agent,
                    grown,
                });
                if b.node.agent && b.node.working && grown >= 1.0 {
                    self.pings.push((b.at, 13.0));
                }
            }
            // What does not fit still shows, as a string of dots.
            for (k, &(size, busy, agent)) in b.node.rest.iter().take(STRING).enumerate() {
                self.dots.push(Dot {
                    at: [b.at[0] + g.dir * k as f32 * 9.0, b.at[1]],
                    size: if agent { 3.0 } else { size * 0.7 },
                    light: if busy { Light::Lit } else { base },
                    agent,
                    grown,
                });
            }
            let fade = ((grown - 0.5) * 2.0).max(0.0);
            let dim = if b.busy {
                1.0
            } else if seat.working {
                0.92
            } else {
                0.62
            };
            self.labels
                .push(label(s, x, i, b, g, size, edge).opacity(fade * dim));
        }
    }

    /// The gathered drawing: light behind, wires and dots, moving light, then labels.
    pub fn finish(self, s: &State) -> Vec<El> {
        let Crown {
            wires,
            dots,
            glows,
            labels,
            pings,
        } = self;
        let flows: Vec<_> = wires
            .iter()
            .filter(|w| w.light == Light::Lit && w.grown >= 1.0)
            .map(|w| (w.path.clone(), w.order))
            .collect();
        s.flowing.set(!flows.is_empty() || !pings.is_empty());
        let mut parts = glows;
        parts.push(cover(canvas_with(move |_, _| {
            let mut s = Shape::new();
            for w in wires.iter().filter(|w| w.grown > 0.0) {
                let path = if w.grown >= 1.0 {
                    w.path.clone()
                } else {
                    let end = (w.grown * (w.path.len() - 1) as f32) as usize;
                    let mut path = w.path[..=end].to_vec();
                    path.push(along(&w.path, w.grown));
                    path
                };
                let tint = Color::srgba(match w.light {
                    Light::Lit => 0xffc658e0,
                    Light::Warm => 0xf0bb6c78,
                    Light::Dim => 0xc99c6440,
                });
                s = s.stroke(path, w.width, tint);
            }
            for d in &dots {
                let k = (d.grown - 0.6) / 0.4;
                if k <= 0.0 {
                    continue;
                }
                let [x, y] = d.at;
                let tint = match d.light {
                    Light::Lit => cream(),
                    Light::Warm => tan(),
                    Light::Dim => Color { a: 0.62, ..tan() },
                };
                if d.agent {
                    let rim = if d.light == Light::Lit { glow() } else { tint };
                    s = s.fill(circle(x, y, d.size * k, 20), Color::srgb(0x2a1a10));
                    s = s.stroke(ring(x, y, d.size * k, 24), 1.3, rim);
                    s = s.fill(circle(x, y, d.size * 0.42 * k, 12), tint);
                } else {
                    s = s.fill(circle(x, y, d.size * k, 18), tint);
                }
            }
            s
        })));
        if s.flowing.get() {
            let phase = s.flow.clone();
            parts.push(cover(canvas_with_live(&s.flow_rev, move |_, _, mut s| {
                let now = phase.get();
                for (path, order) in &flows {
                    // Each wire follows the one before it, so light runs outward.
                    let t = (now - order * 0.5).rem_euclid(1.0);
                    for t in [t, (t + 0.5).fract()] {
                        let fade = (t * PI).sin();
                        let tint = |a: f32| Color {
                            a: a * fade,
                            ..cream()
                        };
                        let [x, y] = along(path, t);
                        let tail = along(path, t - 0.09);
                        s = s.line(tail, [x, y], 2.0, LineCap::Round, tint(0.55));
                        s = s.fill(circle(x, y, 1.9, 10), tint(1.0));
                    }
                }
                for (i, ([x, y], reach)) in pings.iter().enumerate() {
                    let t = (now + i as f32 * 0.37).fract();
                    let tint = Color {
                        a: 0.75 * (1.0 - t).powi(2),
                        ..glow()
                    };
                    s = s.stroke(ring(*x, *y, reach * (0.4 + 0.9 * t), 28), 1.3, tint);
                }
                s
            })));
        }
        parts.extend(labels);
        parts
    }
}

fn cover(canvas: El) -> El {
    canvas.absolute(0.0, 0.0).w_full().h_full().a11y_hidden()
}

/// A node's name and figures, which open what it stands for.
fn label(s: &State, x: &Session, i: usize, b: &Branch, g: &Ground, size: f32, edge: f32) -> El {
    let n = &b.node;
    let rest = !n.rest.is_empty();
    let mut name = if n.copies > 1 {
        format!("{} ×{}", n.name, n.copies)
    } else {
        n.name.clone()
    };
    // Generations that do not fit across are named in line.
    let mut inner = n.kids.first();
    while let Some(kid) = inner.filter(|_| !b.opens) {
        name = format!("{name} › {}", kid.name);
        inner = kid.kids.first();
    }
    let hot = n.cpu >= 1.0 || n.working;
    let figure = if n.agent || rest {
        n.detail.clone()
    } else if s.frame.cpu.is_some() && n.cpu >= 0.05 {
        format!("{:.1}%  {}", n.cpu, memory(n.rss))
    } else {
        memory(n.rss)
    };
    let past = if rest {
        n.rest.len().min(STRING) as f32 * 9.0
    } else {
        size + 5.0
    };
    let near = b.at[0] + g.dir * if b.opens { 1.0 } else { past };
    let wide = if b.opens {
        g.steps().1 - 10.0
    } else {
        ((edge - near) * g.dir).max(24.0)
    };
    // In a tight space the name wins; the tooltip still has the rest.
    let beside = figure.chars().count() as f32 * 5.2 + 7.0;
    let fits = (name.chars().count() as f32 * 5.9).min(84.0) + beside <= wide;
    let title = text(name.clone())
        .font(sans(11.0, if hot { 600.0 } else { 400.0 }))
        .color(if rest { subtle() } else { ink() })
        .truncate()
        .max_w(if fits { wide - beside } else { wide });
    let small = text(figure.clone())
        .font(mono_font(8.5))
        .color(if hot { glow() } else { subtle() })
        .hidden(!fits || figure.is_empty());
    let words = row().w(wide).h_full().gap(6.0).items_center();
    let words = if g.dir > 0.0 {
        words.child(title).child(small)
    } else {
        words.child(el().grow(1.0)).child(small).child(title)
    };
    let h = 15.0;
    let y = if b.opens {
        b.at[1] - h - 1.0
    } else {
        b.at[1] - h * 0.5
    };
    let target = n.session.clone();
    let owner = x.id.clone();
    let hint = if target.is_some() {
        "Open this subagent"
    } else {
        "Open full tree"
    };
    let status = match (n.agent, n.working) {
        (true, true) => " · Working",
        (true, false) => " · Not working",
        _ => "",
    };
    el().key(format!("branch-{}-{i}", b.key))
        .role("button")
        .label(format!("{name}, {figure}{status}. {hint}"))
        .help(format!("{name}\n{figure}{status}\n{hint}"))
        .focusable(true)
        .cursor(Cursor::Pointer)
        .absolute(if g.dir > 0.0 { near } else { near - wide }, y)
        .size(wide, h)
        .radius(4.0)
        .hover_fill(hover_bg())
        .child(words)
        .on_press(move |s: &mut State| match &target {
            Some(id) => s.select(id.clone()),
            None => {
                s.select(owner.clone());
                s.inspect = true;
                s.detail = Detail::Tree;
            }
        })
}

/// Glides whatever is drawn from where it last was whenever the layout is stirred.
#[derive(Default)]
pub struct Motion {
    serial: u64,
    inspect: bool,
    from: HashMap<String, [f32; 2]>,
    last: HashMap<String, [f32; 2]>,
    next: HashMap<String, [f32; 2]>,
    t: f32,
}

impl Motion {
    /// Starts a frame. `t` runs from 0 to 1 over the stir numbered `serial`.
    pub fn begin(&mut self, serial: u64, inspect: bool, t: f32) {
        if serial != self.serial {
            self.serial = serial;
            self.inspect = inspect;
            self.from = std::mem::take(&mut self.last);
        } else {
            self.last.clear();
        }
        // The inspector moved everything, and the stir for it starts with the next poll.
        let t = if inspect == self.inspect {
            (t / 0.65).min(1.0)
        } else {
            0.0
        };
        self.t = t * t * (3.0 - 2.0 * t);
    }
    pub fn glide(&mut self, key: &str, to: [f32; 2]) -> [f32; 2] {
        let at = match self.from.get(key) {
            Some(from) => [0, 1].map(|k| from[k] + (to[k] - from[k]) * self.t),
            None => to,
        };
        self.next.insert(key.to_string(), at);
        at
    }
    /// Ends a frame, which the next stir starts from.
    pub fn end(&mut self) {
        std::mem::swap(&mut self.last, &mut self.next);
        self.next.clear();
        if self.t >= 1.0 {
            self.from.clone_from(&self.last);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(depth: u32, name: &str, title: Option<&str>, mib: u64) -> Member {
        Member {
            depth,
            name: name.into(),
            title: title.map(str::to_string),
            rss: mib << 20,
            cpu: 1.0,
            ..Default::default()
        }
    }

    fn host() -> Host {
        Host {
            members: vec![
                member(0, "claude", None, 900),
                member(1, "cmd", Some("tool"), 5),
                member(2, "conhost", None, 5),
                member(2, "node", Some("tool"), 90),
                member(1, "conhost", None, 5),
                member(1, "bash", None, 10),
                member(2, "cargo", None, 20),
                member(3, "rustc", None, 30),
                member(3, "rustc", None, 30),
                member(1, "node", Some("tool"), 100),
                member(1, "cmd", None, 5),
                member(2, "git", None, 6),
                member(1, "node", Some("again"), 1),
                member(2, "helper", None, 1),
                member(3, "node", Some("again"), 1),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn wrappers_and_repeats_fold_while_subprocesses_branch() {
        let got = processes(&host());
        let names: Vec<_> = got.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["tool", "bash", "again", "git"]);
        assert_eq!((got[0].copies, got[0].cpu, got[0].rss >> 20), (2, 3.0, 195));
        let cargo = &got[1].kids[0];
        assert_eq!((cargo.name.as_str(), cargo.kids[0].copies), ("cargo", 2));
        assert_eq!((got[2].rss >> 20, got[2].kids.len()), (3, 0));
        assert_eq!(got[3].rss >> 20, 11);
    }

    #[test]
    fn branches_stay_inside_their_ground() {
        for (width, height) in [(150.0, 46.0), (270.0, 90.0), (440.0, 300.0), (600.0, 900.0)] {
            for count in [0, 1, 5, 60] {
                for dir in [1.0, -1.0] {
                    let nodes: Vec<Node> = (0..count)
                        .map(|i| Node {
                            name: i.to_string(),
                            kids: if i % 2 == 0 {
                                vec![]
                            } else {
                                processes(&host())
                            },
                            ..Default::default()
                        })
                        .collect();
                    let g = Ground {
                        hub: [0.0, 0.0],
                        dir,
                        width,
                        height,
                    };
                    let all = place("id", nodes, &g);
                    assert_eq!(all.is_empty(), count == 0);
                    for b in &all {
                        assert!(b.at[1].abs() < height * 0.5, "{:?} in {g:?}", b.at);
                        assert!(b.at[0] * dir > 0.0 && b.at[0] * dir + 100.0 < width);
                    }
                }
            }
        }
    }

    #[test]
    fn strips_share_the_height() {
        let got = share(500.0, 50.0, &[(400.0, 3.0), (400.0, 1.0), (20.0, 1.0)]);
        assert!((got.iter().sum::<f32>() - 500.0).abs() < 1.0, "{got:?}");
        assert!(got[0] > got[1] && got[1] > got[2], "{got:?}");
        assert_eq!(share(500.0, 50.0, &[(60.0, 1.0)]), [60.0]);
        assert_eq!(share(60.0, 50.0, &[(90.0, 1.0), (90.0, 1.0)]), [30.0, 30.0]);
        assert!(share(60.0, 50.0, &[]).is_empty());
    }

    #[test]
    fn motion_starts_from_what_was_drawn() {
        let mut m = Motion::default();
        let mut step = |serial, inspect, t, to| {
            m.begin(serial, inspect, t);
            let at = m.glide("a", [to, 0.0])[0];
            m.end();
            at
        };
        assert_eq!(step(0, false, 1.0, 10.0), 10.0);
        assert_eq!(step(1, false, 0.0, 20.0), 10.0);
        let mid = step(1, false, 0.3, 20.0);
        assert!(mid > 10.0 && mid < 20.0);
        // A second stir part way through carries on from there.
        assert_eq!(step(2, false, 0.0, 50.0), mid);
        assert_eq!(step(2, false, 1.0, 50.0), 50.0);
        // Opening the inspector holds still until its stir starts.
        assert_eq!(step(2, true, 1.0, 80.0), 50.0);
        assert_eq!(step(3, true, 0.0, 80.0), 50.0);
        assert_eq!(step(3, true, 1.0, 80.0), 80.0);
    }
}
