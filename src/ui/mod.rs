//! The Agenttop window, drawn with Rune.

mod backdrop;
mod camera;
mod demo;
mod fmt;
mod growth;
mod icons;
mod inspector;
mod monitor;
mod orbit;
mod spawned;
mod theme;
mod tree;

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use rune::{AppSpec, Color, Cursor, Cx, El, Key, KeyEvent, TextEdit, Tx, col, el, row, text};

use self::theme::*;
use crate::sampler::{Frame, Host, Sampler, Session};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Orbit,
    Sessions,
    Activity,
    Processes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    Commands,
    Tasks,
    Tree,
    Files,
    Stats,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Name,
    State,
    Third,
    Number,
    Time,
}

/// One chart sample.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub at: i64,
    pub cpu: Option<f32>,
    pub rss: u64,
}

pub struct State {
    rx: Option<Receiver<Frame>>,
    /// The newest sample, shown unless paused.
    incoming: Option<Arc<Frame>>,
    pub frame: Arc<Frame>,
    pub history: Vec<Sample>,
    pub problem: String,
    last_frame: f64,
    pub connected: bool,
    pub paused: bool,
    pub demo: bool,
    pub view: View,
    pub detail: Detail,
    pub span: i64,
    pub working_only: bool,
    pub selection: String,
    pub sort: Option<Sort>,
    pub ascending: bool,
    pub search: TextEdit,
    pub action_search: TextEdit,
    /// The action row whose details are open, and the session it belongs to.
    pub expanded: String,
    action_scope: String,
    host: String,
    pub copied_until: f64,
    pub clock: f64,
    pub inspect: bool,
    folded: std::collections::HashSet<u32>,
    pub flash: rune::Live<f32>,
    pulse_until: f64,
    pulse_tick: f64,
    pub order: Vec<String>,
    /// Whether the drawn branches have work moving along them, and how far it has moved.
    pub flowing: std::cell::Cell<bool>,
    pub flow: rune::Live<f32>,
    pub flow_rev: rune::LiveRev,
    flow_tick: f64,
    move_tick: f64,
    /// What each session has spawned.
    pub trees: std::collections::HashMap<String, Vec<spawned::Node>>,
    /// Agents and branches that come and go.
    pub growth: std::cell::RefCell<growth::Growth>,
    /// Counts the times agents and branches have had to make room, and how far that has got.
    pub stirs: u64,
    stir: Stir,
    /// Whether the user caused the stir.
    moved: bool,
    pub motion: std::cell::RefCell<spawned::Motion>,
    pub camera: camera::Camera,
    /// Whether the camera has yet to move to the selected agent.
    follow: bool,
    /// Whether the inspector was open at the last poll.
    inspected: bool,
    /// Agents that stopped working and have not been opened since; true if they failed.
    pub alerts: std::collections::HashMap<String, bool>,
    /// Chart hover: metric and pointer x as a fraction of the plot width.
    pub hover: Option<(bool, f32)>,
}

/// Agents and branches moving to make room for a change.
#[derive(Clone, Copy, PartialEq)]
enum Stir {
    /// Asked for since the last poll, whose clock starts it.
    Pending,
    Since(f64),
    Done,
}

const STIR_SECONDS: f64 = 0.9;
const FLOW_TICK: f64 = 1.0 / 30.0;
/// The least time between two steps of a movement. Fast displays show every second or third frame,
/// which looks as smooth and takes half the work.
const MOVE_TICK: f64 = 1.0 / 90.0;

impl State {
    /// How far agents and branches have settled, from 0 to 1.
    pub fn stirred(&self) -> f32 {
        match self.stir {
            Stir::Pending => 0.0,
            Stir::Done => 1.0,
            Stir::Since(at) => ((self.clock - at) / STIR_SECONDS).clamp(0.0, 1.0) as f32,
        }
    }

    fn stir(&mut self, moved: bool) {
        self.stirs += 1;
        self.moved = moved;
        self.stir = Stir::Pending;
    }

    /// Notes agents that stopped working, until they work again or are opened.
    fn watch(&mut self, next: &Frame) {
        let open = self
            .selected_session()
            .map(|x| x.id.clone())
            .unwrap_or_default();
        for x in &next.sessions {
            let was_working = self
                .frame
                .sessions
                .iter()
                .any(|old| old.id == x.id && old.data.status == "Working");
            match x.data.status.as_str() {
                "Working" => {
                    self.alerts.remove(&x.id);
                }
                // Silence is not an end.
                "Quiet" | "Running" | "Unknown" => {}
                status if was_working && x.id != open => {
                    self.alerts.insert(x.id.clone(), status == "Error");
                }
                _ => {}
            }
        }
        self.alerts
            .retain(|id, _| next.sessions.iter().any(|x| &x.id == id));
    }

