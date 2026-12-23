//! What agents have spawned, drawn like a skill tree: icons on branches, with words on hover.

use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};

use rune::{Color, Cursor, El, LineCap, Shape, canvas_with, canvas_with_live, el, text};

use super::{Detail, State, theme::*};
use crate::sampler::{Frame, Host, Member, Session, is_launcher};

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
    /// How many subagents before it have the same name.
    nth: usize,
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
    fn count(&self) -> usize {
        1 + self.kids.iter().map(Node::count).sum::<usize>()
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
    for i in 1..all.len() {
        all[i].nth = all[..i].iter().filter(|n| n.name == all[i].name).count();
    }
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

fn path(parent: &str, node: &Node) -> String {
    let kind = if node.agent { "@" } else { "" };
    let nth = match node.nth {
        0 => String::new(),
        n => format!("#{n}"),
    };
    format!("{parent}/{kind}{}{nth}", node.name)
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

/// The wedge of the window that one agent's tree may fill.
#[derive(Clone, Copy, Debug)]
pub struct Ground {
    /// The dial's centre, and the size of the window around it.
    pub center: [f32; 2],
    pub size: [f32; 2],
    /// The direction the tree grows in, and the clear angle on each side of it.
    pub bearing: f32,
    pub half: f32,
    /// Distance from the centre to the first ring of branches.
    pub first: f32,
}

// Distances at scale 1.
/// Between neighbours on a ring.
const STEP: f32 = 42.0;
/// Between rings.
const TIER: f32 = 43.0;
/// Radius of a node.
const NODE: f32 = 13.0;
/// Trees grow to fill a roomy window, and shrink before they leave anything out.
const SCALES: [f32; 7] = [1.35, 1.25, 1.1, 1.0, 0.9, 0.8, 0.7];

pub fn polar(center: [f32; 2], [angle, radius]: [f32; 2]) -> [f32; 2] {
    [
        center[0] + radius * angle.cos(),
        center[1] + radius * angle.sin(),
    ]
}

/// A place in a tree: the ring, counted from the first, and signed steps along it from the spine.
type Cell = [i32; 2];

impl Ground {
    /// A ring's distance from the centre. Larger nodes start further out, clear of the agent.
    fn radius(&self, ring: i32, k: f32) -> f32 {
        self.first + (ring as f32 * k + (k - 1.0).max(0.0)) * TIER
    }
    /// Bearing and distance from the centre.
    fn at(&self, [ring, step]: Cell, k: f32) -> [f32; 2] {
        let radius = self.radius(ring, k);
        [self.bearing + step as f32 * STEP * k / radius, radius]
    }
    fn holds(&self, cell: Cell, k: f32) -> bool {
        let at = self.at(cell, k);
        let edge = NODE * k + 4.0;
        let p = polar(self.center, at);
        (at[0] - self.bearing).abs() + (NODE * k + 5.0) / at[1] <= self.half
            && (0..2).all(|i| p[i] >= edge && p[i] <= self.size[i] - edge)
    }
}

/// Divides the circle between agents by the room each needs: a bearing and half its wedge. A wedge
/// towards a far edge of the window has more room, so it can be narrower, but none is narrower
/// than an agent and its name.
pub fn wedges([w, h]: [f32; 2], inner: f32, needs: &[f32]) -> Vec<[f32; 2]> {
    const PARTS: usize = 720;
    let step = TAU / PARTS as f32;
    let room: Vec<f32> = (0..PARTS)
        .map(|i| {
            let (sin, cos) = (i as f32 * step).sin_cos();
            let reach = (w * 0.5 / cos.abs().max(1e-3)).min(h * 0.5 / sin.abs().max(1e-3));
            (reach * reach - inner * inner).max(0.0)
        })
        .collect();
    let mean = room.iter().sum::<f32>() / PARTS as f32;
    let room: Vec<f32> = room
        .iter()
        .map(|r| (r / mean.max(1.0)).min(1.8) + 0.8)
        .collect();
    let divide = |start: usize, needs: &[f32]| -> Vec<[f32; 2]> {
        let each = room.iter().sum::<f32>() / needs.iter().sum::<f32>().max(1.0);
        let (mut i, mut spent, mut due) = (0, 0.0, 0.0);
        needs
            .iter()
            .map(|need| {
                let from = i;
                due += need * each;
                while i < PARTS && spent < due - 0.01 {
                    spent += room[(start + i) % PARTS];
                    i += 1;
                }
                let half = (i - from) as f32 * step * 0.5;
                [(start + from) as f32 * step + half, half]
            })
            .collect()
    };
    // Turn until the first agent faces right.
    let least = (TAU / needs.len().max(1) as f32 * 0.85).min(0.55) * 0.5;
    let mut needs = needs.to_vec();
    let mut start = 0;
    for _ in 0..12 {
        let parts = divide(start, &needs);
        let Some([_, half]) = parts.first() else {
            break;
        };
        start = PARTS - (half / step) as usize;
        for (need, [_, half]) in needs.iter_mut().zip(&parts) {
            if *half < least {
                *need *= least / half.max(0.02);
            }
        }
    }
    divide(start, &needs)
        .into_iter()
        .map(|[at, half]| [at - TAU, half.min(0.9)])
        .collect()
}

/// How much room an agent's tree needs, relative to others. It grows in steps, so that a command
/// that comes and goes does not move every other tree.
pub fn need(nodes: &[Node]) -> f32 {
    let count = nodes.iter().map(Node::count).sum::<usize>().min(40);
    5.0 + (count + 2).next_multiple_of(8) as f32
}

struct Branch<'a> {
    node: &'a Node,
    /// Its session and path of names, which outlive changes of order.
    key: String,
    parent: Option<usize>,
    cell: Cell,
}

/// One agent's tree. A spine runs outward, and arcs carry branches from it along each ring.
struct Plan<'a> {
    ground: Ground,
    scale: f32,
    all: Vec<Branch<'a>>,
    /// What did not fit.
    hidden: Vec<&'a Node>,
    /// The ring on which `hidden` is counted, at the end of the spine.
    last: i32,
}

