//! What agents have spawned, drawn as branches growing out of their node on the dial.

use rune::{Color, Cursor, El, LineCap, Shape, canvas_with, canvas_with_live, col, el, row, text};

use super::{Detail, State, theme::*};
use crate::sampler::{Host, Member, Session, is_launcher};

const LEAF: f32 = 21.0;
const AGENT_LEAF: f32 = 32.0;
const PARENT: f32 = 34.0;
/// Clear space between subagents and processes.
const GAP: f32 = 14.0;

/// A subagent, or a process with everything beneath it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Node {
    name: String,
    /// A subagent's type and status. Empty for processes.
    detail: String,
    /// The subagent's own session on the dial.
    session: Option<String>,
    agent: bool,
    working: bool,
    /// Stands for entries that do not fit.
    rest: bool,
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
    fn leaf(&self) -> f32 {
        if self.agent { AGENT_LEAF } else { LEAF }
    }
    fn height(&self, levels: usize) -> f32 {
        if levels <= 1 || self.kids.is_empty() {
            return self.leaf();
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
            detail: format!("{} · {}", a.name, a.status),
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

/// The counts under every agent on the dial.
pub fn summary(s: &State, x: &Session) -> String {
    let processes = s
        .host_of(x.pid)
        .map_or("—".to_string(), |h| h.members.len().to_string());
    if x.subagents.is_empty() {
        format!("{processes} PROC")
    } else {
        format!("{} SUB · {processes} PROC", x.subagents.len())
    }
}

/// One unlabelled branch of an agent that is not selected.
pub struct Twig {
    pub agent: bool,
    pub busy: bool,
    pub kids: usize,
    /// Dot radius, from memory.
    pub size: f32,
    /// Length, from 0 to 1.
    pub reach: f32,
}

pub fn twigs(s: &State, x: &Session) -> Vec<Twig> {
    let tools = s.host_of(x.pid).map(processes).unwrap_or_default();
    let working = subagents(x).into_iter().filter(|a| a.working).take(4);
    working
        .chain(tools.into_iter().take(9))
        .enumerate()
        .map(|(i, n)| Twig {
            agent: n.agent,
            busy: n.busy(),
            kids: n.kids.len(),
            size: dot_size(n.rss) * 0.55,
            // Alternate lengths so neighbouring tips stay apart.
            reach: if i % 2 == 0 { 1.0 } else { 0.6 },
        })
        .collect()
}

/// A dot's radius grows with the logarithm of memory: 8 MiB is small, 1 GiB is large.
fn dot_size(rss: u64) -> f32 {
    let mib = (rss >> 20).max(1) as f32;
    (1.4 + mib.log2() * 0.42).clamp(2.2, 6.0)
}

/// Where the selected agent's branches may grow.
pub struct Ground {
    /// The agent's node now, its bearing, and the radius branches leave it at.
    pub root: [f32; 2],
    pub angle: f32,
    pub edge: f32,
    /// Where the branches start once the dial has turned, and the space from there.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

struct Branch {
    node: Node,
    /// Its path of names, which outlives changes of order.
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
    parent: Option<usize>,
    top: &mut f32,
    out: &mut Vec<Branch>,
) {
    for mut node in nodes {
        let depth = parent.map_or(0, |p| out[p].depth + 1);
        let leaf = node.leaf();
        let height = node.height(levels);
        let start = *top;
        let busy = node.busy();
        let kids = if levels > 1 {
            std::mem::take(&mut node.kids)
        } else {
            vec![]
        };
        let me = out.len();
        let key = path(parent.map_or("", |p| &out[p].key), &node);
        out.push(Branch {
            node,
            key,
            busy,
            depth,
            parent,
            opens: !kids.is_empty(),
            at: [0.0, *top + leaf * 0.5],
        });
        if kids.is_empty() {
            *top += leaf;
            continue;
        }
        let inner: f32 = kids.iter().map(|k| k.height(levels - 1)).sum();
        *top += height - inner;
        lay(kids, levels - 1, Some(me), top, out);
        *top = start + height;
        let mut own = out.iter().filter(|b| b.parent == Some(me)).map(|b| b.at[1]);
        let first = own.next().unwrap_or(0.0);
        let last = own.next_back().unwrap_or(first);
        out[me].at[1] = (first + last) * 0.5;
    }
}

fn path(parent: &str, node: &Node) -> String {
    let kind = if node.agent { "@" } else { "" };
    format!("{parent}/{kind}{}", node.name)
}

/// The path of everything the agent has spawned, in drawing order.
pub fn paths(s: &State, x: &Session) -> Vec<String> {
    fn walk(nodes: &[Node], parent: &str, out: &mut Vec<String>) {
        for n in nodes {
            let key = path(parent, n);
            walk(&n.kids, &key, out);
            out.push(key);
        }
    }
    let mut out = Vec::new();
    walk(&subagents(x), "", &mut out);
    if let Some(host) = s.host_of(x.pid) {
        walk(&processes(host), "", &mut out);
    }
    out
}

/// Keeps as many nodes as fit in `room` points and says how many it left out.
fn trim(nodes: &mut Vec<Node>, levels: usize, room: f32) {
    let total: f32 = nodes.iter().map(|n| n.height(levels)).sum();
    if nodes.is_empty() || total <= room {
        return;
    }
    let mut used = nodes[0].leaf();
    let keep = nodes
        .iter()
        .take_while(|n| {
            used += n.height(levels);
            used <= room
        })
        .count();
    let hidden = nodes.split_off(keep);
    nodes.push(Node {
        name: format!("+{} more", hidden.len()),
        agent: hidden[0].agent,
        working: hidden.iter().any(Node::busy),
        rest: true,
        copies: 1,
        ..Default::default()
    });
}

fn curve(a: [f32; 2], c: [f32; 2], d: [f32; 2], b: [f32; 2]) -> Vec<[f32; 2]> {
    (0..=22)
        .map(|i| {
            let t = i as f32 / 22.0;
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

/// Places every visible branch in the ground, and returns the distance between generations.
fn place(mut agents: Vec<Node>, mut tools: Vec<Node>, g: &Ground) -> (Vec<Branch>, f32) {
    let (first, step) = if g.width >= 700.0 {
        (170.0, 165.0)
    } else if g.width >= 480.0 {
        (150.0, 135.0)
    } else {
        (84.0, 100.0)
    };
    let room = g.height - 16.0;
    // Show as many generations as fit across and down, at least one.
    let mut levels = (1 + ((g.width - first - 150.0) / step).max(0.0) as usize).min(4);
    let gap = if agents.is_empty() || tools.is_empty() {
        0.0
    } else {
        GAP
    };
    trim(&mut agents, 1, if gap > 0.0 { room * 0.42 } else { room });
    let above = agents.len() as f32 * AGENT_LEAF + gap;
    let tall = |nodes: &[Node], levels: usize| nodes.iter().map(|n| n.height(levels)).sum::<f32>();
    while levels > 1 && above + tall(&tools, levels) > room {
        levels -= 1;
    }
    trim(&mut tools, levels, room - above);
    let height = above + tall(&tools, levels);
    let mut top = g.y - height * 0.5;
    let mut all = Vec::new();
    lay(agents, 1, None, &mut top, &mut all);
    top += gap;
    lay(tools, levels, None, &mut top, &mut all);
    // The crown is rounded: outer branches are shorter than those straight ahead.
    let open = (room * 0.92 / height.max(1.0)).clamp(1.0, 1.7);
    let half = (height * open * 0.5).max(120.0) * 1.04;
    for b in &mut all {
        b.at[1] = g.y + (b.at[1] - g.y) * open;
        let bow = (1.0 - ((b.at[1] - g.y) / half).powi(2)).max(0.0).sqrt();
        b.at[0] = g.x + first * (0.6 + 0.4 * bow) + b.depth as f32 * step;
    }
    (all, step)
}

/// A drawn branch: its path, how much of it has grown, and what it carries.
struct Wire {
    path: Vec<[f32; 2]>,
    grown: f32,
    busy: bool,
    agent: bool,
    depth: usize,
}

/// Glides branches from where they were last drawn when processes start or end.
fn settle(s: &State, x: &Session, all: &mut [Branch]) {
    let t = s.stirred();
    let mut drawn = s.drawn.borrow_mut();
    if t < 1.0 && drawn.0 == x.id {
        let t = (t / 0.6).min(1.0);
        let t = t * t * (3.0 - 2.0 * t);
        for b in all {
            if let Some(from) = drawn.1.get(&b.key) {
                b.at = [0, 1].map(|k| from[k] + (b.at[k] - from[k]) * t);
            }
        }
    } else {
        drawn.0.clone_from(&x.id);
        drawn.1 = all.iter().map(|b| (b.key.clone(), b.at)).collect();
    }
}

/// The selected agent's branches: wires, moving light, then a press target and label per node.
pub fn branches(s: &State, x: &Session, g: Ground, grown: f32) -> Vec<El> {
    let tools = s.host_of(x.pid).map(processes).unwrap_or_default();
    let (mut all, step) = place(subagents(x), tools, &g);
    settle(s, x, &mut all);
    if all.is_empty() {
        s.flowing.set(false);
        return vec![
            text("NOTHING SPAWNED YET")
                .font(micro(9.0))
                .color(muted())
                .absolute(g.x + 16.0, g.y - 6.0)
                .opacity(grown),
        ];
    }
    // Growth runs outward by generation, and down the crown within one.
    let count = all.len() as f32;
    let growth: Vec<f32> = all
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let delay = (0.13 * b.depth as f32 + 0.2 * i as f32 / count).min(0.6);
            let t = ((grown - delay) / 0.4).clamp(0.0, 1.0);
            // A new process sprouts on its own, once the others have made room.
            let own = if s.sprouts.contains(&b.key) {
                ((s.stirred() - 0.3) / 0.7).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let t = t.min(own);
            t * t * (3.0 - 2.0 * t)
        })
        .collect();
    let (sin, cos) = g.angle.sin_cos();
    let leave = |r: f32| [g.root[0] + r * cos, g.root[1] + r * sin];
    let wires: Vec<Wire> = all
        .iter()
        .zip(&growth)
        .map(|(b, &grown)| {
            let path = match b.parent {
                None => {
                    let mid = (b.at[0] - g.x) * 0.55;
                    let near = [b.at[0] - mid, b.at[1]];
                    curve(leave(g.edge), leave(g.edge + mid), near, b.at)
                }
                Some(p) => {
                    let from = all[p].at;
                    let mid = (b.at[0] - from[0]) * 0.5;
                    let near = [b.at[0] - mid, b.at[1]];
                    curve(from, [from[0] + mid, from[1]], near, b.at)
                }
            };
            Wire {
                path,
                grown,
                busy: b.busy,
                agent: b.node.agent,
                depth: b.depth,
            }
        })
        .collect();
    let flows: Vec<_> = wires
        .iter()
        .filter(|w| w.busy && w.grown >= 1.0)
        .map(|w| (w.path.clone(), w.depth))
        .collect();
    s.flowing.set(!flows.is_empty());

    let mut parts = Vec::with_capacity(all.len() * 2 + 2);
    let mut dots = Vec::with_capacity(all.len());
    for (b, &t) in all.iter().zip(&growth) {
        let size = dot_size(b.node.rss);
        if b.busy {
            let light = Color {
                a: 0.75 * t,
                ..glow()
            };
            parts.push(super::orbit::bloom(
                b.at[0],
                b.at[1],
                size * 4.0 + 8.0,
                light,
            ));
        }
        if !b.node.rest {
            dots.push((b.at, size, b.busy, b.node.agent, t));
        }
    }
    parts.push(
        canvas_with(move |_, _| {
            let mut s = Shape::new();
            for w in wires.iter().filter(|w| w.grown > 0.0) {
                let end = (w.grown * (w.path.len() - 1) as f32) as usize;
                let mut path = w.path[..=end].to_vec();
                path.push(along(&w.path, w.grown));
                let tint = if w.busy {
                    Color::srgba(0xffc658d8)
                } else if w.agent {
                    Color::srgba(0xffb24870)
                } else {
                    Color::srgba(0xe8ba7b60)
                };
                let width = if w.busy { 1.5 } else { 1.0 };
                s = s.stroke(path, width - 0.12 * w.depth as f32, tint);
            }
            for ([x, y], size, busy, agent, t) in &dots {
                let k = (t - 0.6) / 0.4;
                if k <= 0.0 {
                    continue;
                }
                let tint = if *busy { cream() } else { tan() };
                if *agent {
                    let rim = if *busy { glow() } else { tan() };
                    s = s.fill(circle(*x, *y, 5.2 * k, 24), Color::srgb(0x2a1a10));
                    s = s.stroke(ring(*x, *y, 5.2 * k, 28), 1.4, rim);
                    s = s.fill(circle(*x, *y, 2.0 * k, 14), tint);
                } else {
                    s = s.fill(circle(*x, *y, size * k, 22), tint);
                }
            }
            s
        })
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .a11y_hidden(),
    );
    if !flows.is_empty() {
        let phase = s.flow.clone();
        parts.push(
            canvas_with_live(&s.flow_rev, move |_, _, mut s| {
                let now = phase.get();
                for (path, depth) in &flows {
                    // Each generation follows its parent, so light runs outward.
                    let t = (now - *depth as f32 * 0.5).rem_euclid(1.0);
                    for t in [t, (t + 0.5).fract()] {
                        let fade = (t * std::f32::consts::PI).sin();
                        let tint = |a: f32| Color {
                            a: a * fade,
                            ..cream()
                        };
                        let [x, y] = along(path, t);
                        let tail = along(path, t - 0.07);
                        s = s.line(tail, [x, y], 2.0, LineCap::Round, tint(0.55));
                        s = s.fill(circle(x, y, 2.1, 12), tint(1.0));
                    }
                }
                s
            })
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .a11y_hidden(),
        );
    }
    let edge = g.x + g.width;
    for (i, (b, &t)) in all.iter().zip(&growth).enumerate() {
        parts.push(label(s, x, i, b, edge, step).opacity(((t - 0.5) * 2.0).max(0.0)));
    }
    parts
}

/// A node's name and figures, which open what it stands for.
fn label(s: &State, x: &Session, i: usize, b: &Branch, edge: f32, step: f32) -> El {
    let n = &b.node;
    let name = if n.copies > 1 {
        format!("{} ×{}", n.name, n.copies)
    } else {
        n.name.clone()
    };
    let hot = n.cpu >= 1.0 || n.agent && n.working;
    let figure = if n.agent || n.rest {
        n.detail.clone()
    } else if s.frame.cpu.is_some() && n.cpu >= 0.05 {
        format!("{:.1}%  {}", n.cpu, memory(n.rss))
    } else {
        memory(n.rss)
    };
    let size = if n.agent { 5.2 } else { dot_size(n.rss) };
    let left = b.at[0] + if b.opens { 1.0 } else { size + 6.0 };
    let wide = if b.opens {
        step - 12.0
    } else {
        (edge - left).max(60.0)
    };
    let title = text(name.clone())
        .font(sans(11.5, if hot { 500.0 } else { 400.0 }))
        .color(if n.rest { muted() } else { ink() })
        .truncate();
    let small =
        text(figure.clone())
            .font(mono_font(9.0))
            .color(if hot { glow() } else { subtle() });
    // Under a tight parent label the name wins; the tooltip still has the figures.
    let beside = figure.chars().count() as f32 * 5.6 + 9.0;
    let fits = !b.opens || n.name.chars().count() as f32 * 6.2 + beside <= wide;
    let words = if n.agent {
        col()
            .child(title.max_w(wide))
            .child(small.truncate().max_w(wide).hidden(n.rest))
    } else {
        row()
            .gap(7.0)
            .items_center()
            .child(title.max_w(if fits { wide - beside } else { wide }))
            .child(small.hidden(!fits))
    };
    let h = if n.agent && !n.rest { 28.0 } else { 16.0 };
    let y = if b.opens {
        b.at[1] - h - 2.0
    } else {
        b.at[1] - h * 0.5
    };
    let session = n.session.clone();
    let hint = if session.is_some() {
        "Open this subagent"
    } else {
        "Open full tree"
    };
    el().key(format!("branch-{}-{}-{i}", x.id, b.key))
        .role("button")
        .label(format!("{name}, {figure}. {hint}"))
        .help(format!("{name}\n{figure}\n{hint}"))
        .focusable(true)
        .cursor(Cursor::Pointer)
        .absolute(left, y)
        .size(wide, h)
        .radius(4.0)
        .hover_fill(hover_bg())
        .child(words)
        .on_press(move |s: &mut State| match &session {
            Some(id) => s.select(id.clone()),
            None => {
                s.inspect = true;
                s.detail = Detail::Tree;
            }
        })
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
        let many = |agent: bool, n: usize| -> Vec<Node> {
            (0..n)
                .map(|i| Node {
                    name: i.to_string(),
                    agent,
                    kids: if agent { vec![] } else { processes(&host()) },
                    ..Default::default()
                })
                .collect()
        };
        for (width, height) in [(330.0, 420.0), (600.0, 640.0), (680.0, 1200.0)] {
            for (a, p) in [(0, 0), (0, 1), (3, 0), (2, 5), (40, 60)] {
                let g = Ground {
                    root: [0.0, height * 0.5],
                    angle: 0.0,
                    edge: 0.0,
                    x: 0.0,
                    y: height * 0.5,
                    width,
                    height,
                };
                let (all, _) = place(many(true, a), many(false, p), &g);
                assert_eq!(all.is_empty(), a + p == 0);
                for b in &all {
                    assert!(b.at[1] > 0.0 && b.at[1] < height, "{:?}", b.at);
                    assert!(b.at[0] > 0.0 && b.at[0] + 100.0 < width, "{:?}", b.at);
                }
            }
        }
    }
}