    fn new() -> State {
        State {
            rx: None,
            incoming: None,
            frame: Arc::new(Frame::default()),
            history: Vec::new(),
            problem: String::new(),
            last_frame: 0.0,
            connected: false,
            paused: false,
            demo: false,
            view: View::Orbit,
            detail: Detail::Commands,
            span: 60,
            working_only: false,
            selection: String::new(),
            sort: None,
            ascending: false,
            search: TextEdit::default(),
            action_search: TextEdit::default(),
            expanded: String::new(),
            action_scope: String::new(),
            host: sysinfo::System::host_name()
                .ok()
                .unwrap_or_else(|| "Local".into()),
            copied_until: 0.0,
            clock: 0.0,
            inspect: false,
            folded: Default::default(),
            flash: rune::Live::new(0.0),
            flowing: Default::default(),
            flow: rune::Live::new(0.0),
            flow_rev: rune::LiveRev::new(),
            flow_tick: 0.0,
            move_tick: 0.0,
            trees: Default::default(),
            growth: Default::default(),
            stirs: 0,
            stir: Stir::Done,
            moved: false,
            motion: Default::default(),
            camera: camera::Camera::new(),
            follow: false,
            inspected: false,
            alerts: Default::default(),
            pulse_until: 0.0,
            pulse_tick: 0.0,
            order: Vec::new(),
            hover: None,
        }
    }

    pub fn orbit(&self) -> bool {
        self.view == View::Orbit
    }

    /// Show a new frame: chart history keeps five minutes.
    pub fn show(&mut self, frame: Arc<Frame>) {
        let at = frame.at;
        self.history.retain(|s| s.at > at - 300 && s.at < at);
        self.history.push(Sample {
            at,
            cpu: frame.cpu,
            rss: frame.rss,
        });
        self.watch(&frame);
        let before = (self.order.clone(), spawned::keys(&self.order, &self.trees));
        let ids: Vec<&str> = frame.sessions.iter().map(|s| s.id.as_str()).collect();
        self.order.retain(|k| ids.contains(&k.as_str()));
        for id in ids {
            if !self.order.iter().any(|k| k == id) {
                self.order.push(id.to_string());
            }
        }
        // Only the focused node pulses. Unrelated background traffic and
        // repeated process samples leave the animation clock asleep.
        if self.orbit()
            && !self.paused
            && let Some(old) = self.selected_session()
            && let Some(next) = frame.sessions.iter().find(|x| x.id == old.id)
            && next.data.status == "Working"
            && (old.data.status != next.data.status
                || old.events.first() != next.events.first()
                || old.data.tasks != next.data.tasks)
        {
            self.pulse_until = self.clock + PULSE_SECONDS;
        }
        if !self.folded.is_empty() {
            self.folded.retain(|pid| {
                frame
                    .hosts
                    .iter()
                    .any(|h| h.members.iter().any(|p| p.pid == *pid))
            });
        }
        self.frame = frame;
        self.trees = spawned::trees(&self.frame);
        let after = spawned::keys(&self.order, &self.trees);
        if before.0 != self.order || before.1 != after {
            self.stir(false);
        }
    }

    /// Switch the main view, clearing selection, sorting and filters.
    pub fn show_view(&mut self, view: View) {
        self.view = view;
        self.selection.clear();
        self.sort = None;
        self.working_only = false;
        self.search = TextEdit::default();
    }

    /// Orbit or Monitor, keeping the selected session.
    pub fn mode(&mut self, orbit: bool) {
        let prev = self
            .selected()
            .and_then(|r| r.session().map(|s| s.id.clone()));
        self.show_view(View::Sessions);
        if orbit {
            self.view = View::Orbit;
        }
        if let Some(prev) = prev {
            self.select(prev);
        }
        self.detail = if orbit {
            Detail::Commands
        } else {
            Detail::Stats
        };
    }

    pub fn query(&self) -> String {
        self.search.text.trim().to_lowercase()
    }

