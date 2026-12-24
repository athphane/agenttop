//! What agents have spawned: branches of icons that grow from the dial, one cluster per agent.

use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use rune::{Color, Cursor, El, Shape, canvas_with, canvas_with_live, el, text};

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
    fn total(&self) -> u64 {
        self.rss + self.kids.iter().map(Node::total).sum::<u64>()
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

// Distances at scale 1.
/// Between neighbours on a branch.
const STEP: f32 = 46.0;
/// Radius of a node.
const NODE: f32 = 11.0;
/// Nodes in one straight run before a branch must fork.
const RUN: usize = 4;
/// Idle processes drawn for each agent. Work and subagents may take more.
const IDLE: usize = 3;

type Point = [f32; 2];

fn dist(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn mix(a: Point, b: Point, t: f32) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn add_to(p: Point, dir: Point, len: f32) -> Point {
    [p[0] + dir[0] * len, p[1] + dir[1] * len]
}

/// The unit vector from `a` to `b`.
fn toward(a: Point, b: Point) -> Point {
    let d = dist(a, b).max(0.001);
    [(b[0] - a[0]) / d, (b[1] - a[1]) / d]
}

fn turned([x, y]: Point, angle: f32) -> Point {
    let (sin, cos) = angle.sin_cos();
    [x * cos - y * sin, x * sin + y * cos]
}

/// How far `p` is from the line between `a` and `b`.
fn apart(p: Point, a: Point, b: Point) -> f32 {
    let along = [b[0] - a[0], b[1] - a[1]];
    let len = (along[0] * along[0] + along[1] * along[1]).max(0.001);
    let t = ((p[0] - a[0]) * along[0] + (p[1] - a[1]) * along[1]) / len;
    dist(p, mix(a, b, t.clamp(0.0, 1.0)))
}

fn crosses(a: [Point; 2], b: [Point; 2]) -> bool {
    let side = |p: Point, q: Point, r: Point| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]) > 0.0
    };
    side(a[0], a[1], b[0]) != side(a[0], a[1], b[1])
        && side(b[0], b[1], a[0]) != side(b[0], b[1], a[1])
}

/// A number from 0 to 1 that is always the same for one key.
fn chance(key: &str, salt: u32) -> f32 {
    let mut h = 0x811c_9dc5_u32 ^ salt.wrapping_mul(0x9e37_79b9);
    for b in key.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    h ^= h >> 15;
    (h.wrapping_mul(0x2c1b_3c6d) >> 8) as f32 / (1 << 24) as f32
}

/// Where an agent stands.
#[derive(Clone, Debug)]
pub struct Hub {
    pub at: Point,
    /// Its bearing on the dial, and the half angle of its part of the rim.
    pub bearing: f32,
    pub half: f32,
    /// Where its line leaves the rim, and where that line bends.
    root: Point,
    bend: Point,
    /// The direction in which its branches grow.
    out: Point,
    /// Left, top, width and height of its name.
    pub name: [f32; 4],
}

/// A place on a branch.
#[derive(Clone, Debug)]
struct Twig {
    at: Point,
    /// Where the line that leads to it bends.
    bend: Point,
    /// The key of the node before it, or nothing for the agent.
    from: Option<String>,
    r: f32,
    /// Places in line since the last fork, and all places from the agent.
    run: usize,
    depth: usize,
    /// The order in which places were taken.
    turn: usize,
}

/// The layout around the dial. Nodes look for a free place next to the one before them, and then
/// keep it: a command that comes and goes moves nothing else.
#[derive(Default)]
pub struct Garden {
    size: [f32; 2],
    dial: f32,
    ids: Vec<String>,
    pub hubs: Vec<Hub>,
    twigs: Vec<HashMap<String, Twig>>,
    turns: usize,
    k: f32,
    /// How much longer lines are when there is room.
    reach: f32,
}

impl Garden {
    /// Where an agent stands, if it is on this page.
    pub fn place(&self, id: &str) -> Option<Point> {
        let i = self.ids.iter().position(|k| k == id)?;
        self.hubs.get(i).map(|h| h.at)
    }