impl<'a> Plan<'a> {
    fn free(&self, cell: Cell) -> bool {
        self.ground.holds(cell, self.scale) && !self.all.iter().any(|b| b.cell == cell)
    }
    /// Whether an arc from the spine may run past or end at this cell.
    fn open(&self, [ring, step]: Cell) -> bool {
        !self.all.iter().any(|b| {
            b.parent.is_some()
                && b.cell[0] == ring
                && b.cell[1].signum() == step.signum()
                && b.cell[1].abs() <= step.abs()
        })
    }
    /// Whether an arc already runs past this cell.
    fn passed(&self, [ring, step]: Cell) -> bool {
        self.all.iter().any(|b| {
            b.parent.is_none()
                && b.cell[0] == ring
                && b.cell[1].signum() == step.signum()
                && b.cell[1].abs() > step.abs()
        })
    }
    fn add(&mut self, node: &'a Node, key: String, parent: Option<usize>, cell: Cell) {
        let me = self.all.len();
        self.all.push(Branch {
            node,
            key,
            parent,
            cell,
        });
        let [ring, step] = cell;
        let out = step.signum();
        for kid in &node.kids {
            // Subprocesses continue outward, past the ends of the arcs.
            let spots = [
                [ring + 1, step],
                [ring + 1, step + out],
                [ring, step + out],
                [ring + 1, step + 2 * out],
            ];
            match spots
                .into_iter()
                .find(|c| self.free(*c) && !self.passed(*c))
            {
                Some(cell) => {
                    let key = path(&self.all[me].key, kid);
                    self.add(kid, key, Some(me), cell);
                }
                None => self.hidden.push(kid),
            }
        }
    }
    fn lay(
        id: &str,
        nodes: &'a [Node],
        ground: Ground,
        scale: f32,
        widest: i32,
        split: bool,
    ) -> Plan<'a> {
        let mut last = 0;
        while ground.holds([last + 1, 0], scale) {
            last += 1;
        }
        let mut plan = Plan {
            ground,
            scale,
            all: Vec::new(),
            hidden: Vec::new(),
            last,
        };
        for node in nodes {
            let sides: &[i32] = match (split, node.agent) {
                (false, _) => &[-1, 1],
                (true, true) => &[-1],
                (true, false) => &[1],
            };
            let cell = (0..=last)
                .flat_map(|ring| (1..=widest).map(move |step| [ring, step]))
                .flat_map(|[ring, step]| sides.iter().map(move |side| [ring, step * side]))
                .find(|c| {
                    // An arc has no gaps.
                    let before = [c[0], c[1] - c[1].signum()];
                    plan.free(*c) && plan.open(*c) && (before[1] == 0 || !plan.free(before))
                });
            match cell {
                Some(cell) => plan.add(node, path(id, node), None, cell),
                None => plan.hidden.push(node),
            }
        }
        plan
    }
    /// The largest tree that shows everything, or else the one that shows most.
    fn new(id: &str, nodes: &'a [Node], ground: Ground) -> Plan<'a> {
        // Subagents and processes keep to their own sides of the spine where they can.
        let mixed = nodes.iter().any(|n| n.agent) && nodes.iter().any(|n| !n.agent);
        let mut best: Option<Plan> = None;
        for scale in SCALES {
            if !ground.holds([0, 0], scale) {
                continue;
            }
            // Branches start next to their agent rather than further out at a larger scale.
            if nodes.len() > 1 && scale > 0.8 && !ground.holds([0, 1], scale) {
                continue;
            }
            // A lone branch carries straight on.
            if let [only] = nodes {
                let mut plan = Plan::lay(id, &[], ground, scale, 0, false);
                plan.add(only, path(id, only), None, [0, 0]);
                if plan.hidden.is_empty() {
                    return plan;
                }
            }
            for widest in [2, 3, 12] {
                for split in [true, false] {
                    if split && !mixed {
                        continue;
                    }
                    let plan = Plan::lay(id, nodes, ground, scale, widest, split);
                    if plan.hidden.is_empty() {
                        return plan;
                    }
                    if best.as_ref().is_none_or(|b| plan.all.len() > b.all.len()) {
                        best = Some(plan);
                    }
                }
            }
        }
        best.unwrap_or_else(|| Plan::lay(id, nodes, ground, SCALES[SCALES.len() - 1], 12, false))
    }
    /// The last ring that the spine reaches.
    fn end(&self) -> i32 {
        if self.hidden.is_empty() {
            let roots = self.all.iter().filter(|b| b.parent.is_none());
            roots.map(|b| b.cell[0]).max().unwrap_or(0)
        } else {
            self.last
        }
    }
}