    /// Rows of the current table view, filtered and sorted.
    pub fn rows(&self) -> Vec<Row<'_>> {
        let f = &self.frame;
        let mut rows: Vec<Row<'_>> = match self.view {
            View::Processes => f.hosts.iter().map(Row::Host).collect(),
            View::Activity => {
                let mut r: Vec<Row<'_>> = f
                    .sessions
                    .iter()
                    .flat_map(|s| (0..s.events.len()).map(move |i| Row::Event(s, i)))
                    .collect();
                r.sort_by(|a, b| {
                    let (Row::Event(sa, ia), Row::Event(sb, ib)) = (a, b) else {
                        return std::cmp::Ordering::Equal;
                    };
                    let (ea, eb) = (&sa.events[*ia], &sb.events[*ib]);
                    eb.at.cmp(&ea.at).then(eb.seq.cmp(&ea.seq))
                });
                r
            }
            View::Sessions | View::Orbit => f.sessions.iter().map(Row::Session).collect(),
        };
        let q = self.query();
        rows.retain(|r| {
            if self.view != View::Processes && self.working_only && r.status() != "Working" {
                return false;
            }
            q.is_empty() || r.haystack().to_lowercase().contains(&q)
        });
        if let Some(sort) = self.sort {
            rows.sort_by(|a, b| {
                let o = a.sort_key(sort).cmp(&b.sort_key(sort));
                if self.ascending { o } else { o.reverse() }
            });
        }
        rows
    }

    pub fn selected(&self) -> Option<Row<'_>> {
        let rows = self.rows();
        rows.iter()
            .find(|r| r.key() == self.selection)
            .or(rows.first())
            .cloned()
    }

    pub fn selected_session(&self) -> Option<&Session> {
        match self.view {
            View::Orbit => self
                .frame
                .sessions
                .iter()
                .find(|s| s.id == self.selection)
                .or_else(|| {
                    self.order
                        .first()
                        .and_then(|id| self.frame.sessions.iter().find(|s| &s.id == id))
                }),
            _ => self.selected().and_then(|r| r.session()),
        }
    }

    pub fn host_of(&self, pid: u32) -> Option<&Host> {
        self.frame.hosts.iter().find(|h| h.pid == pid)
    }

    /// Changes the selected row. The inspector's command search and expanded row belong to one
    /// session or process, so they reset when the selection moves to another.
    pub fn select(&mut self, key: String) {
        if self.orbit() && self.selection != key && !self.paused {
            self.pulse_until = self.clock + PULSE_SECONDS;
        }
        if self.orbit() && self.selected_session().is_some_and(|x| x.id != key) {
            self.stir(true);
            self.follow = self.camera.moved();
        }
        self.alerts.remove(&key);
        self.selection = key;
        let next = self
            .selected()
            .and_then(|r| r.session().map(|s| s.id.clone()))
            .unwrap_or_else(|| self.selection.clone());
        if next != self.action_scope {
            self.folded.clear();
            self.action_scope = next;
            self.action_search = TextEdit::default();
            self.expanded.clear();
        }
    }

    fn toggle_tree(&mut self) {
        self.inspect = !(self.inspect && self.detail == Detail::Tree);
        self.detail = Detail::Tree;
    }

    pub fn choose(&mut self, key: String) {
        self.select(key);
        if self.view == View::Activity {
            let action = self.selected().and_then(|r| match r {
                Row::Event(s, i) => s
                    .actions
                    .iter()
                    .find(|a| a.seq == s.events[i].seq as i64)
                    .map(|a| !a.command.is_empty()),
                _ => None,
            });
            if let Some(command) = action {
                self.detail = if command {
                    Detail::Commands
                } else {
                    Detail::Files
                };
            }
        }
    }

    fn move_selection(&mut self, delta: i32) {
        if self.orbit() {
            let ids: Vec<String> = self.order.clone();
            let current = self
                .selected_session()
                .map(|s| s.id.clone())
                .unwrap_or_default();
            let at = ids.iter().position(|k| *k == current).unwrap_or(0) as i32;
            if let Some(id) = ids.get((at + delta).clamp(0, ids.len() as i32 - 1).max(0) as usize) {
                self.select(id.clone());
            }
            return;
        }
        let keys: Vec<String> = self.rows().iter().map(Row::key).collect();
        if keys.is_empty() {
            return;
        }
        let current = self.selected().map(|r| r.key()).unwrap_or_default();
        let at = keys.iter().position(|k| *k == current).unwrap_or(0) as i32;
        let next = (at + delta).clamp(0, keys.len() as i32 - 1) as usize;
        self.choose(keys[next].clone());
    }
}