    /// Sets out the agents again if the window or the list of agents has changed. `names` are the
    /// widths of their names.
    pub fn plan(&mut self, size: [f32; 2], dial: f32, ar: f32, ids: &[&str], names: &[f32]) {
        if self.size == size && self.dial == dial && self.ids.iter().eq(ids) {
            return;
        }
        let n = ids.len();
        let [w, h] = size;
        let c = [w * 0.5, h * 0.5];
        let k = (w / 1300.0).min(h / 660.0).clamp(0.72, 1.3);
        *self = Garden {
            size,
            dial,
            ids: ids.iter().map(|id| id.to_string()).collect(),
            hubs: Vec::with_capacity(n),
            twigs: vec![HashMap::new(); n],
            turns: 0,
            k,
            reach: (w * h / (n + 2) as f32 / 64000.0).sqrt().clamp(1.0, 1.4),
        };
        // Agents stand on an oval that follows the window's shape, near and far by turns.
        let near = dial + ar + 30.0 * k;
        let tall = (near + 8.0 * k).min(h * 0.5 - ar - 26.0);
        let wide = (tall + (w - h).max(0.0) * 0.12)
            .min(w * 0.5 - ar - 60.0)
            .max(near);
        for (i, id) in ids.iter().enumerate() {
            let even = -FRAC_PI_2 + TAU * (i as f32 + 0.5) / n.max(1) as f32;
            let a = even + (chance(id, 1) - 0.5) * 0.34 / (n as f32 / 4.0).max(1.0);
            let far = if i % 2 == 0 { 0.0 } else { 36.0 * k } + chance(id, 2) * 10.0 * k;
            let at = [
                c[0] + a.cos() * (wide + far),
                (c[1] + a.sin() * (tall + far * 0.6)).clamp(ar + 22.0, h - ar - 22.0),
            ];
            let out = toward(c, at);
            // The line leaves the rim straight and bends towards the agent.
            let lean = if chance(id, 3) < 0.5 { -0.11 } else { 0.11 };
            let from = turned(out, lean);
            let gap = (dist(c, at) - ar - dial).max(0.0);
            self.hubs.push(Hub {
                at,
                bearing: out[1].atan2(out[0]),
                half: PI / n.max(1) as f32,
                root: [c[0] + from[0] * (dial + 9.0), c[1] + from[1] * (dial + 9.0)],
                bend: [
                    c[0] + from[0] * (dial + 9.0 + gap * 0.78),
                    c[1] + from[1] * (dial + 9.0 + gap * 0.78),
                ],
                out,
                name: [0.0; 4],
            });
        }
        // Each part of the rim ends halfway to the neighbours'.
        let bearings: Vec<f32> = self.hubs.iter().map(|h| h.bearing).collect();
        for i in 0..n {
            if n > 1 {
                let gap = |a: f32, b: f32| (b - a).rem_euclid(TAU);
                let before = gap(bearings[(i + n - 1) % n], bearings[i]) * 0.5;
                let after = gap(bearings[i], bearings[(i + 1) % n]) * 0.5;
                self.hubs[i].half = (before + after) * 0.5;
                self.hubs[i].bearing += (after - before) * 0.5;
            }
        }
        // Names take the first free side.
        for i in 0..n {
            let ([x, y], out, wide) = (self.hubs[i].at, self.hubs[i].out, names[i]);
            let side = |right: bool| {
                let left = if right {
                    x + ar + 11.0
                } else {
                    x - ar - 11.0 - wide
                };
                [left, y - 7.0, wide, 14.0]
            };
            let level = |below: bool| {
                let top = if below { y + ar + 10.0 } else { y - ar - 24.0 };
                [x - wide * 0.5, top, wide, 14.0]
            };
            let mut sides = [
                side(out[0] >= 0.0),
                side(out[0] < 0.0),
                level(out[1] >= 0.0),
                level(out[1] < 0.0),
            ];
            if out[1].abs() < 0.75 {
                sides.rotate_left(2);
            }
            let free = |r: &[f32; 4]| {
                r[0] >= 2.0
                    && r[0] + r[2] <= w - 2.0
                    && r[1] >= 2.0
                    && r[1] + r[3] <= h - 2.0
                    && within(*r, c) > dial + 10.0
                    && self.hubs.iter().enumerate().all(|(j, o)| {
                        (j == i || within(*r, o.at) > ar + 9.0)
                            && clear(*r, o.root, o.bend)
                            && clear(*r, o.bend, o.at)
                            && (o.name[2] == 0.0
                                || (o.name[0] + o.name[2] + 6.0 < r[0])
                                || (r[0] + r[2] + 6.0 < o.name[0])
                                || (o.name[1] + 18.0 < r[1])
                                || (r[1] + 18.0 < o.name[1]))
                    })
            };
            self.hubs[i].name = *sides.iter().find(|r| free(r)).unwrap_or(&sides[0]);
        }
    }

