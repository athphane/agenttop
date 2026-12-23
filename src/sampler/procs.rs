//! This user's process table, agent detection and process grouping.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use sysinfo::{
    CpuRefreshKind, Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind,
};

use super::redact::exe_name;
use super::title::{is_launcher, title};

pub const PROVIDERS: &[(&str, &str)] = &[
    ("codex", "Codex"),
    ("claude", "Claude"),
    ("claude-code", "Claude"),
    ("gemini", "Gemini"),
    ("opencode", "OpenCode"),
    ("aider", "Aider"),
    ("cursor-agent", "Cursor"),
    ("copilot", "Copilot"),
];

const RUNTIMES: &[&str] = &["node", "nodejs", "bun", "deno"];

fn provider_for(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    PROVIDERS.iter().find(|(k, _)| *k == lower).map(|(_, v)| *v)
}

#[derive(Clone, Debug, Default)]
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    /// Executable name without a `.exe` suffix.
    pub name: String,
    /// The tool a launcher runs.
    pub title: Option<String>,
    /// Start time, seconds since the epoch.
    pub start: f64,
    /// CPU since the last sample; 100 is one busy logical CPU.
    pub cpu: f32,
    pub rss: u64,
    pub agent: Option<&'static str>,
    pub argv: Vec<String>,
}

/// Which agent an executable and its arguments are, if any.
pub fn provider(name: &str, argv: &[String]) -> Option<&'static str> {
    // Desktop apps of the same name (Electron main and helper processes) are not agents.
    if argv.iter().skip(1).any(|a| a.starts_with("--type=")) {
        return None;
    }
    let path = argv
        .first()
        .map(|a| a.replace('\\', "/").to_ascii_lowercase())
        .unwrap_or_default();
    if [
        "/windowsapps/claude_",
        "/claude.app/contents/macos/",
        "/anthropicclaude/",
    ]
    .iter()
    .any(|d| path.contains(d))
    {
        return None;
    }
    let exe = argv
        .first()
        .map_or(name, |a| exe_name(a))
        .to_ascii_lowercase();
    if RUNTIMES.contains(&exe.as_str()) || exe.starts_with("python") {
        let script = argv
            .get(1)
            .map(|s| s.replace('\\', "/"))
            .unwrap_or_default();
        if script.contains("@anthropic-ai/claude-code/") {
            return Some("Claude");
        }
        if script.contains("@google/gemini-cli/") {
            return Some("Gemini");
        }
        if script.contains("@openai/codex/") {
            return Some("Codex");
        }
        let stem = exe_name(&script);
        let stem = stem.rsplit_once('.').map_or(stem, |(s, _)| s);
        return provider_for(stem);
    }
    // A renamed argv[0] (Claude Code runs ripgrep as `rg`) wins over the executable name.
    if argv.is_empty() {
        provider_for(name)
    } else {
        provider_for(&exe)
    }
}

fn may_be_agent(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    provider_for(&lower).is_some()
        || ["node", "bun", "python", "mainthread", "deno"]
            .iter()
            .any(|p| lower.starts_with(p))
}

