//! Read-only local agent sampler: one `Frame` per second.

mod children;
pub mod discover;
pub mod log;
pub mod procs;
pub mod redact;
mod title;
pub use children::Subagent;
pub use title::is_launcher;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use self::discover::{CodexHost, RolloutIndex, claude_dir, codex_dir};
use self::log::{Action, Event, Log, LogData};
use self::procs::{Proc, Table, groups};
use self::redact::{display_argv, display_command, is_shell, possible_writes, shell_script};

#[derive(Clone, Debug, Default, Serialize)]
pub struct Member {
    pub pid: u32,
    pub depth: u32,
    pub name: String,
    /// The tool a runtime or launcher runs, when its arguments name one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub cpu: f32,
    pub rss: u64,
}

impl Member {
    pub fn label(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.name)
    }
}

/// One agent process group.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Host {
    pub pid: u32,
    pub agent: String,
    pub cwd: String,
    pub start: i64,
    pub origin: String,
    pub server: bool,
    pub cpu: f32,
    pub rss: u64,
    pub members: Vec<Member>,
    pub live: Vec<Action>,
    pub count: usize,
}

/// One session: a transcript, or a process with none.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Session {
    #[serde(flatten)]
    pub data: LogData,
    pub subagents: Vec<Subagent>,
    pub agent: String,
    pub pid: u32,
    pub id: String,
    pub project: String,
    pub events: Vec<Event>,
    pub actions: Vec<Action>,
    pub live: Vec<Action>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Frame {
    pub at: i64,
    pub home: String,
    pub hosts: Vec<Host>,
    pub sessions: Vec<Session>,
    pub cpu: Option<f32>,
    pub rss: u64,
    pub cores: usize,
}

pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// Project label for a working directory: its last component, or `~` for home.
pub fn project_name(cwd: &str, home: &str) -> String {
    if discover::same_path(cwd, home) {
        return "~".into();
    }
    let trimmed = cwd.trim_end_matches(['/', '\\']);
    let name = trimmed.rsplit(['/', '\\']).next().unwrap_or("");
    let mut project = if name.is_empty() || name.ends_with(':') && trimmed.len() <= 3 {
        trimmed.to_string()
    } else {
        name.to_string()
    };
    if project.is_empty() {
        project = "/".into();
    }
    if cwd.replace('\\', "/").contains("/.t3/scratch/") {
        project = format!(
            "Scratch · {}",
            project.rsplit('-').next().unwrap_or(&project)
        );
    }
    project
}

/// Claude Code's persistent Bash tool shell reads each command from standard input, so its
/// own arguments are plumbing: the command is the process it starts.
fn is_stdin_shell(script: &str) -> bool {
    script.contains("__claude_line") || script.contains("__CLAUDE_MARK_PATH")
}

enum Sampled {
    Command(Action),
    /// A shell whose children are the commands.
    Wrapper,
    Nothing,
}

/// Which shells carry an agent's own commands. Claude Code runs its Bash tool in a POSIX
/// shell (Git Bash on Windows); `cmd /c` children of Claude are MCP server launchers.
fn command_shell(agent: &str, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if agent == "Claude" {
        redact::POSIX_SHELLS.contains(&lower.as_str())
    } else {
        is_shell(name)
    }
}

/// A live command: a shell's script, a command Codex launched directly (it carries the
/// thread tag), or a child of a stdin-fed shell.
fn shell_sample(
    agent: &str,
    proc: &Proc,
    details: Option<&procs::Details>,
    direct_codex: bool,
    wrapped: bool,
) -> Sampled {
    let shell = command_shell(agent, &proc.name);
    // Windows attaches a console host to every console program; it is never a command.
    if proc.name.eq_ignore_ascii_case("conhost") || (!shell && !direct_codex && !wrapped) {
        return Sampled::Nothing;
    }
    let Some(d) = details else {
        return Sampled::Nothing;
    };
    let Some(cwd) = d.cwd.as_ref().map(|c| c.to_string_lossy().into_owned()) else {
        return Sampled::Nothing;
    };
    let cmd = if shell {
        match shell_script(&d.argv) {
            Some(script) if is_stdin_shell(&script) => return Sampled::Wrapper,
            Some(script) => display_command(&script),
            None => return Sampled::Nothing,
        }
    } else if wrapped || !d.thread.is_empty() {
        display_argv(&d.argv)
    } else {
        // A Codex child without its thread tag is a helper, not a command.
        return Sampled::Nothing;
    };
    if cmd.is_empty() {
        return Sampled::Nothing;
    }
    Sampled::Command(Action {
        files: possible_writes(&cmd),
        command: cmd,
        cwd,
        at: proc.start as i64,
        seq: -(proc.pid as i64),
        outcome: "Running".into(),
        pid: Some(proc.pid),
        thread: d.thread.clone(),
        ..Action::default()
    })
}