    /// Gives every node of agent `i` a place, as far as there is room. `wanted` holds the key of
    /// each node, the key of the process that started it, and whether it is a subagent. Returns
    /// the keys that found none.
    fn settle(
        &mut self,
        i: usize,
        ar: f32,
        wanted: &[(String, Option<String>, bool)],
    ) -> Vec<String> {
        let keep: HashSet<&String> = wanted.iter().map(|w| &w.0).collect();
        self.twigs[i].retain(|key, _| keep.contains(key));
        // Nodes whose neighbour has gone look for a new place.
        loop {
            let gone: Vec<String> = self.twigs[i]
                .iter()
                .filter(|(_, t)| {
                    t.from
                        .as_ref()
                        .is_some_and(|f| !self.twigs[i].contains_key(f))
                })
                .map(|(key, _)| key.clone())
                .collect();
            if gone.is_empty() {
                break;
            }
            for key in gone {
                self.twigs[i].remove(&key);
            }
        }
        let mut left = Vec::new();
        let kind = |key: &String| wanted.iter().any(|w| &w.0 == key && w.2);
        for (key, parent, agent) in wanted {
            if self.twigs[i].contains_key(key) {
                continue;
            }
            let twigs = &self.twigs[i];
            let mut spots: Vec<Option<String>> = Vec::new();
            if let Some(parent) = parent {
                if !twigs.contains_key(parent) {
                    left.push(key.clone());
                    continue;
                }
                spots.push(Some(parent.clone()));
            } else {
                // A branch of its own for each kind first, then on from the ends of branches,
                // with a fork here and there.
                let arms = twigs.values().filter(|t| t.from.is_none()).count();
                let kids = |k: &String| {
                    let of = |t: &&Twig| t.from.as_ref() == Some(k);
                    twigs.values().filter(of).count()
                };
                let mut same: Vec<(&String, &Twig)> = twigs
                    .iter()
                    .filter(|(k, _)| kind(k) == *agent && !k.ends_with("#more"))
                    .collect();
                same.sort_by_key(|(_, t)| (t.depth, t.turn));
                let ends = same.iter().filter(|(k, t)| kids(k) == 0 && t.run < RUN);
                let forks = same.iter().filter(|(k, t)| kids(k) == 1 && t.depth < 2);
                if same.is_empty() || (arms < 3 && same.len() >= 3 && chance(key, 7) < 0.3) {
                    spots.push(None);
                }
                if chance(key, 7) > 0.6 {
                    spots.extend(forks.map(|(k, _)| Some(k.to_string())));
                    spots.extend(ends.map(|(k, _)| Some(k.to_string())));
                } else {
                    spots.extend(ends.map(|(k, _)| Some(k.to_string())));
                    spots.extend(forks.map(|(k, _)| Some(k.to_string())));
                }
                // Any place will do when nothing else is free.
                spots.push(None);
                let mut rest: Vec<(&String, &Twig)> = twigs.iter().collect();
                rest.sort_by_key(|(_, t)| t.turn);
                spots.extend(rest.into_iter().map(|(k, _)| Some(k.clone())));
            }
            match spots
                .into_iter()
                .find_map(|from| self.free(i, ar, key, from))
            {
                Some(twig) => {
                    self.turns += 1;
                    self.twigs[i].insert(key.clone(), twig);
                }
                None => left.push(key.clone()),
            }
        }
        left
    }

    /// The best free place next to `from`.
    fn free(&self, i: usize, ar: f32, key: &str, from: Option<String>) -> Option<Twig> {
        let hub = &self.hubs[i];
        let k = self.k;
        let before = from.as_ref().map(|f| &self.twigs[i][f]);
        let (p, ahead, depth, run, own) = match before {
            Some(t) => (t.at, toward(t.bend, t.at), t.depth + 1, t.run + 1, t.r),
            None => (hub.at, hub.out, 0, 1, ar),
        };
        let r = NODE * k * if depth == 0 { 1.1 } else { 0.88 };
        let forks = self.twigs[i].values().filter(|t| t.from == from).count();
        // Branches fan out from an agent, and sway from node to node.
        let sway = 0.1 + 0.5 * chance(key, 4);
        let sign = if chance(key, 5) < 0.5 { -1.0 } else { 1.0 };
        let want = match (&from, forks) {
            (None, 0) => sign * (0.72 + 0.35 * chance(key, 6)),
            (None, 1) => {
                let other = self.twigs[i].values().find(|t| t.from.is_none());
                let d = other.map_or([0.0; 2], |t| toward(hub.at, t.at));
                let cross = hub.out[0] * d[1] - hub.out[1] * d[0];
                -cross.signum() * (0.62 + 0.45 * chance(key, 6))
            }
            (None, _) => 0.0,
            _ => sign * sway * (1.0 + forks as f32),
        };
        let mut best: Option<(f32, Twig)> = None;
        // Lines run straight, at one of eight angles that the whole window shares, and turn by an
        // eighth just before they arrive.
        let eighth = PI / 4.0;
        let bends = if chance(key, 8) < 0.5 {
            [1.0, 0.0, -1.0]
        } else {
            [-1.0, 0.0, 1.0]
        };
        for stretch in [1.0, 1.25, 0.82, 0.68] {
            let len = STEP * k * self.reach * stretch + if from.is_none() { ar + 4.0 } else { 0.0 };
            let run_out = (len - own - r).max(4.0);
            for (e, (turn, bias)) in
                (0..8).flat_map(|e| bends.into_iter().zip([0.0, 0.12, 0.2]).map(move |b| (e, b)))
            {
                let first = turned([1.0, 0.0], e as f32 * eighth);
                let last = turned(first, turn * eighth);
                let bend = add_to(p, first, own + run_out * 0.77);
                let at = add_to(bend, last, run_out * 0.31 + r);
                let angle = |d: Point| {
                    (ahead[0] * d[1] - ahead[1] * d[0]).atan2(ahead[0] * d[0] + ahead[1] * d[1])
                };
                let dir = toward(p, at);
                let back = (1.0 - (dir[0] * hub.out[0] + dir[1] * hub.out[1])) * 0.55;
                // Lines pass through nodes without a kink where they can.
                let kink = if from.is_some() {
                    angle(first).abs() * 0.3
                } else {
                    0.0
                };
                let cost = (angle(dir) - want).abs()
                    + back
                    + kink
                    + bias
                    + (stretch - 1.0f32).abs() * 1.2
                    + self.trespass(i, at);
                if best.as_ref().is_some_and(|(least, _)| *least <= cost)
                    || !self.open(ar, p, bend, at, r)
                {
                    continue;
                }
                let twig = Twig {
                    at,
                    bend,
                    from: from.clone(),
                    r,
                    run: if forks == 0 { run } else { 1 },
                    depth,
                    turn: self.turns,
                };
                best = Some((cost, twig));
            }
        }
        best.map(|(_, twig)| twig)
    }