fn os_strings(items: &[std::ffi::OsString], limit: usize) -> Vec<String> {
    items
        .iter()
        .take(limit)
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

/// Reads the process table with `sysinfo`, which works on Linux, macOS and Windows.
pub struct Table {
    sys: System,
    me: Pid,
    uid: Option<sysinfo::Uid>,
    samples: u32,
}

impl Table {
    pub fn new() -> Table {
        let me = sysinfo::get_current_pid().unwrap_or(Pid::from_u32(0));
        let mut sys = System::new().expect("process table");
        let own = ProcessRefreshKind::nothing()
            .without_tasks()
            .with_user(UpdateKind::Always);
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[me]), true, own);
        // Windows scales process usage by the length of this list; empty means always 0%.
        sys.refresh_cpu_list(CpuRefreshKind::nothing());
        let uid = sys.process(me).and_then(|p| p.user_id()).cloned();
        Table {
            sys,
            me,
            uid,
            samples: 0,
        }
    }

    /// Whether CPU figures have a previous sample to compare with.
    pub fn has_cpu(&self) -> bool {
        self.samples > 1
    }

    /// One pass over this user's live processes.
    pub fn sample(&mut self) -> HashMap<u32, Proc> {
        let kind = ProcessRefreshKind::nothing()
            .without_tasks()
            .with_cpu()
            .with_memory()
            .with_user(UpdateKind::OnlyIfNotSet)
            .with_cmd(UpdateKind::OnlyIfNotSet);
        self.sys
            .refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        self.samples += 1;
        let mut rows = HashMap::new();
        for (pid, p) in self.sys.processes() {
            if *pid == self.me || matches!(p.status(), ProcessStatus::Zombie | ProcessStatus::Dead)
            {
                continue;
            }
            if self.uid.is_some() && p.user_id() != self.uid.as_ref() {
                continue;
            }
            let name = exe_name(&p.name().to_string_lossy()).to_string();
            if name.eq_ignore_ascii_case("agenttop") {
                continue;
            }
            let mut row = Proc {
                pid: pid.as_u32(),
                parent: p.parent().map_or(0, Pid::as_u32),
                start: p.start_time() as f64,
                cpu: if self.has_cpu() { p.cpu_usage() } else { 0.0 },
                rss: p.memory(),
                name,
                ..Proc::default()
            };
            if may_be_agent(&row.name) {
                row.argv = os_strings(p.cmd(), 16);
                row.agent = provider(&row.name, &row.argv);
            }
            if row.agent.is_none() && is_launcher(&row.name) {
                row.title = title(&row.name, &os_strings(p.cmd(), 16));
            }
            rows.insert(row.pid, row);
        }
        drop_stale_parents(&mut rows);
        rows
    }

    /// Current directory, environment and full arguments for a few processes.
    pub fn details(&mut self, pids: &[u32]) -> HashMap<u32, Details> {
        if pids.is_empty() {
            return HashMap::new();
        }
        let ids: Vec<Pid> = pids.iter().map(|p| Pid::from_u32(*p)).collect();
        // On Windows command lines and inherited thread tags are launch data.
        // Still refresh cwd, which a running shell can change.
        let launch = if cfg!(windows) {
            UpdateKind::OnlyIfNotSet
        } else {
            UpdateKind::Always
        };
        let kind = ProcessRefreshKind::nothing()
            .without_tasks()
            .with_cwd(UpdateKind::Always)
            .with_environ(launch)
            .with_cmd(launch);
        self.sys
            .refresh_processes_specifics(ProcessesToUpdate::Some(&ids), false, kind);
        let mut out = HashMap::new();
        for pid in ids {
            let Some(p) = self.sys.process(pid) else {
                continue;
            };
            let thread = p.environ().iter().find_map(|e| {
                let e = e.to_string_lossy();
                e.strip_prefix("CODEX_THREAD_ID=").map(str::to_string)
            });
            out.insert(
                pid.as_u32(),
                Details {
                    cwd: p.cwd().map(PathBuf::from),
                    argv: os_strings(p.cmd(), 4096),
                    thread: thread.unwrap_or_default(),
                },
            );
        }
        out
    }
}