/// What a node does, which picks its icon.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Glyph {
    Spark,
    Lens,
    Globe,
    Tick,
    Shell,
    Gear,
    Plug,
    Pen,
    Fork,
    Cube,
}

fn glyph(n: &Node) -> Glyph {
    let kind = if n.agent { &n.detail } else { &n.name };
    let kind = kind.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| kind.contains(w));
    if has(&["review", "test", "verif", "lint", "check"]) {
        Glyph::Tick
    } else if has(&["explore", "search", "investig", "plan", "guide"]) {
        Glyph::Lens
    } else if has(&["web", "browser", "chrom", "fetch", "playwright"]) {
        Glyph::Globe
    } else if has(&[
        "illustrator",
        "photoshop",
        "blender",
        "effects",
        "figma",
        "comfy",
    ]) {
        Glyph::Pen
    } else if has(&["worker", "build", "cargo", "rustc", "make", "clang", "tsc"]) {
        Glyph::Gear
    } else if n.agent {
        Glyph::Spark
    } else if matches!(kind.as_str(), "sh" | "cmd" | "pwsh")
        || has(&["bash", "zsh", "fish", "powershell"])
    {
        Glyph::Shell
    } else if kind == "git" || kind == "gh" {
        Glyph::Fork
    } else if has(&["mcp", "server", "bridge", "agents"]) {
        Glyph::Plug
    } else {
        Glyph::Cube
    }
}

