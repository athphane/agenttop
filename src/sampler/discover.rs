//! Which transcript files belong to which agent process.
//!
//! Linux and macOS list each agent's open `.jsonl` files. Windows has no cheap per-process
//! open-file list, so there Codex rollouts are matched by working directory and write time,
//! which is approximate. Claude Code writes a PID marker on every platform.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime};

use regex::Regex;

/// The Claude Code configuration directory (`CLAUDE_CONFIG_DIR`, else `~/.claude`).
pub fn claude_dir(home: &Path) -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".claude"))
}

/// The Codex home directory (`CODEX_HOME`, else `~/.codex`).
pub fn codex_dir(home: &Path) -> PathBuf {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".codex"))
}

/// Paths compare case-insensitively with either separator on Windows.
pub fn same_path(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        let norm = |s: &str| {
            s.trim_end_matches(['/', '\\'])
                .replace('/', "\\")
                .to_lowercase()
        };
        norm(a) == norm(b)
    } else {
        a.trim_end_matches('/') == b.trim_end_matches('/')
    }
}

/// `.jsonl` files a process has open, or `None` where the OS offers no such list.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn open_jsonl(pid: u32) -> Option<Vec<PathBuf>> {
    let dir = std::fs::read_dir(format!("/proc/{pid}/fd")).ok()?;
    Some(
        dir.flatten()
            .filter_map(|fd| std::fs::read_link(fd.path()).ok())
            .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
            .collect(),
    )
}

#[cfg(target_os = "macos")]
pub fn open_jsonl(pid: u32) -> Option<Vec<PathBuf>> {
    use libproc::libproc::bsd_info::BSDInfo;
    use libproc::libproc::file_info::{ListFDs, ProcFDType, pidfdinfo};
    use libproc::libproc::net_info::VnodeFdInfoWithPath;
    use libproc::libproc::proc_pid::{listpidinfo, pidinfo};
    let pid = pid as i32;
    let info = pidinfo::<BSDInfo>(pid, 0).ok()?;
    let fds = listpidinfo::<ListFDs>(pid, info.pbi_nfiles as usize).ok()?;
    Some(
        fds.iter()
            .filter(|fd| matches!(ProcFDType::from(fd.proc_fdtype), ProcFDType::VNode))
            .filter_map(|fd| pidfdinfo::<VnodeFdInfoWithPath>(pid, fd.proc_fd).ok())
            .map(|v| {
                let raw = &v.pvip.vip_path;
                let bytes: Vec<u8> = raw
                    .iter()
                    .take_while(|c| **c != 0)
                    .map(|c| *c as u8)
                    .collect();
                PathBuf::from(String::from_utf8_lossy(&bytes).into_owned())
            })
            .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
            .collect(),
    )
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos")))]
pub fn open_jsonl(_pid: u32) -> Option<Vec<PathBuf>> {
    None
}

/// The controlling terminal (`pts/3`) from standard input, where the OS shows it.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn terminal(pid: u32) -> String {
    std::fs::read_link(format!("/proc/{pid}/fd/0"))
        .ok()
        .and_then(|p| {
            p.to_str()
                .and_then(|s| s.strip_prefix("/dev/"))
                .filter(|s| s.starts_with("pts/"))
                .map(str::to_string)
        })
        .unwrap_or_default()
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn terminal(_pid: u32) -> String {
    String::new()
}

static SESSION_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\w-]{1,128}$").unwrap());
static NOT_ALNUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-zA-Z0-9]").unwrap());

fn modified(path: &Path) -> Option<f64> {
    let m = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(m.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs_f64())
}

/// Claude Code transcripts for one live process: open files, its PID marker, `--resume` ids.
pub fn claude_sessions(
    claude: &Path,
    pid: u32,
    start: f64,
    cwd: &str,
    argv: &[String],
    open: Option<&[PathBuf]>,
) -> (Vec<PathBuf>, String) {
    let mut paths: Vec<PathBuf> = open
        .unwrap_or_default()
        .iter()
        .filter(|p| p.components().any(|c| c.as_os_str() == "projects"))
        .cloned()
        .collect();
    let mut cwd = cwd.to_string();
    // Claude may close its transcript between writes. Use only a live PID's session ID.
    let mut ids = Vec::new();
    let marker = claude.join("sessions").join(format!("{pid}.json"));
    if modified(&marker).is_some_and(|m| m >= start - 2.0)
        && let Ok(bytes) = std::fs::read(&marker)
    {
        let bytes = &bytes[..bytes.len().min(65536)];
        if let Ok(meta) = serde_json::from_slice::<serde_json::Value>(bytes) {
            if let Some(id) = meta.get("sessionId").and_then(|v| v.as_str()) {
                ids.push(id.to_string());
            }
            if let Some(c) = meta
                .get("cwd")
                .and_then(|v| v.as_str())
                .filter(|c| !c.is_empty())
            {
                cwd = c.to_string();
            }
        }
    }
    for pair in argv.windows(2) {
        if matches!(pair[0].as_str(), "--session-id" | "--resume" | "-r") {
            ids.push(pair[1].clone());
        }
    }
    let folder = claude.join("projects");
    for sid in ids.iter().filter(|s| SESSION_ID.is_match(s)) {
        let path = folder
            .join(NOT_ALNUM.replace_all(&cwd, "-").as_ref())
            .join(format!("{sid}.jsonl"));
        if path.is_file() {
            paths.push(path);
        } else if let Ok(dirs) = std::fs::read_dir(&folder) {
            paths.extend(
                dirs.flatten()
                    .map(|d| d.path().join(format!("{sid}.jsonl")))
                    .filter(|p| p.is_file()),
            );
        }
    }
    paths.sort();
    paths.dedup();
    (paths, cwd)
}

