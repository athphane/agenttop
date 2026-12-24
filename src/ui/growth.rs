//! How agents, subagents and processes come and go: a line runs out to a new node, the node opens
//! at its end, and both go back the same way when it is gone.
//!
//! Only what is changing is painted again, on one canvas, so that a new process costs little and
//! moves at the rate of the display.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use rune::{Color, El, Icon, Live, LiveRev, Shape, canvas_with, canvas_with_live, el};

use super::spawned::{along, cover};
use super::theme::*;

/// Seconds that a node takes to appear, to go, and to change its light.
const COME: f32 = 0.8;
const GO: f32 = 0.55;
const SHADE: f32 = 0.4;
/// Seconds after which the next node on a new branch follows, and the first one its agent.
const FOLLOW: f64 = 0.2;
const FIRST: f64 = 0.4;

/// How brightly a line or node is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Light {
    /// Belongs to an agent that is not working.
    Dim,
    /// Belongs to a working agent.
    Warm,
    /// Leads to work, or is at work.
    Lit,
}

#[derive(Clone)]
pub struct Wire {
    pub path: Rc<Vec<[f32; 2]>>,
    pub light: Light,
    /// Whether small beads ride on it.
    pub beads: bool,
}

#[derive(Clone, Copy)]
pub struct Disc {
    pub at: [f32; 2],
    pub r: f32,
    pub light: Light,
    /// Subagents are solid and processes are rings.
    pub solid: bool,
    /// An agent draws its own disc for as long as it is there.
    pub own: bool,
}

/// A value on its way from one number to another.
#[derive(Clone, Copy)]
struct Track {
    from: f32,
    to: f32,
    at: f64,
    long: f32,
}

impl Track {
    fn get(&self, now: f64) -> f32 {
        if self.done(now) {
            return self.to;
        }
        let t = ((now - self.at) as f32 / self.long).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * t
    }
    fn done(&self, now: f64) -> bool {
        now >= self.at + f64::from(self.long)
    }
}

/// A change from one light to another.
#[derive(Clone, Copy)]
struct Shade {
    was: Light,
    is: Light,
    at: f64,
}

impl Shade {
    fn mix(&self, now: f64) -> f32 {
        if self.was == self.is {
            return 1.0;
        }
        ease((now - self.at) as f32 / SHADE)
    }
    fn turn(&mut self, to: Light, now: f64) -> bool {
        if self.is == to {
            return false;
        }
        *self = Shade {
            was: self.is,
            is: to,
            at: now,
        };
        true
    }
}

/// Where one node is on its way in or out.
#[derive(Clone, Copy)]
struct Course {
    grown: Track,
    wire: Shade,
    disc: Shade,
}

impl Course {
    fn done(&self, now: f64) -> bool {
        self.grown.done(now) && self.wire.mix(now) >= 1.0 && self.disc.mix(now) >= 1.0
    }
    fn glow(&self, now: f64) -> f32 {
        let of = |l: Light| if l == Light::Lit { 1.0 } else { 0.0 };
        let (was, is) = (of(self.disc.was), of(self.disc.is));
        (was + (is - was) * self.disc.mix(now)) * opened(self.grown.get(now)).clamp(0.0, 1.0)
    }
}

struct Sprig {
    owner: String,
    /// The node before it, and where that stood when this one was last drawn.
    after: Option<String>,
    base: [f32; 2],
    course: Course,
    /// The clock when the change was asked for. It starts with the next poll, because a view can
    /// be built long after the last one.
    asked: Option<f64>,
    leaving: bool,
    seen: u64,
    wire: Wire,
    disc: Disc,
    mark: Option<(&'static Icon, Color)>,
    scale: Live<f32>,
    fade: Live<f32>,
    glow: Live<f32>,
}

impl Sprig {
    fn update(&mut self, now: f64) {
        if let Some(asked) = self.asked.take() {
            let late = now - asked;
            for at in [
                &mut self.course.grown.at,
                &mut self.course.wire.at,
                &mut self.course.disc.at,
            ] {
                if *at >= asked {
                    *at += late;
                }
            }
        }
        self.publish(now);
    }
    fn publish(&self, now: f64) {
        let open = opened(self.course.grown.get(now));
        self.scale.set(open);
        self.fade.set((open * 1.6).clamp(0.0, 1.0));
        self.glow.set(self.course.glow(now));
    }
}

/// What the view needs to know of a node to draw the elements on it.
pub struct Sight {
    /// Whether it stands still. The live values matter only until then.
    pub still: bool,
    /// Whether it gives off light, or has just stopped.
    pub glows: bool,
    pub scale: Live<f32>,
    pub fade: Live<f32>,
    pub glow: Live<f32>,
    /// How far it has opened now.
    pub open: f32,
}

#[derive(Default)]
pub struct Growth {
    sprigs: HashMap<String, Sprig>,
    /// The order in which nodes were drawn.
    drawn: Vec<String>,
    active: Vec<String>,
    turn: u64,
    clock: f64,
    /// The clock that the canvas reads.
    now: Rc<Cell<f64>>,
    rev: LiveRev,
    instant: bool,
}

impl Growth {
    /// Starts a frame. `instant` leaves out all movement.
    pub fn begin(&mut self, clock: f64, instant: bool) {
        self.turn += 1;
        self.clock = clock;
        self.instant = instant;
        self.drawn.clear();
    }