impl Glyph {
    /// Strokes within a unit circle.
    fn strokes(self) -> Vec<Vec<[f32; 2]>> {
        let dot = |x: f32, y: f32, r: f32| ring(x, y, r, 12);
        match self {
            Glyph::Spark => vec![
                vec![[0.0, -0.95], [0.0, 0.95]],
                vec![[-0.95, 0.0], [0.95, 0.0]],
                vec![[-0.45, -0.45], [0.45, 0.45]],
                vec![[-0.45, 0.45], [0.45, -0.45]],
            ],
            Glyph::Lens => vec![dot(-0.2, -0.2, 0.6), vec![[0.25, 0.25], [0.85, 0.85]]],
            Glyph::Globe => vec![
                ring(0.0, 0.0, 0.85, 20),
                ellipse(0.0, 0.0, 0.36, 0.85, 16),
                vec![[-0.85, 0.0], [0.85, 0.0]],
            ],
            Glyph::Tick => vec![vec![[-0.8, 0.05], [-0.22, 0.62], [0.85, -0.6]]],
            Glyph::Shell => vec![
                vec![[-0.75, -0.6], [-0.1, 0.0], [-0.75, 0.6]],
                vec![[0.1, 0.62], [0.85, 0.62]],
            ],
            Glyph::Gear => {
                let mut all = vec![dot(0.0, 0.0, 0.48)];
                for i in 0..6 {
                    let a = PI * i as f32 / 3.0;
                    let at = |r: f32| [r * a.cos(), r * a.sin()];
                    all.push(vec![at(0.55), at(0.95)]);
                }
                all
            }
            Glyph::Plug => vec![
                vec![[-0.35, -0.9], [-0.35, -0.3]],
                vec![[0.35, -0.9], [0.35, -0.3]],
                vec![
                    [-0.7, -0.3],
                    [0.7, -0.3],
                    [0.55, 0.3],
                    [0.0, 0.5],
                    [-0.55, 0.3],
                    [-0.7, -0.3],
                ],
                vec![[0.0, 0.5], [0.0, 0.95]],
            ],
            Glyph::Pen => vec![
                vec![
                    [-0.8, 0.8],
                    [-0.6, 0.15],
                    [0.45, -0.85],
                    [0.85, -0.45],
                    [-0.15, 0.6],
                    [-0.8, 0.8],
                ],
                vec![[0.15, -0.55], [0.55, -0.15]],
            ],
            Glyph::Fork => vec![
                dot(-0.45, -0.65, 0.22),
                dot(-0.45, 0.65, 0.22),
                dot(0.55, -0.3, 0.22),
                vec![[-0.45, -0.4], [-0.45, 0.4]],
                vec![[0.55, -0.08], [0.3, 0.2], [-0.45, 0.3]],
            ],
            Glyph::Cube => vec![
                vec![
                    [0.0, -0.9],
                    [0.78, -0.45],
                    [0.78, 0.45],
                    [0.0, 0.9],
                    [-0.78, 0.45],
                    [-0.78, -0.45],
                    [0.0, -0.9],
                ],
                vec![[-0.78, -0.45], [0.0, 0.0], [0.78, -0.45]],
                vec![[0.0, 0.0], [0.0, 0.9]],
            ],
        }
    }
}

/// A subagent's outline.
fn hexagon([x, y]: [f32; 2], r: f32) -> Vec<[f32; 2]> {
    (0..=6)
        .map(|i| {
            let a = PI * (i as f32 / 3.0 + 1.0 / 6.0);
            [x + r * a.cos(), y + r * a.sin()]
        })
        .collect()
}