    /// How far a place intrudes on other agents.
    fn trespass(&self, i: usize, at: Point) -> f32 {
        let own = dist(at, self.hubs[i].at);
        let others = |j: &usize| *j != i;
        let hubs = (0..self.hubs.len()).filter(others);
        let closer = hubs
            .map(|j| (own + 30.0 - dist(at, self.hubs[j].at)).max(0.0) / 45.0)
            .sum::<f32>();
        let nodes = (0..self.hubs.len()).filter(others);
        let crowd = nodes
            .flat_map(|j| self.twigs[j].values())
            .map(|t| (62.0 * self.k - dist(at, t.at)).max(0.0) / 30.0)
            .sum::<f32>();
        closer.min(3.0) + crowd
    }

    /// Whether a node of radius `r` fits at `at`, with a line to it from `p`.
    fn open(&self, ar: f32, p: Point, bend: Point, at: Point, r: f32) -> bool {
        let [w, h] = self.size;
        let edge = r + 7.0;
        let inside = at[0] > edge && at[1] > edge && at[0] < w - edge && at[1] < h - edge;
        if !inside || dist(at, [w * 0.5, h * 0.5]) < self.dial + r + 16.0 {
            return false;
        }
        let near = |a: Point, b: Point| dist(a, b) < 0.1;
        let lines = [[p, bend], [bend, at]];
        // Discs, each with the reach of what is drawn around it.
        let hubs = self.hubs.iter().map(|h| (h.at, ar + 9.0));
        let twigs = || self.twigs.iter().flat_map(HashMap::values);
        let discs = hubs.chain(twigs().map(|t| (t.at, t.r)));
        for (o, or) in discs {
            if dist(o, at) < r + or + 6.0 {
                return false;
            }
            if !near(o, p) && lines.iter().any(|l| apart(o, l[0], l[1]) < or + 5.0) {
                return false;
            }
        }
        for hub in &self.hubs {
            if within(hub.name, at) < r + 5.0 || lines.iter().any(|l| !clear(hub.name, l[0], l[1]))
            {
                return false;
            }
            if !self.passes([hub.root, hub.bend, hub.at], p, &lines, at, r) {
                return false;
            }
        }
        for (t, start) in self.twigs.iter().zip(&self.hubs).flat_map(|(all, hub)| {
            all.values().map(move |t| {
                let from = t.from.as_ref().and_then(|f| all.get(f));
                (t, from.map_or(hub.at, |f| f.at))
            })
        }) {
            if !self.passes([start, t.bend, t.at], p, &lines, at, r) {
                return false;
            }
        }
        true
    }

    /// Whether a new line from `p` to a node at `at` keeps clear of a line that is there.
    fn passes(
        &self,
        old: [Point; 3],
        p: Point,
        lines: &[[Point; 2]; 2],
        at: Point,
        r: f32,
    ) -> bool {
        let near = |a: Point| dist(a, p) < 0.1;
        for part in [[old[0], old[1]], [old[1], old[2]]] {
            if apart(at, part[0], part[1]) < r + 5.0 {
                return false;
            }
            // Lines may share the node that both come from.
            if near(old[0]) || near(old[2]) {
                continue;
            }
            if lines.iter().any(|l| crosses(*l, part)) {
                return false;
            }
        }
        true
    }
}

/// How far a point is from a rectangle.
fn within([x, y, w, h]: [f32; 4], p: Point) -> f32 {
    let dx = (x - p[0]).max(p[0] - x - w).max(0.0);
    let dy = (y - p[1]).max(p[1] - y - h).max(0.0);
    dx.hypot(dy)
}

/// Whether the line between `a` and `b` stays off a rectangle.
fn clear(r: [f32; 4], a: Point, b: Point) -> bool {
    steps(12).all(|t| within(r, mix(a, b, t)) > 3.0)
}

/// Whether a node itself is at work.
fn own(n: &Node) -> bool {
    n.working || n.cpu >= 1.0
}

/// A line along `corners` with rounded turns, as evenly spaced points.
fn rounded(corners: &[Point], radius: f32) -> Vec<Point> {
    let mut path = vec![corners[0]];
    for w in corners.windows(3) {
        let (before, after) = (dist(w[0], w[1]), dist(w[1], w[2]));
        let r = radius.min(before * 0.95).min(after * 0.8);
        if r < 0.5 {
            continue;
        }
        let (a, b) = (mix(w[1], w[0], r / before), mix(w[1], w[2], r / after));
        path.extend(steps(10).map(|t| mix(mix(a, w[1], t), mix(w[1], b, t), t)));
    }
    path.push(corners[corners.len() - 1]);
    let total: f32 = path.windows(2).map(|w| dist(w[0], w[1])).sum();
    let count = ((total / 4.0) as usize).max(2);
    let mut out = Vec::with_capacity(count + 1);
    let (mut i, mut gone) = (0, 0.0);
    for t in steps(count) {
        let want = total * t;
        while i + 2 < path.len() && gone + dist(path[i], path[i + 1]) < want {
            gone += dist(path[i], path[i + 1]);
            i += 1;
        }
        let part = dist(path[i], path[i + 1]).max(0.001);
        out.push(mix(path[i], path[i + 1], ((want - gone) / part).min(1.0)));
    }
    out
}