/// `app-server`, `exec-server` and `mcp-server` subcommands serve clients rather than run a
/// session of their own.
fn server_role(argv: &[String]) -> (bool, bool) {
    let at = argv.iter().skip(1).position(|a| a == "app-server");
    let server = at.is_some()
        || argv
            .iter()
            .skip(1)
            .any(|a| a == "exec-server" || a == "mcp-server");
    let daemon = at.is_some_and(|i| argv.get(i + 2).is_some_and(|a| a == "daemon"));
    (server, daemon)
}

#[derive(Clone)]
struct HostSample {
    hosts: Vec<Host>,
    argv: Vec<Vec<String>>,
}

pub struct Sampler {
    previous: Option<HostSample>,
    table: Table,
    logs: HashMap<PathBuf, Log>,
    rollouts: RolloutIndex,
    children: children::Index,
    home: PathBuf,
    claude: PathBuf,
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

impl Sampler {
    pub fn new() -> Sampler {
        let home = std::env::home_dir().unwrap_or_default();
        Sampler::with_dirs(home.clone(), claude_dir(&home), codex_dir(&home))
    }

    pub fn with_dirs(home: PathBuf, claude: PathBuf, codex: PathBuf) -> Sampler {
        Sampler {
            previous: None,
            table: Table::new(),
            children: Default::default(),
            logs: HashMap::new(),
            rollouts: RolloutIndex::new(&codex),
            home,
            claude,
        }
    }

    fn sample_hosts(&mut self) -> HostSample {
        let table = self.table.sample();
        let families = groups(&table);
        let rows = &table;
        let wanted: Vec<u32> = families
            .iter()
            .flat_map(|(pid, family)| {
                let agent = rows[pid].agent.unwrap_or("");
                std::iter::once(*pid).chain(family.iter().filter_map(move |(child, depth)| {
                    let p = &rows[child];
                    let direct = agent == "Codex" && *depth == 1;
                    let under_shell = rows
                        .get(&p.parent)
                        .is_some_and(|q| command_shell(agent, &q.name));
                    (command_shell(agent, &p.name) || direct || under_shell).then_some(*child)
                }))
            })
            .collect();
        let details = self.table.details(&wanted);

        let mut hosts: Vec<Host> = Vec::new();
        let mut host_argv: Vec<Vec<String>> = Vec::new();
        for (pid, family) in &families {
            let p = &rows[pid];
            let Some(cwd) = details.get(pid).and_then(|d| d.cwd.as_ref()) else {
                continue;
            };
            let argv = details
                .get(pid)
                .map(|d| d.argv.clone())
                .filter(|a| !a.is_empty())
                .unwrap_or_else(|| p.argv.clone());
            let agent = p.agent.unwrap_or("");
            let mut members = Vec::new();
            let mut live = Vec::new();
            let mut wrappers: Vec<u32> = Vec::new();
            for (child, depth) in family {
                let proc = &rows[child];
                let wrapped = wrappers.contains(&proc.parent);
                match shell_sample(
                    agent,
                    proc,
                    details.get(child),
                    agent == "Codex" && *depth == 1,
                    wrapped,
                ) {
                    Sampled::Command(action) => live.push(action),
                    Sampled::Wrapper => wrappers.push(*child),
                    Sampled::Nothing => {}
                }
                members.push(Member {
                    pid: *child,
                    depth: *depth,
                    name: proc.name.clone(),
                    title: proc.title.clone(),
                    cpu: round1(proc.cpu),
                    rss: proc.rss,
                });
            }
            let t3 = rows.get(&p.parent).is_some_and(|q| q.name == "t3");
            let (server, daemon) = server_role(&argv);
            let tty = discover::terminal(*pid);
            let origin = if daemon {
                "Daemon".to_string()
            } else if t3 {
                "T3 Code".into()
            } else if !tty.is_empty() {
                tty
            } else if server {
                "App server".into()
            } else {
                "CLI".into()
            };
            hosts.push(Host {
                pid: *pid,
                agent: agent.into(),
                cwd: cwd.to_string_lossy().into_owned(),
                start: p.start as i64,
                origin,
                server,
                cpu: round1(members.iter().map(|m| m.cpu).sum()),
                rss: members.iter().map(|m| m.rss).sum(),
                members,
                live,
                count: 0,
            });
            host_argv.push(argv);
        }

        HostSample {
            hosts,
            argv: host_argv,
        }
    }