/// A table row: a session, an activity event, or a process group.
#[derive(Clone, Copy)]
pub enum Row<'a> {
    Session(&'a Session),
    Event(&'a Session, usize),
    Host(&'a Host),
}

impl<'a> Row<'a> {
    pub fn session(&self) -> Option<&'a Session> {
        match self {
            Row::Session(s) | Row::Event(s, _) => Some(s),
            Row::Host(_) => None,
        }
    }

    pub fn key(&self) -> String {
        match self {
            Row::Session(s) => s.id.clone(),
            Row::Event(s, i) => format!("{}-{}", s.id, s.events[*i].seq),
            Row::Host(h) => h.pid.to_string(),
        }
    }

    pub fn status(&self) -> &'a str {
        match self {
            Row::Session(s) | Row::Event(s, _) => &s.data.status,
            Row::Host(_) => "",
        }
    }

    fn haystack(&self) -> String {
        match self {
            Row::Host(h) => format!("{} {} {} {}", h.agent, h.origin, h.cwd, h.pid),
            Row::Session(s) | Row::Event(s, _) => {
                let label = if let Row::Event(_, i) = self {
                    s.events[*i].text.as_str()
                } else {
                    ""
                };
                let d = &s.data;
                format!(
                    "{} {} {} {} {} {} {} {} {} {}",
                    s.agent,
                    d.origin,
                    d.cwd,
                    s.pid,
                    d.model,
                    s.project,
                    d.sid,
                    d.status,
                    d.branch,
                    label
                )
            }
        }
    }

    fn sort_key(&self, sort: Sort) -> SortKey {
        use SortKey::*;
        match (self, sort) {
            (Row::Host(h), Sort::Name) => Text(h.agent.clone()),
            (Row::Host(h), Sort::State) => Text(h.origin.clone()),
            (Row::Host(h), Sort::Third) => Text(h.cwd.clone()),
            (Row::Host(h), Sort::Number) => Num((h.cpu * 10.0) as i64),
            (Row::Host(h), Sort::Time) => Num(h.rss as i64),
            (Row::Session(s) | Row::Event(s, _), Sort::Name) => Text(s.project.clone()),
            (Row::Event(s, i), Sort::State) => Text(s.events[*i].text.clone()),
            (Row::Session(s), Sort::State) => Text(s.data.status.clone()),
            (Row::Session(s) | Row::Event(s, _), Sort::Third) => Text(s.data.model.clone()),
            (Row::Session(s) | Row::Event(s, _), Sort::Number) => Num(s.data.tokens.unwrap_or(-1)),
            (Row::Event(s, i), Sort::Time) => Num(s.events[*i].at),
            (Row::Session(s), Sort::Time) => Num(s.data.last),
        }
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum SortKey {
    Num(i64),
    Text(String),
}

fn setup(s: &mut State, waker: rune::Waker) {
    let (tx, rx) = std::sync::mpsc::channel();
    s.rx = Some(rx);
    std::thread::Builder::new()
        .name("sampler".into())
        .spawn(move || {
            let mut sampler = Sampler::new();
            loop {
                let tick = std::time::Instant::now();
                if tx.send(sampler.tick()).is_err() {
                    break;
                }
                waker();
                std::thread::sleep(
                    Duration::from_secs(1)
                        .saturating_sub(tick.elapsed())
                        .max(Duration::from_millis(50)),
                );
            }
        })
        .ok();
}

const PULSE_SECONDS: f64 = 0.65;

fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    let mut wake: f64 = 1.0;

    s.clock = clock;
    if let Some(rx) = &s.rx {
        loop {
            match rx.try_recv() {
                Ok(frame) => {
                    if !s.demo {
                        s.incoming = Some(Arc::new(frame));
                        s.connected = true;
                        s.last_frame = clock;
                        if !s.problem.is_empty() {
                            s.problem.clear();
                            changed = true;
                        }
                        changed |= !s.paused;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    s.problem = "Sampler offline".into();
                    s.rx = None;
                    changed = true;
                    break;
                }
            }
        }
    }
    if changed
        && !s.paused
        && let Some(frame) = s.incoming.clone()
    {
        s.show(frame);
        // The view may find something that comes, goes or lights up.
        wake = 1.0 / 60.0;
    }
    if s.connected && !s.demo && clock - s.last_frame > 5.0 && s.problem.is_empty() {
        s.problem = "Waiting for fresh data".into();
        changed = true;
    }
    if s.copied_until > 0.0 && clock >= s.copied_until {
        s.copied_until = 0.0;
        changed = true;
    }
    if s.inspected != s.inspect {
        s.inspected = s.inspect;
        s.stir(true);
    }
    match s.stir {
        Stir::Pending => s.stir = Stir::Since(clock),
        // By now the view has set out the page that the agent is on.
        Stir::Since(_) if s.follow => {
            s.follow = false;
            let id = s.selected_session().map(|x| x.id.clone());
            let at = id.and_then(|id| s.motion.borrow().garden.place(&id));
            if let Some(at) = at {
                s.camera.follow(at);
            }
        }
        Stir::Since(at) if clock - at >= STIR_SECONDS => {
            s.stir = Stir::Done;
            changed = true;
        }
        _ => {}
    }
    let step = clock - s.move_tick;
    if s.orbit() && s.stir != Stir::Done {
        // Most processes come and go without moving anything else, and then the view can rest.
        wake = 1.0 / 60.0;
        if s.moved || s.motion.borrow().moving {
            if step >= MOVE_TICK {
                s.move_tick = clock;
                changed = true;
            }
            wake = 0.0;
        }
    }
    if s.orbit() {
        let growth = s.growth.get_mut();
        if growth.busy() {
            // A change of light alone needs fewer steps.
            let moving = growth.moving();
            if step >= if moving { MOVE_TICK } else { FLOW_TICK } {
                s.move_tick = clock;
                changed |= growth.arriving() | growth.tick(clock);
            }
            // Movement keeps in step with the display.
            wake = wake.min(if moving { 0.0 } else { FLOW_TICK });
        }
    }
    // Light moves along busy branches by repainting one small canvas, not the view.
    if s.orbit() && !s.paused && s.flowing.get() {
        if clock - s.flow_tick >= FLOW_TICK {
            s.flow_tick = clock;
            s.flow.set((clock * 0.55).fract() as f32);
            s.flow_rev.bump();
        }
        wake = wake.min(s.flow_tick + FLOW_TICK - clock);
    }
    // Vary only the selected halo while its brief pulse is active.
    if s.orbit() && !s.paused && clock < s.pulse_until && !s.frame.sessions.is_empty() {
        let dt = clock - s.pulse_tick;
        if dt >= 1.0 / 30.0 {
            let progress = (1.0 - (s.pulse_until - clock) / PULSE_SECONDS).clamp(0.0, 1.0) as f32;
            s.flash
                .set(0.7 * (progress * std::f32::consts::PI).sin() * (1.0 - progress));
            s.pulse_tick = clock;
        }
        wake = wake.min(s.pulse_tick + 1.0 / 30.0 - clock);
    } else {
        if !s.paused && s.flash.get() != 0.0 {
            s.flash.set(0.0);
        }
    }
    tx.wake_after(Duration::from_secs_f64(wake.max(0.0)));
    changed
}

fn on_key(s: &mut State, k: &KeyEvent, tx: &mut Tx) -> bool {
    if k.is_command('f') {
        if s.orbit() {
            s.mode(false);
        }
        tx.focus("filter", true);
        return true;
    }
    if tx.text_focused() {
        return false;
    }
    match &k.key {
        Key::Escape if s.orbit() => s.inspect = false,
        Key::Up => s.move_selection(-1),
        Key::Down => s.move_selection(1),
        Key::Text(t) if t == " " => s.toggle_pause(),
        Key::Text(t) if s.orbit() && (t == "+" || t == "=") => _ = s.camera.zoom(1.25, None),
        Key::Text(t) if s.orbit() && t == "-" => _ = s.camera.zoom(0.8, None),
        Key::Text(t) if s.orbit() && t == "0" => s.camera.reset(),
        _ => return false,
    }
    true
}

impl State {
    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if !self.paused
            && let Some(frame) = self.incoming.clone()
        {
            self.show(frame);
        }
    }
}

// ---- Shared pieces ----------------------------------------------------------------------

pub fn label(s: impl Into<String>, size: f32, color: rune::Color) -> El {
    text(s.into()).font(sans(size, 400.0)).color(color)
}

pub fn dim(s: impl Into<String>) -> El {
    label(s, 13.0, muted())
}

pub fn mono(s: impl Into<String>, size: f32, color: rune::Color) -> El {
    text(s.into()).font(mono_font(size)).color(color)
}

pub fn dot(color: rune::Color, d: f32) -> El {
    el().size(d, d).radius(d / 2.0).fill(color)
}

pub fn hrule() -> El {
    el().h(1.0).w_full().fill(rule())
}

pub fn vrule() -> El {
    el().w(1.0).h_full().fill(rule())
}

/// Smoked glass with a top-lit hairline rim.
pub fn panel() -> El {
    glass().backdrop_blur(14.0)
}
fn glass() -> El {
    col()
        .fill(panel_bg())
        .border_gradient(1.0, Color::srgba(0xd8ae7055), Color::srgba(0xd8ae7014))
        .radius(4.0)
        .clip_rounded(4.0)
}

/// A text button with an optional outline.
pub fn button(key: &str, caption: impl Into<String>, marked: bool, outlined: bool) -> El {
    let caption = caption.into();
    row()
        .key(key.to_string())
        .role("button")
        .label(caption.clone())
        .h(28.0)
        .px(12.0)
        .items_center()
        .justify_center()
        .radius(14.0)
        .border(
            1.0,
            if outlined {
                border_soft()
            } else {
                Color::TRANSPARENT
            },
        )
        .hover_fill(hover_bg())
        .press_fill(press_bg())
        .cursor(Cursor::Pointer)
        .focusable(true)
        .child(
            text(caption.to_uppercase())
                .font(micro(10.0))
                .color(if marked { accent() } else { button_ink() }),
        )
}

/// A flat tab with a lit underline when marked.
pub fn tab(key: &str, caption: impl Into<String>, marked: bool, height: f32) -> El {
    let caption = caption.into();
    col()
        .key(key.to_string())
        .role("tab")
        .label(caption.clone())
        .a11y_selected(marked)
        .h(height)
        .px(11.0)
        .items_center()
        .radius(3.0)
        .hover_fill(hover_bg())
        .cursor(Cursor::Pointer)
        .focusable(true)
        .child(el().grow(1.0))
        .child(
            text(caption.to_uppercase())
                .font(micro(10.0))
                .color(if marked { accent() } else { button_ink() }),
        )
        .child(el().grow(1.0))
        .child(
            el().h(2.0)
                .w_full()
                .radius(1.0)
                .fill(if marked { accent() } else { Color::TRANSPARENT })
                .shadow(
                    0.0,
                    if marked { 10.0 } else { 0.0 },
                    Color::srgba(0xf5b83dc0),
                ),
        )
}

// ---- Window -----------------------------------------------------------------------------

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let (w, h) = cx.window_size();
    let slim = w < 1120.0;
    let compact = h < 730.0;
    let gutter = if slim { 30.0 } else { 38.0 };
    let mut body = col()
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .px(gutter)
        .pt(18.0)
        .pb(34.0)
        .gap(if compact { 10.0 } else { 14.0 });
    body = body.child(header(s, slim));
    if !s.orbit() {
        body = body.child(monitor::summary(s, slim, compact));
    }
    let main = if s.orbit() {
        col()
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .child(orbit::view(s, cx))
    } else {
        panel()
            .grow(1.0)
            .min_w(0.0)
            .h_full()
            .child(monitor::table(s, cx, w))
    };
    let inspector_w = if s.orbit() {
        (w * 0.29).clamp(290.0, 420.0)
    } else if slim {
        300.0
    } else {
        (w * 0.31).min(422.0)
    };
    let mut main_row = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(if slim { 12.0 } else { 16.0 })
        .child(main);
    if !s.orbit() || s.inspect {
        main_row = main_row.child(
            (if s.orbit() {
                col()
                    .gradient(Color::srgba(0x1e171346), Color::srgba(0x100b0a94))
                    .border_gradient(1.0, Color::srgba(0xf6d29836), Color::srgba(0xe9c5830c))
                    .radius(15.0)
                    .clip_rounded(15.0)
            } else {
                panel()
            })
            .w(inspector_w)
            .h_full()
            .key("inspector")
            .transition(rune::Transition::offset(18.0, 0.0).combined(rune::Transition::opacity()))
            .child(inspector::view(s)),
        );
    }
    body = body.child(main_row);
    body = body.child(footer(s, slim));
    el().w_full()
        .h_full()
        .fill(window_bg())
        .child(rune::memo("room", (w.to_bits(), h.to_bits()), || {
            backdrop::view(w, h)
        }))
        .child(body)
}