/// Everything beneath an agent: each process, then its subprocesses.
fn flatten<'a>(nodes: &'a [Node], above: &str, via: &[&str], out: &mut Vec<Bead<'a>>) {
    for node in nodes {
        let key = path(above, node);
        out.push(Bead {
            node,
            key: key.clone(),
            parent: (!via.is_empty()).then(|| above.to_string()),
            via: via.iter().map(|name| format!("{name} › ")).collect(),
        });
        let via: Vec<&str> = via.iter().copied().chain([node.name.as_str()]).collect();
        flatten(&node.kids, &key, &via, out);
    }
}

struct Bead<'a> {
    node: &'a Node,
    /// Its session and path of names, which outlive changes of order.
    key: String,
    parent: Option<String>,
    /// The names of the processes above it.
    via: String,
}

/// Which nodes to draw for an agent with room for `most`: subagents and work with the processes
/// above it, then a few idle processes.
fn choose(beads: &[Bead], most: usize) -> Vec<bool> {
    let mut shown = vec![false; beads.len()];
    let find = |key: &String| beads.iter().position(|b| &b.key == key);
    let mut order: Vec<usize> = (0..beads.len()).collect();
    let rank = |b: &Bead| match b.node {
        n if n.agent && n.working => 0,
        n if own(n) => 1,
        n if n.agent => 2,
        _ => 3,
    };
    order.sort_by_key(|i| rank(&beads[*i]));
    let mut idle = 0;
    for i in order {
        let mut line = vec![i];
        while let Some(up) = beads[line[line.len() - 1]].parent.as_ref().and_then(find) {
            line.push(up);
        }
        line.retain(|i| !shown[*i]);
        let count = shown.iter().filter(|s| **s).count();
        if rank(&beads[i]) == 3 {
            if idle >= IDLE || line.is_empty() {
                continue;
            }
            idle += 1;
        }
        if count + line.len() <= most {
            line.into_iter().for_each(|i| shown[i] = true);
        }
    }
    shown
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

/// Even steps from 0 to 1.
fn steps(count: usize) -> impl Iterator<Item = f32> {
    (0..=count).map(move |i| i as f32 / count as f32)
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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

/// How brightly a line or node is drawn.
#[derive(Clone, Copy, PartialEq)]
enum Light {
    /// Belongs to an agent that is not working.
    Dim,
    /// Belongs to a working agent.
    Warm,
    /// Leads to work, or is at work.
    Lit,
}

struct Wire {
    path: Vec<[f32; 2]>,
    grown: f32,
    light: Light,
    /// Its place along the thread, so that light passes from one line to the next.
    order: f32,
    /// Whether small beads ride on it.
    beads: bool,
}

/// A node on the thread.
struct Disc {
    at: [f32; 2],
    r: f32,
    light: Light,
    /// Subagents are solid and processes are rings.
    solid: bool,
    /// Its icon. What stands for others shows their number instead.
    glyph: Option<Glyph>,
    grown: f32,
}

/// One agent as drawn.
pub struct Seat<'a> {
    pub session: &'a Session,
    pub index: usize,
    pub node: Point,
    pub r: f32,
    pub working: bool,
}

/// All that agents have spawned, gathered so that one canvas draws it.
#[derive(Default)]
pub struct Crown {
    wires: Vec<Wire>,
    discs: Vec<Disc>,
    glows: Vec<El>,
    /// What can be hovered and pressed.
    spots: Vec<El>,
    /// Nodes that send out rings while they work.
    pings: Vec<([f32; 2], f32)>,
}

impl Crown {
    /// Adds one agent: its line from the dial, and branches for what it has spawned.
    pub fn grow(&mut self, s: &State, garden: &mut Garden, seat: &Seat, motion: &mut Motion) {
        let (x, i, ar) = (seat.session, seat.index, seat.r);
        let base = if seat.working {
            Light::Warm
        } else {
            Light::Dim
        };
        let tone = |busy: bool| if busy { Light::Lit } else { base };
        let mut beads = Vec::new();
        if let Some(nodes) = s.trees.get(&x.id) {
            flatten(nodes, &x.id, &[], &mut beads);
        }
        // What the window has room for, shared between the agents.
        let area = garden.size[0] * garden.size[1] / (garden.k * garden.k);
        let most = (area / 9000.0) as usize / garden.ids.len().max(1);
        let mut shown = choose(&beads, most.clamp(3, 14));
        let rest = format!("{}#more", x.id);
        let wanted = |shown: &[bool]| {
            let chosen = beads.iter().zip(shown).filter(|(_, s)| **s);
            let mut all: Vec<_> = chosen
                .map(|(b, _)| (b.key.clone(), b.parent.clone(), b.node.agent))
                .collect();
            if shown.contains(&false) {
                all.push((rest.clone(), None, false));
            }
            all
        };
        let left = garden.settle(i, ar, &wanted(&shown));
        if !left.is_empty() {
            for (b, s) in beads.iter().zip(&mut shown) {
                *s &= !left.contains(&b.key);
            }
            garden.settle(i, ar, &wanted(&shown));
        }
        let hidden: Vec<&Bead> = beads
            .iter()
            .zip(&shown)
            .filter(|(_, s)| !**s)
            .map(|(b, _)| b)
            .collect();

        let hub = &garden.hubs[i];
        let twigs = &garden.twigs[i];
        let hot = |key: &String| match beads.iter().find(|b| &b.key == key) {
            Some(b) => own(b.node),
            None => hidden.iter().any(|b| own(b.node)),
        };
        // Light runs along every line that leads to work.
        let mut lit: HashSet<&String> = HashSet::new();
        for key in twigs.keys().filter(|key| hot(key)) {
            let mut at = Some(key);
            while let Some(key) = at.filter(|key| lit.insert(key)) {
                at = twigs.get(key).and_then(|t| t.from.as_ref());
            }
        }
        let stem = motion.glide(&format!("{}#stem", x.id), hub.bend);
        let root = motion.glide(&format!("{}#root", x.id), hub.root);
        let end = mix(seat.node, stem, (ar + 6.0) / dist(seat.node, stem).max(1.0));
        self.wires.push(Wire {
            path: rounded(&[root, stem, end], 16.0),
            grown: 1.0,
            light: if seat.working { Light::Lit } else { Light::Dim },
            order: 0.0,
            beads: true,
        });
        if seat.working {
            self.pings.push((seat.node, ar * 1.9));
        }
        let mut all: Vec<(&String, &Twig)> = twigs.iter().collect();
        all.sort_by_key(|(_, t)| (t.depth, t.turn));
        let places: HashMap<&String, Point> = all
            .iter()
            .map(|(key, t)| (*key, motion.glide(key, t.at)))
            .collect();
        let stirred = s.stirred();
        for (key, t) in all {
            let at = places[key];
            let bend = motion.glide(&format!("{key}#bend"), t.bend);
            let (from, start) = match &t.from {
                Some(f) => (places[f], twigs[f].r),
                None => (seat.node, ar + 6.0),
            };
            let grown = if s.sprouts.contains(key) {
                // Growth runs outward.
                ease((stirred - 0.1 * t.depth.min(4) as f32) / 0.55)
            } else {
                1.0
            };
            let a = mix(from, bend, start / dist(from, bend).max(1.0));
            let b = mix(at, bend, t.r / dist(at, bend).max(1.0));
            self.wires.push(Wire {
                path: rounded(&[a, bend, b], 13.0),
                grown,
                light: tone(lit.contains(key)),
                order: 1.0 + t.depth as f32,
                beads: t.from.is_none(),
            });
            let busy = hot(key);
            if busy {
                self.glows.push(super::orbit::bloom(
                    at[0],
                    at[1],
                    t.r * 4.0,
                    Color {
                        a: 0.9 * grown,
                        ..Color::srgb(0xffb52e)
                    },
                ));
                if grown >= 1.0 {
                    self.pings.push((at, t.r * 1.8));
                }
            }
            let bead = beads.iter().find(|b| &b.key == key);
            self.discs.push(Disc {
                at,
                r: t.r,
                light: tone(busy),
                solid: bead.is_some_and(|b| b.node.agent),
                glyph: bead.map(|b| glyph(b.node)),
                grown,
            });
            if s.camera.close()
                && let Some(b) = bead
            {
                self.spots.push(caption(b, at, t.r, tone(busy)));
            }
            self.spots.push(match bead {
                Some(b) => spot(s, x, b, at, t.r),
                None => more(x, &hidden, at, t.r, tone(busy)),
            });
        }
    }

    /// The gathered drawing: light behind, lines, moving light, discs, then what can be pressed.
    pub fn finish(self, s: &State) -> Vec<El> {
        let Crown {
            wires,
            discs,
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
                let (tint, width, bright) = match w.light {
                    Light::Lit => (0xffc65af0, 1.5, 1.0),
                    Light::Warm => (0xf0bd7cb0, 1.0, 0.85),
                    Light::Dim => (0xdba66c78, 0.85, 0.5),
                };
                if w.light == Light::Lit {
                    s = s.stroke(path.clone(), 5.0, Color::srgba(0xffae3020));
                }
                s = s.stroke(path, width, Color::srgba(tint));
                if w.beads && w.grown >= 1.0 {
                    let bead = Color {
                        a: bright,
                        ..cream()
                    };
                    for (t, r) in [(0.42, 0.8), (0.5, 1.3), (0.58, 0.8)] {
                        let [x, y] = along(&w.path, t);
                        s = s.fill(circle(x, y, r, 8), bead);
                    }
                }
            }
            s
        })));
        if s.flowing.get() {
            let phase = s.flow.clone();
            parts.push(cover(canvas_with_live(&s.flow_rev, move |_, _, mut s| {
                let now = phase.get();
                for (path, order) in &flows {
                    // Light passes outward, on every third line at a time.
                    let t = (now * 3.0 - order).rem_euclid(3.0);
                    if t >= 1.0 {
                        continue;
                    }
                    let [x, y] = along(path, t);
                    // Points lie four pixels apart, so the tail is as long on every line.
                    let long = (9.0 / path.len() as f32).min(t);
                    let tail: Vec<_> = steps(8)
                        .map(|k| along(path, t - long * (1.0 - k)))
                        .collect();
                    s = s.stroke(tail, 2.0, Color { a: 0.7, ..cream() });
                    s = s.fill(circle(x, y, 2.0, 10), cream());
                }
                for (i, ([x, y], reach)) in pings.iter().enumerate() {
                    let t = (now + i as f32 * 0.37).fract();
                    let tint = Color {
                        a: 0.7 * (1.0 - t).powi(2),
                        ..glow()
                    };
                    s = s.stroke(ring(*x, *y, reach * (0.5 + 0.8 * t), 28), 1.1, tint);
                }
                s
            })));
        }
        parts.push(cover(canvas_with(move |_, _| {
            discs.iter().fold(Shape::new(), draw)
        })));
        parts.extend(spots);
        parts
    }
}