    /// Notes that `key` is there, and says how to draw it. It appears after the node `after`.
    pub fn show(
        &mut self,
        key: &str,
        owner: &str,
        after: Option<&str>,
        wire: Wire,
        disc: Disc,
        mark: Option<(&'static Icon, Color)>,
    ) -> Sight {
        let now = self.clock;
        let before = after
            .and_then(|k| self.sprigs.get(k))
            .filter(|b| !b.leaving && !b.course.grown.done(now))
            .map(|b| b.course.grown.at + if b.disc.own { FIRST } else { FOLLOW });
        let count = self.drawn.len();
        let base = after.and_then(|k| self.sprigs.get(k)).map(|b| b.disc.at);
        let sprig = self.sprigs.entry(key.to_string()).or_insert_with(|| Sprig {
            owner: owner.to_string(),
            after: None,
            base: [0.0; 2],
            course: Course {
                grown: Track {
                    from: 0.0,
                    to: 1.0,
                    // Neighbours do not appear in step.
                    at: before.unwrap_or(now) + (count % 5) as f64 * 0.03,
                    long: COME,
                },
                wire: Shade {
                    was: wire.light,
                    is: wire.light,
                    at: now,
                },
                disc: Shade {
                    was: disc.light,
                    is: disc.light,
                    at: now,
                },
            },
            asked: Some(now),
            leaving: false,
            seen: 0,
            wire: wire.clone(),
            disc,
            mark,
            scale: Live::new(0.0),
            fade: Live::new(0.0),
            glow: Live::new(0.0),
        });
        if sprig.leaving {
            let from = sprig.course.grown.get(now);
            sprig.leaving = false;
            sprig.course.grown = Track {
                from,
                to: 1.0,
                at: now,
                long: COME * (1.0 - from),
            };
            sprig.asked = Some(now);
        }
        let turned = sprig.course.wire.turn(wire.light, now);
        if sprig.course.disc.turn(disc.light, now) || turned {
            sprig.asked = Some(now);
        }
        if self.instant {
            sprig.course.grown.long = 0.0;
            sprig.course.grown.at = now;
            sprig.course.wire.was = wire.light;
            sprig.course.disc.was = disc.light;
            sprig.asked = None;
        }
        sprig.seen = self.turn;
        sprig.after = after.map(str::to_string);
        sprig.base = base.unwrap_or(disc.at);
        (sprig.wire, sprig.disc, sprig.mark) = (wire, disc, mark);
        sprig.publish(now);
        self.drawn.push(key.to_string());
        let course = &sprig.course;
        let still = sprig.asked.is_none() && course.done(now);
        Sight {
            still,
            glows: disc.light == Light::Lit || (!still && course.disc.was == Light::Lit),
            scale: sprig.scale.clone(),
            fade: sprig.fade.clone(),
            glow: sprig.glow.clone(),
            open: opened(course.grown.get(now)),
        }
    }

    /// How many nodes stand between `key` and its agent.
    fn depth(&self, key: &str) -> usize {
        let after = self.sprigs.get(key).and_then(|s| s.after.as_deref());
        after.map_or(0, |k| 1 + self.depth(k))
    }

    /// How many nodes on the longest branch that goes with `key` follow it.
    fn behind(&self, key: &str) -> usize {
        let next = |(k, s): (&String, &Sprig)| {
            let on = s.seen != self.turn && s.after.as_deref() == Some(key);
            on.then(|| 1 + self.behind(k))
        };
        self.sprigs.iter().filter_map(next).max().unwrap_or(0)
    }

    /// Ends a frame. What was not shown leaves, unless `moved` says that its agent is only on
    /// another page.
    pub fn end(&mut self, moved: impl Fn(&str) -> bool) {
        let (now, turn, instant) = (self.clock, self.turn, self.instant);
        // Branches go from the tips, and hold on to the node before them until then.
        let mut gone: Vec<String> = self
            .sprigs
            .iter()
            .filter(|(_, s)| s.seen != turn)
            .map(|(key, _)| key.clone())
            .collect();
        gone.sort_by_cached_key(|key| self.depth(key));
        for key in &gone {
            let behind = self.behind(key).min(4);
            let after = self.sprigs[key].after.as_ref();
            let home = after.and_then(|k| self.sprigs.get(k)).map(|b| b.disc.at);
            let Some(s) = self.sprigs.get_mut(key) else {
                continue;
            };
            if !s.leaving {
                let from = s.course.grown.get(now);
                s.leaving = true;
                s.course.grown = Track {
                    from,
                    to: 0.0,
                    at: now + behind as f64 * 0.14,
                    long: GO * from,
                };
                s.asked = Some(now);
            }
            if let Some(home) = home {
                let by = [home[0] - s.base[0], home[1] - s.base[1]];
                if by != [0.0; 2] {
                    let moved = |p: &[f32; 2]| [p[0] + by[0], p[1] + by[1]];
                    s.wire.path = Rc::new(s.wire.path.iter().map(moved).collect());
                    s.disc.at = moved(&s.disc.at);
                    s.base = home;
                }
            }
        }
        self.sprigs.retain(|key, s| {
            if s.seen == turn {
                return true;
            }
            if instant || moved(&s.owner) {
                return false;
            }
            if s.asked.is_none() && s.course.grown.done(now) {
                return false;
            }
            self.drawn.push(key.clone());
            true
        });
        self.active = self.drawn.clone();
        self.active.retain(|k| {
            let s = &self.sprigs[k];
            s.asked.is_some() || !s.course.done(now)
        });
    }

    pub fn busy(&self) -> bool {
        !self.active.is_empty()
    }

    /// Whether anything moves, rather than only changes its light.
    pub fn moving(&self) -> bool {
        let now = self.now.get();
        let moves = |k: &String| !self.sprigs[k].course.grown.done(now);
        self.active.iter().any(moves)
    }

    /// Whether an agent is on its way in. More than the canvas follows it.
    pub fn arriving(&self) -> bool {
        let there = |s: &Sprig| s.disc.own && !s.leaving && !s.course.grown.done(self.now.get());
        self.active.iter().any(|k| there(&self.sprigs[k]))
    }

    /// Moves everything on. Returns true once all of it stands still, for the view to be built.
    pub fn tick(&mut self, now: f64) -> bool {
        if self.active.is_empty() {
            return false;
        }
        self.now.set(now);
        let mut done = true;
        for key in &self.active {
            if let Some(s) = self.sprigs.get_mut(key) {
                s.update(now);
                done &= s.course.done(now);
            }
        }
        self.rev.bump();
        if done {
            self.active.clear();
        }
        done
    }

    /// Lines, then discs, with what is changing between them.
    pub fn paint(&self) -> [Vec<El>; 2] {
        let still = |k: &&String| !self.active.contains(k);
        let calm: Vec<&Sprig> = self
            .drawn
            .iter()
            .filter(still)
            .map(|k| &self.sprigs[k])
            .collect();
        let wires: Vec<Wire> = calm.iter().map(|s| s.wire.clone()).collect();
        let discs: Vec<Disc> = calm.iter().map(|s| s.disc).filter(|d| !d.own).collect();
        let mut below = vec![cover(canvas_with(move |_, _| {
            wires.iter().fold(Shape::new(), |s, w| {
                line(s, w, 1.0, false, &strand(w.light))
            })
        }))];
        if self.busy() {
            let moving: Vec<_> = self
                .active
                .iter()
                .map(|k| &self.sprigs[k])
                .map(|s| (s.wire.clone(), s.disc, s.course, s.leaving))
                .collect();
            let clock = self.now.clone();
            below.push(cover(canvas_with_live(&self.rev, move |_, _, mut s| {
                let now = clock.get();
                for (wire, _, course, leaving) in &moving {
                    let look = strand(course.wire.was)
                        .towards(&strand(course.wire.is), course.wire.mix(now));
                    s = line(s, wire, drawn_out(course.grown.get(now)), !leaving, &look);
                }
                for (_, disc, course, leaving) in &moving {
                    if disc.own && !leaving {
                        continue;
                    }
                    let k = course.disc.mix(now);
                    let (a, b) = (
                        face(course.disc.was, disc.solid),
                        face(course.disc.is, disc.solid),
                    );
                    let open = opened(course.grown.get(now));
                    s = spot(s, disc, open, [blend(a[0], b[0], k), blend(a[1], b[1], k)]);
                }
                s
            })));
            // The icons of what is leaving. Everything else has its own elements.
            for s in self.active.iter().map(|k| &self.sprigs[k]) {
                if let (true, Some((icon, ink))) = (s.leaving, s.mark) {
                    let ([x, y], r) = (s.disc.at, s.disc.r);
                    below.push(
                        el().absolute(x - r, y - r)
                            .size(r * 2.0, r * 2.0)
                            .center()
                            .transition(rune::Transition::none())
                            .a11y_hidden()
                            .live_scale(&s.scale)
                            .live_opacity(&s.fade)
                            .child(rune::icon(icon, r * 1.26).color(ink)),
                    );
                }
            }
        }
        let above = vec![cover(canvas_with(move |_, _| {
            discs
                .iter()
                .fold(Shape::new(), |s, d| spot(s, d, 1.0, face(d.light, d.solid)))
        }))];
        [below, above]
    }
}

/// The key of an agent itself.
pub fn trunk(id: &str) -> String {
    format!("agent/{id}")
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much of the line shows: it sets off gently and runs out into the node.
fn drawn_out(grown: f32) -> f32 {
    let t = (grown / 0.62).clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (2.0 - 2.0 * t).powi(3) * 0.5
    }
}

/// The size of the node: it opens as the line arrives, a little too far, and settles.
fn opened(grown: f32) -> f32 {
    let t = ((grown - 0.42) / 0.58).clamp(0.0, 1.0) - 1.0;
    if t <= -1.0 {
        return 0.0;
    }
    const OVER: f32 = 1.2;
    1.0 + (OVER + 1.0) * t * t * t + OVER * t * t
}

fn blend(a: Color, b: Color, t: f32) -> Color {
    let of = |a: f32, b: f32| a + (b - a) * t;
    Color {
        r: of(a.r, b.r),
        g: of(a.g, b.g),
        b: of(a.b, b.b),
        a: of(a.a, b.a),
    }
}

/// How a line is drawn.
struct Strand {
    tint: Color,
    halo: Color,
    width: f32,
    bead: f32,
}

impl Strand {
    fn towards(&self, to: &Strand, t: f32) -> Strand {
        Strand {
            tint: blend(self.tint, to.tint, t),
            halo: blend(self.halo, to.halo, t),
            width: self.width + (to.width - self.width) * t,
            bead: self.bead + (to.bead - self.bead) * t,
        }
    }
}

fn strand(light: Light) -> Strand {
    let (tint, halo, width, bead) = match light {
        Light::Lit => (0xffc65af0, 0xffae3020, 1.5, 1.0),
        Light::Warm => (0xf0bd7cb0, 0xffae3000, 1.0, 0.85),
        Light::Dim => (0xdba66c78, 0xffae3000, 0.85, 0.5),
    };
    Strand {
        tint: Color::srgba(tint),
        halo: Color::srgba(halo),
        width,
        bead,
    }
}

/// The face and rim of a disc.
fn face(light: Light, solid: bool) -> [Color; 2] {
    let (face, rim) = match (light, solid) {
        (Light::Lit, _) => (0xf7b51eff, 0xffe6aaff),
        (Light::Warm, true) => (0xf0dfc3ff, 0xfff6e2ff),
        (Light::Warm, false) => (0x18100bff, 0xf3dfbef0),
        (Light::Dim, true) => (0x8d7657ff, 0xa58c69ff),
        (Light::Dim, false) => (0x15100cff, 0xc9a57ca0),
    };
    [Color::srgba(face), Color::srgba(rim)]
}

fn line(mut s: Shape, w: &Wire, shown: f32, head: bool, look: &Strand) -> Shape {
    if shown <= 0.0 {
        return s;
    }
    let path = if shown >= 1.0 {
        w.path.to_vec()
    } else {
        let end = (shown * (w.path.len() - 1) as f32) as usize;
        let mut path = w.path[..=end].to_vec();
        path.push(along(&w.path, shown));
        path
    };
    if look.halo.a > 0.002 {
        s = s.stroke(path.clone(), 5.0, look.halo);
    }
    s = s.stroke(path, look.width, look.tint);
    if w.beads {
        for (t, r) in [(0.42, 0.8), (0.5, 1.3), (0.58, 0.8)] {
            // Beads swell as the line passes them.
            let k = ((shown - t) / 0.2).clamp(0.0, 1.0);
            if k > 0.0 {
                let [x, y] = along(&w.path, t);
                let tint = Color {
                    a: look.bead,
                    ..cream()
                };
                s = s.fill(circle(x, y, r * k, 8), tint);
            }
        }
    }
    // A spark leads the line.
    if head && shown < 1.0 {
        let [x, y] = along(&w.path, shown);
        let a = ((1.0 - shown) * 5.0).min(shown * 8.0).clamp(0.0, 1.0);
        s = s.fill(
            circle(x, y, 5.0, 16),
            Color {
                a: 0.22 * a,
                ..glow()
            },
        );
        s = s.fill(circle(x, y, 2.0, 12), Color { a, ..cream() });
    }
    s
}

fn spot(s: Shape, d: &Disc, open: f32, [face, rim]: [Color; 2]) -> Shape {
    let ([x, y], r) = (d.at, d.r * open);
    if r < 0.3 {
        return s;
    }
    s.fill(circle(x, y, r, 32), face)
        .stroke(ring(x, y, r, 32), 1.1, rim)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(g: &mut Growth, clock: f64, keys: &[&str], light: Light) -> Vec<Sight> {
        g.begin(clock, false);
        let seen = keys.iter().enumerate().map(|(i, k)| {
            let wire = Wire {
                path: Rc::new(vec![[0.0, 0.0], [9.0, 0.0]]),
                light,
                beads: false,
            };
            let disc = Disc {
                at: [9.0, 0.0],
                r: 5.0,
                light,
                solid: false,
                own: false,
            };
            let after = i.checked_sub(1).map(|i| keys[i]);
            g.show(k, "agent", after, wire, disc, None)
        });
        let seen = seen.collect();
        g.end(|_| false);
        seen
    }

    fn run(g: &mut Growth, from: f64, to: f64) -> bool {
        let steps = ((to - from) * 60.0) as usize;
        (0..=steps).any(|i| g.tick(from + i as f64 / 60.0))
    }

    #[test]
    fn a_node_opens_after_the_one_before_it() {
        let mut g = Growth::default();
        // The view is built well after the last poll, and nothing of the way is lost.
        let seen = frame(&mut g, 1.0, &["a", "b"], Light::Warm);
        assert!(!run(&mut g, 1.9, 2.5));
        assert!(seen[0].scale.get() > seen[1].scale.get());
        assert!(run(&mut g, 2.5, 3.6));
        assert_eq!((seen[0].scale.get(), seen[1].scale.get()), (1.0, 1.0));
        assert!(!g.busy());
        assert!(frame(&mut g, 3.6, &["a", "b"], Light::Warm)[1].still);
        assert!(!g.busy());
    }

    #[test]
    fn a_node_leaves_and_can_turn_back() {
        let mut g = Growth::default();
        frame(&mut g, 0.0, &["a", "b"], Light::Warm);
        run(&mut g, 0.0, 2.0);
        frame(&mut g, 2.0, &["a"], Light::Warm);
        assert!(g.busy() && g.sprigs["b"].leaving);
        run(&mut g, 2.0, 2.2);
        let back = &frame(&mut g, 2.2, &["a", "b"], Light::Warm)[1];
        assert!(back.open > 0.0 && back.open < 1.1 && !g.sprigs["b"].leaving);
        run(&mut g, 2.2, 4.0);
        frame(&mut g, 4.0, &["a"], Light::Warm);
        assert!(run(&mut g, 4.0, 5.0));
        frame(&mut g, 5.0, &["a"], Light::Warm);
        assert_eq!(g.sprigs.len(), 1);
    }

    #[test]
    fn light_changes_gradually() {
        let mut g = Growth::default();
        frame(&mut g, 0.0, &["a"], Light::Warm);
        run(&mut g, 0.0, 2.0);
        let lit = &frame(&mut g, 2.0, &["a"], Light::Lit)[0];
        assert!(!lit.still && lit.glows && lit.glow.get() == 0.0);
        assert!(!run(&mut g, 2.0, 2.2));
        assert!(lit.glow.get() > 0.2 && lit.glow.get() < 0.8);
        assert!(run(&mut g, 2.2, 3.0));
        assert_eq!(lit.glow.get(), 1.0);
    }
}