fn header(s: &State, slim: bool) -> El {
    let host = s.host.to_uppercase();
    let (status, color) = if !s.problem.is_empty() {
        (s.problem.to_uppercase(), danger())
    } else if s.paused {
        ("PAUSED".into(), amber())
    } else if s.connected || s.demo {
        ("LIVE · 1S".into(), accent())
    } else {
        ("CONNECTING".into(), accent())
    };
    let _ = slim;
    row()
        .w_full()
        .items_center()
        .gap(11.0)
        .child(logo())
        .child(
            text("AGENTTOP")
                .font(sans(17.0, 500.0).tracking(4.0))
                .color(ink()),
        )
        .child(text("/").font(micro(11.0)).color(faint()))
        .child(
            text(host)
                .font(micro(10.0))
                .color(muted())
                .max_w(180.0)
                .truncate(),
        )
        .child(el().grow(1.0))
        .child(tab("orbit", "Archive", s.orbit(), 32.0).on_press(|s: &mut State| s.mode(true)))
        .child(tab("monitor", "Monitor", !s.orbit(), 32.0).on_press(|s: &mut State| s.mode(false)))
        .child(el().w(1.0).h(18.0).fill(rule()))
        .child(el().size(7.0, 7.0).radius(3.5).fill(color).shadow(
            0.0,
            10.0,
            Color { a: 0.9, ..color },
        ))
        .child(
            text(status)
                .font(micro(10.0))
                .color(if s.problem.is_empty() {
                    ink()
                } else {
                    danger()
                }),
        )
        .child(
            button(
                "pause",
                if s.paused {
                    "▶  Resume"
                } else {
                    "Ⅱ  Pause"
                },
                false,
                true,
            )
            .label(if s.paused {
                "Resume sampling"
            } else {
                "Pause display"
            })
            .on_press(|s: &mut State| s.toggle_pause()),
        )
}