    pub fn sample(&mut self) -> Frame {
        let snapshot = self.sample_hosts();
        self.sessions(snapshot)
    }

    // The Windows process snapshot is costly. After the first CPU delta,
    // reuse one clean host sample for one tick, still tailing logs every tick.
    pub fn tick(&mut self) -> Frame {
        let snapshot = self.previous.take().unwrap_or_else(|| {
            let fresh = self.sample_hosts();
            if cfg!(windows) && self.table.has_cpu() {
                self.previous = Some(fresh.clone());
            }
            fresh
        });
        self.sessions(snapshot)
    }

    fn sessions(&mut self, snapshot: HostSample) -> Frame {
        let HostSample {
            mut hosts,
            argv: host_argv,
        } = snapshot;
        self.children.begin();
        let has_cpu = self.table.has_cpu();
        let home = self.home.to_string_lossy().into_owned();
        let now = now();
        // Transcripts for each host. Where the OS lists no open files, match Codex rollouts.
        let open: Vec<Option<Vec<PathBuf>>> = hosts
            .iter()
            .map(|h| {
                if matches!(h.agent.as_str(), "Claude" | "Codex") {
                    discover::open_jsonl(h.pid)
                } else {
                    None
                }
            })
            .collect();
        let codex_waiting: Vec<CodexHost> = hosts
            .iter()
            .zip(&open)
            .filter(|(h, o)| h.agent == "Codex" && o.is_none())
            .map(|(h, _)| CodexHost {
                pid: h.pid,
                start: h.start as f64,
                cwd: h.cwd.clone(),
                server: h.server,
            })
            .collect();
        let matched = self.rollouts.assign(&codex_waiting, now);

        let mut logs: HashMap<PathBuf, Log> = HashMap::new();
        let mut items: Vec<Session> = Vec::new();
        for (i, host) in hosts.iter_mut().enumerate() {
            let (paths, cwd) = match host.agent.as_str() {
                "Codex" => {
                    let paths = match &open[i] {
                        Some(files) => files
                            .iter()
                            .filter(|f| {
                                f.file_name()
                                    .is_some_and(|n| n.to_string_lossy().starts_with("rollout-"))
                            })
                            .cloned()
                            .collect(),
                        None => matched.get(&host.pid).cloned().unwrap_or_default(),
                    };
                    (paths, host.cwd.clone())
                }
                "Claude" => discover::claude_sessions(
                    &self.claude,
                    host.pid,
                    host.start as f64,
                    &host.cwd,
                    &host_argv[i],
                    open[i].as_deref(),
                ),
                _ => (Vec::new(), host.cwd.clone()),
            };
            let mut paths = paths;
            paths.sort();
            for path in paths {
                if logs.contains_key(&path) {
                    continue;
                }
                let mut log = self.logs.remove(&path).unwrap_or_default();
                let Ok(snap) = log.read(&path) else { continue };
                logs.insert(path.clone(), log);
                let mut data = snap.data;
                if data.cwd.is_empty() {
                    data.cwd = cwd.clone();
                }
                if data.origin == "codex-tui" {
                    data.origin = "Codex CLI".into();
                }
                if data.origin.is_empty() {
                    data.origin = host.origin.clone();
                }
                if data.sid.is_empty() {
                    data.sid = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                }
                if data.status == "Working" && now - data.last as f64 > 300.0 {
                    data.status = "Quiet".into();
                }
                items.push(Session {
                    subagents: if host.agent == "Claude" {
                        self.children.scan(&path, now)
                    } else {
                        vec![]
                    },
                    data,
                    agent: host.agent.clone(),
                    pid: host.pid,
                    events: snap.events,
                    actions: snap.actions,
                    ..Session::default()
                });
                host.count += 1;
            }
        }
        // Connected terminal clients have no transcript of their own. Keep their resources in
        // hosts without inventing a second session for the same project.
        for h in &hosts {
            if h.count > 0 || h.server {
                continue;
            }
            if h.agent == "Codex"
                && h.origin.starts_with("pts/")
                && items
                    .iter()
                    .any(|s| s.data.cwd == h.cwd && s.data.origin == "Codex CLI")
            {
                continue;
            }
            items.push(Session {
                data: LogData {
                    cwd: h.cwd.clone(),
                    origin: h.origin.clone(),
                    status: "Running".into(),
                    ..LogData::default()
                },
                agent: h.agent.clone(),
                pid: h.pid,
                ..Session::default()
            });
        }
        self.logs = logs;

        let by_pid: HashMap<u32, &Host> = hosts.iter().map(|h| (h.pid, h)).collect();
        for d in &mut items {
            let host = by_pid[&d.pid];
            d.live = host
                .live
                .iter()
                .filter(|a| {
                    if !a.thread.is_empty() && d.agent == "Codex" {
                        a.thread == d.data.sid
                    } else {
                        host.count <= 1
                    }
                })
                .cloned()
                .collect();
            if !d.live.is_empty() {
                let commands: Vec<&str> = d.live.iter().map(|a| a.command.as_str()).collect();
                d.actions.retain(|a| {
                    !(a.outcome == "Requested" && commands.contains(&a.command.as_str()))
                });
                d.data.status = "Working".into();
                d.data.last = d
                    .data
                    .last
                    .max(d.live.iter().map(|a| a.at).max().unwrap_or(0));
            }
            d.id = if d.data.sid.is_empty() {
                d.pid.to_string()
            } else {
                d.data.sid.clone()
            };
            d.project = project_name(&d.data.cwd, &home);
        }
        children::link(&mut items);
        items.sort_by(|a, b| {
            (a.data.status != "Working", -a.data.last, &a.id).cmp(&(
                b.data.status != "Working",
                -b.data.last,
                &b.id,
            ))
        });
        hosts.sort_by_key(|h| std::cmp::Reverse(h.rss));
        Frame {
            at: now as i64,
            home,
            cpu: has_cpu.then(|| round1(hosts.iter().map(|h| h.cpu).sum())),
            rss: hosts.iter().map(|h| h.rss).sum(),
            cores: std::thread::available_parallelism().map_or(1, |n| n.get()),
            hosts,
            sessions: items,
        }
    }
}

fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

/// `~/x` for paths under home; `—` for none.
pub fn short_path(path: &str, home: &str) -> String {
    if path.is_empty() {
        return "—".into();
    }
    if !home.is_empty() {
        let starts = if cfg!(windows) {
            path.len() >= home.len()
                && path.is_char_boundary(home.len())
                && path[..home.len()].eq_ignore_ascii_case(home)
        } else {
            path.starts_with(home)
        };
        if starts {
            let rest = &path[home.len()..];
            if rest.is_empty() || rest.starts_with(['/', '\\']) {
                return format!("~{rest}");
            }
        }
    }
    path.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_names() {
        assert_eq!(project_name("/home/me", "/home/me"), "~");
        assert_eq!(project_name("/home/me/src/app/", "/home/me"), "app");
        assert_eq!(project_name("/", "/home/me"), "/");
        assert_eq!(
            project_name("/x/.t3/scratch/job-42", "/home/me"),
            "Scratch · 42"
        );
        assert_eq!(short_path("/home/me/a", "/home/me"), "~/a");
        assert_eq!(short_path("/home/mex", "/home/me"), "/home/mex");
    }
}