fn cover(canvas: El) -> El {
    canvas.absolute(0.0, 0.0).w_full().h_full().a11y_hidden()
}

fn shown(grown: f32) -> f32 {
    ((grown - 0.6) / 0.4).clamp(0.0, 1.0)
}

fn draw(s: Shape, d: &Disc) -> Shape {
    let k = shown(d.grown);
    if k <= 0.0 {
        return s;
    }
    let ([x, y], r) = (d.at, d.r * k);
    let (face, rim) = match (d.light, d.solid) {
        (Light::Lit, _) => (0xf7b51eff, 0xffe6aaff),
        (Light::Warm, true) => (0xf0dfc3ff, 0xfff6e2ff),
        (Light::Warm, false) => (0x18100bff, 0xf3dfbef0),
        (Light::Dim, true) => (0x8d7657ff, 0xa58c69ff),
        (Light::Dim, false) => (0x15100cff, 0xc9a57ca0),
    };
    let mut s = s.fill(circle(x, y, r, 32), Color::srgba(face)).stroke(
        ring(x, y, r, 32),
        1.1,
        Color::srgba(rim),
    );
    if let Some(glyph) = d.glyph {
        let size = r * 0.5;
        let ink = ink_on(d.light, d.solid);
        for line in glyph.strokes() {
            let line = line.iter().map(|p| [x + p[0] * size, y + p[1] * size]);
            s = s.stroke(line.collect::<Vec<_>>(), (r * 0.11).max(0.9), ink);
        }
    }
    s
}