/// The app mark: a lit node inside a ring of glyph points.
fn logo() -> El {
    rune::canvas_with(|[w, h], _| {
        let (cx, cy, r) = (w / 2.0, h / 2.0, w.min(h) / 2.0);
        let mut shape = rune::Shape::new();
        shape = shape.stroke(theme::ring(cx, cy, r * 0.62, 48), 1.2, accent());
        for i in 0..8 {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / 8.0;
            let (px, py) = (cx + r * 0.86 * a.cos(), cy + r * 0.86 * a.sin());
            shape = shape.fill(
                theme::circle(px, py, r * 0.07, 10),
                if i == 0 { glow() } else { tan() },
            );
        }
        shape.fill(theme::circle(cx, cy, r * 0.2, 16), glow())
    })
    .size(30.0, 30.0)
    .drop_shadow(0.0, 0.0, 10.0, Color::srgba(0xf5b83dc0))
    .a11y_hidden()
}

fn footer(s: &State, slim: bool) -> El {
    let f = &s.frame;
    let procs: usize = f.hosts.iter().map(|h| h.members.len()).sum();
    let cpu = f.cpu.map_or("—".to_string(), |c| format!("{c:.1}% CPU"));
    let caption = |t: String| text(t.to_uppercase()).font(micro(9.0)).color(subtle());
    if s.orbit() {
        return row().w_full().items_center().child(caption(format!(
            "Local only   /   {procs} processes   /   {cpu}   /   {}",
            fmt::mem(f.rss)
        )));
    }
    row()
        .w_full()
        .items_center()
        .gap(6.0)
        .child(caption(
            if slim {
                "Local  ·  100% CPU = 1 core"
            } else {
                "Local only    /    100% CPU = 1 core    /    Shared processes counted once"
            }
            .into(),
        ))
        .child(el().grow(1.0))
        .child(caption("Chart range".into()))
        .child(tab("range-1", "1 min", s.span == 60, 25.0).on_press(|s: &mut State| s.span = 60))
        .child(tab("range-5", "5 min", s.span == 300, 25.0).on_press(|s: &mut State| s.span = 300))
}