/// A straight wire, cut into even steps.
fn line(a: [f32; 2], b: [f32; 2]) -> Vec<[f32; 2]> {
    const STEPS: usize = 12;
    (0..=STEPS)
        .map(|i| {
            let f = i as f32 / STEPS as f32;
            [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
        })
        .collect()
}

/// The part of a ring between two bearings.
fn bow(center: [f32; 2], radius: f32, from: f32, to: f32) -> Vec<[f32; 2]> {
    const STEPS: usize = 12;
    (0..=STEPS)
        .map(|i| {
            let angle = from + (to - from) * i as f32 / STEPS as f32;
            polar(center, [angle, radius])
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
    /// Where it lies on the way out from the dial's centre, for light that moves along it.
    order: f32,
}

/// A medallion on a branch.
struct Medal {
    at: [f32; 2],
    r: f32,
    light: Light,
    agent: bool,
    /// None for the count of what does not fit.
    glyph: Option<Glyph>,
    grown: f32,
}

/// Where one agent sits, and what its wedge holds.
pub struct Seat<'a> {
    pub session: &'a Session,
    /// The dial's centre as drawn, which may still be moving.
    pub center: [f32; 2],
    /// Bearing and distance from that centre, as drawn.
    pub place: [f32; 2],
    pub node: [f32; 2],
    /// Distance from the node's centre at which its spine starts.
    pub edge: f32,
    pub ground: Ground,
    pub working: bool,
}

/// Every agent's branches, gathered so that one canvas draws them all.
#[derive(Default)]
pub struct Crown {
    wires: Vec<Wire>,
    medals: Vec<Medal>,
    glows: Vec<El>,
    /// What can be hovered and pressed.
    spots: Vec<El>,
    /// Nodes that send out rings while they work.
    pings: Vec<([f32; 2], f32)>,
}

impl Crown {
    fn wire(&mut self, path: Vec<[f32; 2]>, grown: f32, light: Light, order: f32) {
        self.wires.push(Wire {
            path,
            grown,
            light,
            order,
        });
    }

    /// Adds the wire from the dial's centre to an agent, starting `inner` from the centre.
    pub fn spoke(&mut self, seat: &Seat, inner: f32) {
        let [angle, radius] = seat.place;
        let from = polar(seat.center, [angle, inner]);
        let to = polar(seat.center, [angle, radius - seat.edge]);
        let light = if seat.working {
            self.pings.push((seat.node, seat.edge * 1.5));
            Light::Lit
        } else {
            Light::Dim
        };
        self.wire(line(from, to), 1.0, light, 0.0);
    }

    /// Adds one agent's spine and branches.
    pub fn grow(&mut self, s: &State, seat: &Seat, motion: &mut Motion) {
        let x = seat.session;
        let Some(nodes) = s.trees.get(&x.id).filter(|n| !n.is_empty()) else {
            return;
        };
        let base = if seat.working {
            Light::Warm
        } else {
            Light::Dim
        };
        let tone = |busy: bool| if busy { Light::Lit } else { base };
        let plan = Plan::new(&x.id, nodes, seat.ground);
        let c = seat.center;
        let k = motion.glide(&format!("{}#", x.id), [plan.scale, 0.0])[0];
        let bearing = seat.place[0];
        let first = motion.glide(&format!("{}#first", x.id), [seat.ground.first, 0.0])[0];
        let drawn = Ground {
            first,
            ..seat.ground
        };
        let ring = |i: i32| drawn.radius(i, k);
        let stirred = s.stirred();
        let grow = |key: &str, ring: i32| {
            // Growth runs outward ring by ring.
            if s.sprouts.contains(key) {
                let delay = 0.1 + 0.45 * ring as f32 / (plan.last + 1) as f32;
                let t = ((stirred - delay) / 0.4).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            } else {
                1.0
            }
        };
        let hot = plan.hidden.iter().any(|n| n.busy());
        let places: Vec<[f32; 2]> = plan
            .all
            .iter()
            .map(|b| motion.glide(&b.key, seat.ground.at(b.cell, plan.scale)))
            .collect();
        // The spine is lit as far as the last ring with work on it.
        let mut from = seat.place[1] + seat.edge;
        for i in 0..=plan.end() {
            let busy = hot
                || plan
                    .all
                    .iter()
                    .any(|b| b.parent.is_none() && b.cell[0] >= i && b.node.busy());
            let to = ring(i);
            let path = line(polar(c, [bearing, from]), polar(c, [bearing, to]));
            self.wire(path, 1.0, tone(busy), 1.0 + i as f32);
            from = to;
        }
        for (i, b) in plan.all.iter().enumerate() {
            let place = places[i];
            let at = polar(c, place);
            let grown = grow(&b.key, b.cell[0]);
            let busy = b.node.busy();
            let order = 2.0 + b.cell[0] as f32;
            if let Some(p) = b.parent {
                self.wire(
                    line(polar(c, places[p]), at),
                    grown,
                    tone(busy),
                    order + 1.0,
                );
            } else {
                // Each arc is drawn node to node, and lit as far as the last one at work.
                let side = b.cell[1].signum();
                let on_arc = |o: &Branch| {
                    o.parent.is_none() && o.cell[0] == b.cell[0] && o.cell[1].signum() == side
                };
                let before = plan
                    .all
                    .iter()
                    .position(|o| on_arc(o) && o.cell[1] == b.cell[1] - side)
                    .map_or(bearing, |o| places[o][0]);
                let past = plan
                    .all
                    .iter()
                    .any(|o| on_arc(o) && o.cell[1].abs() >= b.cell[1].abs() && o.node.busy());
                self.wire(bow(c, place[1], before, place[0]), grown, tone(past), order);
            }
            let r = if b.node.agent { NODE } else { NODE - 2.0 } * k;
            if busy {
                self.glows.push(super::orbit::bloom(
                    at[0],
                    at[1],
                    r * 3.0,
                    Color {
                        a: 0.85 * grown,
                        ..glow()
                    },
                ));
                if grown >= 1.0 {
                    self.pings.push((at, r * 1.7));
                }
            }
            self.medals.push(Medal {
                at,
                r,
                light: tone(busy),
                agent: b.node.agent,
                glyph: Some(glyph(b.node)),
                grown,
            });
            let beneath = format!("{}/", b.key);
            let shown = plan.all.iter().filter(|o| o.key.starts_with(&beneath));
            let extra = (b.node.count() - 1).saturating_sub(shown.count());
            self.spots.push(spot(s, x, b, at, r, extra));
        }
        if !plan.hidden.is_empty() {
            let r = NODE * k;
            let at = polar(c, [bearing, ring(plan.end())]);
            self.medals.push(Medal {
                at,
                r,
                light: tone(hot),
                agent: false,
                glyph: None,
                grown: 1.0,
            });
            self.spots.push(more(x, &plan.hidden, at, r, hot));
        }
    }

    /// The gathered drawing: light behind, wires, moving light, medallions, then what can be pressed.
    pub fn finish(self, s: &State) -> Vec<El> {
        let Crown {
            wires,
            medals,
            glows,
            spots,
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
                s = s.stroke(path, if w.light == Light::Lit { 2.0 } else { 1.3 }, tint);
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
        parts.push(cover(canvas_with(move |_, _| {
            medals.iter().fold(Shape::new(), draw)
        })));
        parts.extend(spots);
        parts
    }
}

fn cover(canvas: El) -> El {
    canvas.absolute(0.0, 0.0).w_full().h_full().a11y_hidden()
}

/// Draws a medallion: bright when at work, plain when at rest.
fn draw(s: Shape, m: &Medal) -> Shape {
    let k = ((m.grown - 0.6) / 0.4).clamp(0.0, 1.0);
    if k <= 0.0 {
        return s;
    }
    let ([x, y], r) = (m.at, m.r * k);
    let (face, rim, ink) = match m.light {
        Light::Lit => (Color::srgb(0xf7bd52), cream(), Color::srgb(0x3a2006)),
        Light::Warm => (
            Color::srgb(0x3a2515),
            Color::srgba(0xf0bb6cd0),
            Color::srgb(0xf6d9a8),
        ),
        Light::Dim => (
            Color::srgb(0x211813),
            Color::srgba(0xc99c6470),
            Color::srgba(0xd9b98ba0),
        ),
    };
    let outline = |r: f32| {
        if m.agent {
            hexagon([x, y], r)
        } else {
            circle(x, y, r, 32)
        }
    };
    let mut s = s.fill(outline(r), face);
    let mut edge = outline(r);
    edge.push(edge[0]);
    s = s.stroke(edge, if m.light == Light::Lit { 1.6 } else { 1.1 }, rim);
    if let Some(glyph) = m.glyph {
        let size = r * 0.5;
        for line in glyph.strokes() {
            let line = line.iter().map(|p| [x + p[0] * size, y + p[1] * size]);
            s = s.stroke(line.collect::<Vec<_>>(), (r * 0.12).max(1.0), ink);
        }
    }
    s
}

fn button(key: String, at: [f32; 2], r: f32, words: String) -> El {
    let r = r + 2.0;
    el().key(key)
        .role("button")
        .label(words.replace('\n', ". "))
        .help(words)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .absolute(at[0] - r, at[1] - r)
        .size(r * 2.0, r * 2.0)
        .radius(r)
        .border(1.5, Color::TRANSPARENT)
        .hover_border(cream())
        .center()
}

/// The words behind a medallion, which opens what it stands for.
fn spot(s: &State, x: &Session, b: &Branch, at: [f32; 2], r: f32, extra: usize) -> El {
    let n = b.node;
    let mut words = n.name.clone();
    if n.copies > 1 {
        words += &format!(" ×{}", n.copies);
    }
    if n.agent {
        let status = if n.working { "Working" } else { "Not working" };
        words += &format!("\n{} · {status}", n.detail);
    } else if s.frame.cpu.is_some() {
        words += &format!("\n{:.1}% · {}", n.cpu, memory(n.rss));
    } else {
        words += &format!("\n{}", memory(n.rss));
    }
    if extra > 0 {
        words += &format!("\n{extra} more beneath it");
    }
    let target = n.session.clone();
    let owner = x.id.clone();
    button(format!("branch-{}", b.key), at, r, words).on_press(move |s: &mut State| match &target {
        Some(id) => s.select(id.clone()),
        None => open_tree(s, &owner),
    })
}

/// Stands for what does not fit.
fn more(x: &Session, hidden: &[&Node], at: [f32; 2], r: f32, hot: bool) -> El {
    const NAMED: usize = 12;
    let mut words: Vec<&str> = hidden.iter().take(NAMED).map(|n| n.name.as_str()).collect();
    if hidden.len() > NAMED {
        words.push("…");
    }
    let owner = x.id.clone();
    button(format!("more-{}", x.id), at, r, words.join("\n"))
        .child(
            text(format!("+{}", hidden.len()))
                .font(mono_font(r * 0.8))
                .color(if hot { Color::srgb(0x3a2006) } else { tan() }),
        )
        .on_press(move |s: &mut State| open_tree(s, &owner))
}

fn open_tree(s: &mut State, owner: &str) {
    s.select(owner.to_string());
    s.inspect = true;
    s.detail = Detail::Tree;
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
    fn trees_stay_in_their_wedge_and_apart() {
        for size in [[860.0, 420.0], [820.0, 700.0], [1600.0, 740.0]] {
            for counts in [vec![60], vec![3, 0], vec![30, 1, 12, 5, 20, 0, 9, 14]] {
                let forest: Vec<Vec<Node>> = counts
                    .iter()
                    .map(|&count| {
                        (0..count)
                            .map(|i| Node {
                                name: i.to_string(),
                                agent: i % 3 == 0,
                                kids: if i % 3 == 1 {
                                    processes(&host())
                                } else {
                                    vec![]
                                },
                                ..Default::default()
                            })
                            .collect()
                    })
                    .collect();
                let needs: Vec<f32> = forest.iter().map(|n| need(n)).collect();
                let parts = wedges(size, 110.0, &needs);
                assert!(parts.iter().map(|p| p[1] * 2.0).sum::<f32>() <= TAU + 0.05);
                let mut at: Vec<([f32; 2], f32)> = Vec::new();
                for (nodes, [bearing, half]) in forest.iter().zip(parts) {
                    let ground = Ground {
                        center: size.map(|v| v * 0.5),
                        size,
                        bearing,
                        half,
                        first: 160.0,
                    };
                    let plan = Plan::new("id", nodes, ground);
                    let shown = plan.all.len();
                    let hidden: usize = plan.hidden.iter().map(|n| n.count()).sum();
                    let total: usize = nodes.iter().map(Node::count).sum();
                    assert_eq!(shown + hidden, total);
                    let r = NODE * plan.scale;
                    at.extend(plan.all.iter().map(|b| {
                        let place = ground.at(b.cell, plan.scale);
                        (polar(ground.center, place), r)
                    }));
                }
                for (i, (a, r)) in at.iter().enumerate() {
                    assert!((0..2).all(|k| a[k] >= *r && a[k] + r <= size[k]), "{a:?}");
                    for (b, q) in &at[..i] {
                        let gap = (a[0] - b[0]).hypot(a[1] - b[1]);
                        assert!(gap > r + q, "{a:?} {b:?} in {size:?}");
                    }
                }
            }
        }
        assert!(wedges([800.0, 600.0], 100.0, &[]).is_empty());
    }

    #[test]
    fn subagents_with_one_name_keep_apart() {
        let agent = |status: &str| crate::sampler::Subagent {
            session: None,
            name: "Explore".into(),
            description: "Same".into(),
            status: status.into(),
        };
        let x = Session {
            subagents: vec![agent("Done"), agent("Working"), agent("Done")],
            ..Default::default()
        };
        let keys: HashSet<String> = subagents(&x).iter().map(|n| path("id", n)).collect();
        assert_eq!(keys.len(), 3);
    }

    #[test]
    fn icons_follow_what_a_node_does() {
        let of = |agent: bool, kind: &str| {
            glyph(&Node {
                name: kind.into(),
                detail: kind.into(),
                agent,
                ..Default::default()
            })
        };
        assert_eq!(of(true, "general-purpose"), Glyph::Spark);
        assert_eq!(of(true, "Explore"), Glyph::Lens);
        assert_eq!(of(true, "web-fetch"), Glyph::Globe);
        assert_eq!(of(false, "bash"), Glyph::Shell);
        assert_eq!(of(false, "blender-mcp"), Glyph::Pen);
        assert_eq!(of(false, "comfy-mcp"), Glyph::Pen);
        assert_eq!(of(false, "md-mcp"), Glyph::Plug);
        assert_eq!(of(false, "ffmpeg"), Glyph::Cube);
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