/// What can be hovered and pressed on a disc.
fn button(key: String, at: [f32; 2], r: f32, words: String) -> El {
    let reach = r + 2.0;
    el().key(key)
        .role("button")
        .label(words.replace('\n', ". "))
        .help(words)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .absolute(at[0] - reach, at[1] - reach)
        .size(reach * 2.0, reach * 2.0)
        .radius(reach)
        .border(1.5, Color::TRANSPARENT)
        .hover_border(cream())
        .center()
}

fn ink_on(light: Light, solid: bool) -> Color {
    match (light, solid) {
        (Light::Lit, _) | (_, true) => Color::srgb(0x2a1a0c),
        (Light::Warm, false) => cream(),
        (Light::Dim, false) => Color::srgba(0xdcbf96b8),
    }
}

/// A node's name, for when the camera is near enough to read it.
fn caption(b: &Bead, [x, y]: Point, r: f32, light: Light) -> El {
    const WIDE: f32 = 52.0;
    let color = match light {
        Light::Lit => glow(),
        Light::Warm => cream(),
        Light::Dim => tan(),
    };
    rune::col()
        .key(format!("caption-{}", b.key))
        .absolute(x - WIDE / 2.0, y + r + 2.5)
        .w(WIDE)
        .items_center()
        .a11y_hidden()
        .child(
            text(b.node.name.clone())
                .font(mono_font(5.0))
                .color(color)
                .max_w(WIDE)
                .px(2.0)
                .radius(2.0)
                .fill(Color::srgba(0x120d0ac0))
                .truncate(),
        )
}

/// The words behind a node, which opens what it stands for.
fn spot(s: &State, x: &Session, b: &Bead, at: [f32; 2], r: f32) -> El {
    let n = b.node;
    let mut words = format!("{}{}", b.via, n.name);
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
    let target = n.session.clone();
    let owner = x.id.clone();
    let key = format!("bead-{}", b.key);
    button(key, at, r, words).on_press(move |s: &mut State| match &target {
        Some(id) => s.select(id.clone()),
        None => open_tree(s, &owner),
    })
}