/// Windows keeps the parent id of a process whose parent has exited, and may give that id to a
/// new process. A parent that started after its child is such a stranger.
fn drop_stale_parents(rows: &mut HashMap<u32, Proc>) {
    let starts: HashMap<u32, f64> = rows.iter().map(|(pid, p)| (*pid, p.start)).collect();
    for p in rows.values_mut() {
        if starts.get(&p.parent).is_some_and(|at| *at > p.start) {
            p.parent = 0;
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Details {
    pub cwd: Option<PathBuf>,
    pub argv: Vec<String>,
    pub thread: String,
}

/// Agent process groups: each agent with its non-agent descendants, depth-first.
/// A runtime wrapper (`node`, `bun`) of the same agent joins its child's group.
pub fn groups(rows: &HashMap<u32, Proc>) -> Vec<(u32, Vec<(u32, u32)>)> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut agents: BTreeMap<u32, &str> = BTreeMap::new();
    let mut pids: Vec<&u32> = rows.keys().collect();
    pids.sort_unstable();
    for pid in pids {
        let p = &rows[pid];
        children.entry(p.parent).or_default().push(*pid);
        if let Some(agent) = p.agent {
            agents.insert(*pid, agent);
        }
    }
    let mut wrappers: HashSet<u32> = agents
        .iter()
        .filter_map(|(pid, agent)| {
            let parent = rows[pid].parent;
            let same = agents.get(&parent) == Some(agent);
            let runtime = rows
                .get(&parent)
                .is_some_and(|p| matches!(p.name.as_str(), "node" | "bun" | "MainThread"));
            (same && runtime).then_some(parent)
        })
        .collect();
    // Stable sibling order keeps process branches in place across samples.
    for kids in children.values_mut() {
        kids.sort_unstable_by(|a, b| b.cmp(a));
    }
    let mut out = Vec::new();
    let leads: Vec<u32> = agents
        .keys()
        .copied()
        .filter(|pid| !wrappers.contains(pid))
        .collect();
    for pid in leads {
        let mut family = Vec::new();
        let mut stack = vec![(pid, 0u32)];
        while let Some((child, depth)) = stack.pop() {
            family.push((child, depth));
            if let Some(kids) = children.get(&child) {
                stack.extend(
                    kids.iter()
                        .filter(|c| !agents.contains_key(c))
                        .map(|c| (*c, depth + 1)),
                );
            }
        }
        let parent = rows[&pid].parent;
        if wrappers.remove(&parent) {
            family.push((parent, 0));
        }
        out.push((pid, family));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_reused_pid_is_not_a_parent() {
        let row = |pid, parent, start| Proc {
            pid,
            parent,
            start,
            ..Proc::default()
        };
        let mut rows: HashMap<u32, Proc> = [row(1, 0, 50.0), row(2, 1, 10.0), row(3, 1, 50.0)]
            .into_iter()
            .map(|p| (p.pid, p))
            .collect();
        drop_stale_parents(&mut rows);
        assert_eq!((rows[&2].parent, rows[&3].parent), (0, 1));
    }

    #[test]
    fn providers_from_names_and_scripts() {
        assert_eq!(
            provider(
                "node",
                &argv(&["node", "/app/@anthropic-ai/claude-code/cli.js"])
            ),
            Some("Claude")
        );
        assert_eq!(
            provider(
                "node",
                &argv(&[
                    "C:\\nodejs\\node.exe",
                    "C:\\npm\\node_modules\\@openai\\codex\\bin\\codex.js"
                ])
            ),
            Some("Codex")
        );
        assert_eq!(
            provider("node", &argv(&["node", "/work/test.js", "codex"])),
            None
        );
        assert_eq!(
            provider("codex-code-mode", &argv(&["codex-code-mode-host"])),
            None
        );
        assert_eq!(
            provider("claude", &argv(&["C:\\Users\\me\\.local\\bin\\claude.exe"])),
            Some("Claude")
        );
        assert_eq!(
            provider("claude", &argv(&["rg", "--ant-search-server"])),
            None
        );
        assert_eq!(
            provider(
                "claude",
                &argv(&["C:\\Program Files\\WindowsApps\\Claude_1_x64\\app\\claude.exe"])
            ),
            None
        );
        assert_eq!(
            provider(
                "Claude",
                &argv(&[
                    "/Applications/Claude.app/Contents/MacOS/Claude",
                    "--type=gpu-process"
                ])
            ),
            None
        );
    }

    #[test]
    fn grouping_merges_wrappers_and_stops_at_agents() {
        let rows: HashMap<u32, Proc> = [
            (1, 0, "node", Some("Codex")),
            (2, 1, "codex", Some("Codex")),
            (3, 2, "helper", None),
            (4, 3, "claude", Some("Claude")),
            (5, 4, "bash", None),
            (6, 0, "firefox", None),
        ]
        .into_iter()
        .map(|(pid, parent, name, agent)| {
            (
                pid,
                Proc {
                    pid,
                    parent,
                    name: name.into(),
                    rss: 1,
                    agent,
                    ..Proc::default()
                },
            )
        })
        .collect();
        let g: HashMap<u32, Vec<(u32, u32)>> = groups(&rows).into_iter().collect();
        let mut keys: Vec<_> = g.keys().copied().collect();
        keys.sort();
        assert_eq!(keys, [2, 4]);
        let mut all: Vec<u32> = g.values().flatten().map(|(p, _)| *p).collect();
        all.sort();
        assert_eq!(all, [1, 2, 3, 4, 5]);
    }
}