fn demo_scene(s: &mut State) {
    s.demo = true;
    s.host = "workstation".into();
    s.connected = true;
    for frame in demo::frames() {
        s.show(Arc::new(frame));
    }
    s.selection = s
        .frame
        .sessions
        .get(1)
        .map(|x| x.id.clone())
        .unwrap_or_default();
}

pub fn run() {
    rune::App::new(AppSpec::<State> {
        min_size: Some((860.0, 580.0)),
        scenes: &[
            ("demo", demo_scene),
            ("dense", |s| {
                demo_scene(s);
                let mut frame = (*s.frame).clone();
                for i in 0..7 {
                    let mut session = frame.sessions[i % 6].clone();
                    session.id = format!("extra-{i}");
                    session.project = format!("worker-{:02}", i + 1);
                    frame.hosts[i % 6].count = 2;
                    frame.sessions.push(session);
                }
                let session = &mut frame.sessions[1];
                session.actions = session
                    .actions
                    .iter()
                    .cycle()
                    .take(48)
                    .enumerate()
                    .map(|(i, a)| {
                        let mut a = a.clone();
                        a.seq = i as i64 + 1;
                        a
                    })
                    .collect();
                s.show(Arc::new(frame));
            }),
            ("alerts", |s| {
                demo_scene(s);
                let mut frame = (*s.frame).clone();
                let working: Vec<usize> = (0..frame.sessions.len())
                    .filter(|i| *i != 1 && frame.sessions[*i].data.status == "Working")
                    .collect();
                for (k, i) in working.into_iter().enumerate() {
                    frame.sessions[i].data.status = if k == 0 { "Error" } else { "Idle" }.into();
                }
                s.show(Arc::new(frame));
            }),
            // Resuming shows an agent and processes that came, and others that went.
            ("churn", |s| {
                demo_scene(s);
                let mut frame = (*s.frame).clone();
                frame.sessions.remove(0);
                let mut agent = frame.sessions[1].clone();
                (agent.id, agent.project) = ("new".into(), "newcomer".into());
                frame.sessions.push(agent);
                let host = |pid: u32| frame.hosts.iter().position(|h| h.pid == pid);
                let (open, idle) = (frame.sessions[0].pid, frame.sessions[2].pid);
                if let (Some(open), Some(idle)) = (host(open), host(idle)) {
                    frame.hosts[open].members.truncate(2);
                    frame.hosts[idle].members.push(crate::sampler::Member {
                        pid: 9,
                        depth: 1,
                        name: "git".into(),
                        cpu: 9.0,
                        ..Default::default()
                    });
                }
                s.paused = true;
                s.incoming = Some(Arc::new(frame));
            }),
            ("tree", |s| {
                demo_scene(s);
                s.inspect = true;
                s.detail = Detail::Tree;
            }),
            ("tasks", |s| {
                demo_scene(s);
                s.inspect = true;
                s.detail = Detail::Tasks;
            }),
            ("monitor", |s| {
                demo_scene(s);
                s.mode(false);
            }),
            ("activity", |s| {
                demo_scene(s);
                s.show_view(View::Activity);
                s.detail = Detail::Files;
            }),
            ("processes", |s| {
                demo_scene(s);
                s.show_view(View::Processes);
            }),
            ("live", |s| {
                s.connected = true;
                let mut sampler = Sampler::new();
                sampler.sample();
                std::thread::sleep(Duration::from_millis(400));
                s.show(Arc::new(sampler.sample()));
                s.selection = s.order.first().cloned().unwrap_or_default();
            }),
            ("files", |s| {
                demo_scene(s);
                s.inspect = true;
                s.detail = Detail::Files;
            }),
        ],
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(
            "Agenttop — AI Agent Monitor",
            (1320.0, 850.0),
            State::new,
            view,
        )
    })
    .ambient_fps(60.0)
    .unfocused_fps(30.0)
    .run();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animation_reacts_to_work_and_ignores_repeated_samples() {
        let mut s = State::new();
        let mut f = demo::frames().pop().unwrap();
        s.show(Arc::new(f.clone()));
        s.select(f.sessions[1].id.clone());
        assert_eq!(s.pulse_until, PULSE_SECONDS);
        s.clock = 3.0;
        f.at += 3;
        s.show(Arc::new(f.clone()));
        assert!(s.pulse_until < s.clock);
        f.sessions[1].data.tasks[2].status = "Done";
        s.show(Arc::new(f));
        assert_eq!(s.pulse_until, 3.0 + PULSE_SECONDS);
    }

    #[test]
    fn ended_agents_are_flagged_until_opened() {
        let mut s = State::new();
        let mut f = demo::frames().pop().unwrap();
        let id = |i: usize| f.sessions[i].id.clone();
        let (open, other) = (id(1), id(0));
        assert_eq!(f.sessions[0].data.status, "Working");
        s.show(Arc::new(f.clone()));
        s.select(open.clone());
        f.sessions[0].data.status = "Error".into();
        f.sessions[1].data.status = "Idle".into();
        s.show(Arc::new(f.clone()));
        assert_eq!(s.alerts.get(&other), Some(&true));
        assert!(!s.alerts.contains_key(&open));
        s.select(other);
        assert!(s.alerts.is_empty());
    }

    #[test]
    fn a_new_process_on_any_agent_makes_room() {
        let mut s = State::new();
        let mut f = demo::frames().pop().unwrap();
        s.show(Arc::new(f.clone()));
        assert_eq!(s.stirred(), 0.0);
        s.stir = Stir::Done;
        s.show(Arc::new(f.clone()));
        assert_eq!(s.stirred(), 1.0);
        f.hosts[3].members.push(crate::sampler::Member {
            pid: 9,
            depth: 1,
            name: "git".into(),
            ..Default::default()
        });
        s.show(Arc::new(f.clone()));
        assert_eq!(s.stirred(), 0.0);
    }

    #[test]
    fn selection_scopes_tasks_to_the_session() {
        let mut s = State::new();
        demo_scene(&mut s);
        assert_eq!(s.selected_session().unwrap().subagents.len(), 2);
        s.select(s.order[0].clone());
        assert!(s.selected_session().unwrap().data.tasks.is_empty());
        s.mode(false);
        assert!(s.selected_session().unwrap().subagents.is_empty());
    }
}