/// Stands for what does not fit.
fn more(x: &Session, hidden: &[&Bead], at: [f32; 2], r: f32, light: Light) -> El {
    const NAMED: usize = 12;
    let mut words: Vec<&str> = hidden
        .iter()
        .take(NAMED)
        .map(|b| b.node.name.as_str())
        .collect();
    if hidden.len() > NAMED {
        words.push("…");
    }
    let owner = x.id.clone();
    let key = format!("more-{}", x.id);
    let count = format!("+{}", hidden.len());
    button(key, at, r, words.join("\n"))
        .child(
            text(count)
                .font(mono_font(r * 0.8))
                .color(ink_on(light, false)),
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
    pub garden: Garden,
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

    /// Ids and wanted nodes: subagents, then processes of which every third has a child.
    fn wanted(agents: usize, each: usize) -> Vec<Vec<(String, Option<String>, bool)>> {
        let one = |a: usize| {
            let key = |i: usize| format!("{a}/{i}");
            (0..each)
                .map(|i| {
                    let child = i > each / 2 && i % 3 == 0;
                    (key(i), child.then(|| key(i - 1)), i <= each / 3)
                })
                .collect()
        };
        (0..agents).map(one).collect()
    }

    fn planted(
        size: [f32; 2],
        dial: f32,
        ar: f32,
        all: &[Vec<(String, Option<String>, bool)>],
    ) -> (Garden, usize) {
        let ids: Vec<String> = (0..all.len()).map(|i| format!("agent {i}")).collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let mut garden = Garden::default();
        garden.plan(size, dial, ar, &ids, &vec![90.0; ids.len()]);
        let left = all
            .iter()
            .enumerate()
            .map(|(i, w)| garden.settle(i, ar, w).len())
            .sum();
        (garden, left)
    }

    #[test]
    fn branches_keep_apart() {
        for (size, dial, ar, most) in [
            ([520.0, 600.0], 66.0, 12.0, 6),
            ([820.0, 440.0], 74.0, 12.0, 8),
            ([1240.0, 680.0], 125.0, 17.0, 12),
            ([2400.0, 1200.0], 160.0, 17.0, 12),
        ] {
            for n in [0, 1, 2, 5, most] {
                let (garden, _) = planted(size, dial, ar, &wanted(n, 60 / n.max(4)));
                let hubs = garden.hubs.iter().map(|h| (h.at, ar));
                let twigs = garden
                    .twigs
                    .iter()
                    .flat_map(|t| t.values().map(|t| (t.at, t.r)));
                let all: Vec<_> = hubs.chain(twigs).collect();
                for (i, (a, ra)) in all.iter().enumerate() {
                    assert!(a[0] > *ra && a[0] < size[0] - ra, "{a:?} in {size:?}");
                    assert!(a[1] > *ra && a[1] < size[1] - ra, "{a:?} in {size:?}");
                    assert!(
                        dist(*a, [size[0] * 0.5, size[1] * 0.5]) > dial + ra,
                        "{a:?} {size:?}"
                    );
                    for (b, rb) in &all[..i] {
                        assert!(dist(*a, *b) > ra + rb, "{a:?} {b:?}, {n} in {size:?}");
                    }
                }
            }
        }
        // A usual day leaves hardly anything out of a full-size window.
        assert!(planted([1520.0, 780.0], 148.0, 17.0, &wanted(10, 7)).1 <= 3);
    }

    #[test]
    fn a_command_that_comes_and_goes_moves_nothing_else() {
        let all = wanted(6, 6);
        let (mut garden, _) = planted([1240.0, 680.0], 125.0, 17.0, &all);
        let places = |g: &Garden| -> Vec<(String, String)> {
            let twigs = g.twigs.iter().flatten();
            let mut all: Vec<_> = twigs
                .map(|(k, t)| (k.clone(), format!("{:?}", t.at)))
                .collect();
            all.sort();
            all
        };
        let before = places(&garden);
        let mut more = all[2].clone();
        more.insert(0, ("2/git".into(), None, false));
        assert!(garden.settle(2, 17.0, &more).is_empty());
        assert_eq!(places(&garden).len(), before.len() + 1);
        garden.settle(2, 17.0, &all[2]);
        assert_eq!(places(&garden), before);
    }

    #[test]
    fn work_is_shown_before_idle_processes() {
        let node = |name: &str, cpu: f32, agent: bool| Node {
            name: name.into(),
            cpu,
            agent,
            ..Node::default()
        };
        let mut nodes: Vec<Node> = (0..20)
            .map(|i| node(&format!("idle{i}"), 0.0, false))
            .collect();
        let mut shell = node("bash", 0.0, false);
        shell.kids.push(node("cargo", 50.0, false));
        nodes.push(shell);
        nodes.push(node("worker", 0.0, true));
        let mut beads = Vec::new();
        flatten(&nodes, "id", &[], &mut beads);
        let shown = choose(&beads, 9);
        let names: Vec<&str> = beads
            .iter()
            .zip(&shown)
            .filter(|(_, s)| **s)
            .map(|(b, _)| b.node.name.as_str())
            .collect();
        assert_eq!(
            names,
            ["idle0", "idle1", "idle2", "bash", "cargo", "worker"]
        );
        assert!(choose(&[], 7).is_empty());
        let turns = rounded(&[[0.0, 0.0], [50.0, 0.0], [50.0, 80.0]], 20.0);
        assert!(turns.windows(2).all(|w| dist(w[0], w[1]) < 5.0));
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