/// A Codex process waiting for rollouts, for the write-time match.
pub struct CodexHost {
    pub pid: u32,
    pub start: f64,
    pub cwd: String,
    pub server: bool,
}

struct Rollout {
    path: PathBuf,
    modified: f64,
    created: f64,
    cwd: String,
}

/// Recent Codex rollouts, rescanned every few seconds, for platforms without open-file lists.
pub struct RolloutIndex {
    root: PathBuf,
    scanned: Option<Instant>,
    files: Vec<PathBuf>,
    meta: HashMap<PathBuf, (f64, String)>,
}

impl RolloutIndex {
    pub fn new(codex: &Path) -> RolloutIndex {
        RolloutIndex {
            root: codex.join("sessions"),
            scanned: None,
            files: Vec::new(),
            meta: HashMap::new(),
        }
    }

    fn rescan(&mut self) {
        if self
            .scanned
            .is_some_and(|t| t.elapsed() < Duration::from_secs(10))
        {
            return;
        }
        self.scanned = Some(Instant::now());
        self.files.clear();
        let mut stack = vec![self.root.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in entries.flatten() {
                let Ok(kind) = e.file_type() else { continue };
                let name = e.file_name();
                let name = name.to_string_lossy();
                if kind.is_dir() {
                    stack.push(e.path());
                } else if kind.is_file() && name.starts_with("rollout-") && name.ends_with(".jsonl")
                {
                    self.files.push(e.path());
                }
            }
        }
        self.meta.retain(|p, _| self.files.contains(p));
    }

    fn rollouts(&mut self, since: f64) -> Vec<Rollout> {
        self.rescan();
        let mut out = Vec::new();
        for path in &self.files {
            let Ok(m) = std::fs::metadata(path) else {
                continue;
            };
            let secs = |t: std::io::Result<SystemTime>| {
                t.ok()
                    .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                    .map_or(0.0, |d| d.as_secs_f64())
            };
            let modified = secs(m.modified());
            if modified < since {
                continue;
            }
            let created = secs(m.created());
            let entry = self
                .meta
                .entry(path.clone())
                .or_insert_with(|| (0.0, String::new()));
            if entry.0 != created || entry.1.is_empty() {
                *entry = (created, first_cwd(path));
            }
            out.push(Rollout {
                path: path.clone(),
                modified,
                created,
                cwd: entry.1.clone(),
            });
        }
        out
    }

    /// Assign rollouts written while each host ran: a CLI gets its directory's newest rollout,
    /// a server every recent rollout nobody else took.
    pub fn assign(&mut self, hosts: &[CodexHost], now: f64) -> HashMap<u32, Vec<PathBuf>> {
        let mut out: HashMap<u32, Vec<PathBuf>> = HashMap::new();
        let Some(oldest) = hosts.iter().map(|h| h.start).reduce(f64::min) else {
            return out;
        };
        let mut rollouts = self.rollouts(oldest - 2.0);
        rollouts.sort_by(|a, b| b.modified.total_cmp(&a.modified));
        let mut taken = vec![false; rollouts.len()];
        let mut clis: Vec<&CodexHost> = hosts.iter().filter(|h| !h.server).collect();
        clis.sort_by(|a, b| b.start.total_cmp(&a.start));
        for host in &clis {
            let found = rollouts.iter().enumerate().find(|(i, r)| {
                !taken[*i] && r.modified >= host.start - 2.0 && same_path(&r.cwd, &host.cwd)
                    // A newer CLI in the same folder owns rollouts created after it started.
                    && !clis.iter().any(|o| o.start > host.start && same_path(&o.cwd, &host.cwd) && r.created >= o.start - 2.0)
            });
            if let Some((i, r)) = found {
                taken[i] = true;
                out.entry(host.pid).or_default().push(r.path.clone());
            }
        }
        for host in hosts.iter().filter(|h| h.server) {
            for (i, r) in rollouts.iter().enumerate() {
                if !taken[i] && r.modified >= host.start - 2.0 && now - r.modified < 7200.0 {
                    taken[i] = true;
                    out.entry(host.pid).or_default().push(r.path.clone());
                }
            }
        }
        out
    }
}

/// The working directory in a rollout's `session_meta` record.
fn first_cwd(path: &Path) -> String {
    use std::io::{BufRead, BufReader, Read};
    let Ok(file) = std::fs::File::open(path) else {
        return String::new();
    };
    let mut line = Vec::new();
    if BufReader::new(file)
        .take(1 << 20)
        .read_until(b'\n', &mut line)
        .is_err()
    {
        return String::new();
    }
    serde_json::from_slice::<serde_json::Value>(&line)
        .ok()
        .and_then(|v| v.get("payload")?.get("cwd")?.as_str().map(str::to_string))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_compare_by_platform_rules() {
        assert!(same_path("/src/a/", "/src/a"));
        assert_eq!(same_path("C:\\Code\\X", "c:/code/x"), cfg!(windows));
    }
}
