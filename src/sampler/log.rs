//! Incremental reader for one Codex rollout or Claude Code transcript (JSON lines).
//!
//! Only identifiers, states, token counts, commands, file paths and clipped task labels are kept. Messages,
//! tool output, edit payloads and reasoning are never stored.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use serde::Serialize;
use serde_json::{Map, Value};

use super::redact::{
    FileInfo, change_files, display_value, file_info, is_falsy, local_path, patch_files,
    possible_writes, tool_name,
};

pub const MAX_TAIL: u64 = 4 * 1024 * 1024;
const MAX_EVENTS: usize = 60;
const MAX_ACTIONS: usize = 48;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Event {
    pub seq: u64,
    pub at: i64,
    pub text: String,
    pub kind: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Action {
    pub command: String,
    pub files: Vec<FileInfo>,
    pub cwd: String,
    pub at: i64,
    /// Sequence of the event this action belongs to; negative for a live sampled command.
    pub seq: i64,
    pub outcome: String,
    pub code: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// Codex thread tag of a live command, used to match it to a session on a shared server.
    #[serde(skip)]
    pub thread: String,
    #[serde(skip)]
    pub(crate) id: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LogData {
    pub tasks: Vec<Task>,
    pub parent: String,
    pub nickname: String,
    pub model: String,
    pub branch: String,
    pub origin: String,
    pub cwd: String,
    pub sid: String,
    pub status: String,
    pub last: i64,
    pub tokens: Option<i64>,
    pub input: Option<i64>,
    pub output: Option<i64>,
    pub cached: Option<i64>,
    pub context: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Task {
    pub id: usize,
    pub title: String,
    pub status: &'static str,
}

pub fn caption(raw: &str) -> String {
    super::redact::display_command(raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(160)
        .collect()
}

fn phase(v: &Value) -> &'static str {
    match s(v, "status") {
        "completed" => "Done",
        "in_progress" => "Working",
        _ => "Pending",
    }
}

impl LogData {
    pub fn done(&self) -> usize {
        self.tasks.iter().filter(|t| t.status == "Done").count()
    }
    fn plan(&mut self, name: &str, v: &Value) {
        let tasks = &mut self.tasks;
        if name.ends_with("wrap_up") || v["wrap_up"] == true {
            for t in tasks {
                t.status = "Done";
            }
            return;
        }
        if let Some(list) = ["items", "todos", "plan"]
            .iter()
            .find_map(|k| v[*k].as_array())
        {
            *tasks = list
                .iter()
                .enumerate()
                .filter_map(|(i, item)| {
                    let title = caption(&or_str(item, "content", s(item, "step")));
                    (!title.is_empty()).then(|| Task {
                        id: i + 1,
                        title,
                        status: phase(item),
                    })
                })
                .collect();
            return;
        }
        if name == "TaskCreate" {
            let title = caption(s(v, "subject"));
            if !title.is_empty() {
                tasks.push(Task {
                    id: tasks.last().map_or(1, |t| t.id + 1),
                    title,
                    status: phase(v),
                });
            }
            return;
        }
        if name == "TaskUpdate" {
            let Some(id) = v["taskId"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .or_else(|| v["taskId"].as_u64().map(|n| n as usize))
            else {
                return;
            };
            if v["status"] == "deleted" {
                tasks.retain(|t| t.id != id);
            } else if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
                if v["status"].is_string() {
                    t.status = phase(v);
                }
                if !s(v, "subject").is_empty() {
                    t.title = caption(s(v, "subject"));
                }
            }
            return;
        }
        if v["advance"] == true {
            if let Some(t) = tasks.iter_mut().find(|t| t.status == "Working") {
                t.status = "Done";
            }
            if let Some(t) = tasks.iter_mut().find(|t| t.status == "Pending") {
                t.status = "Working";
            }
        }
        for t in tasks {
            if v["done"]
                .as_array()
                .is_some_and(|ids| ids.iter().any(|id| id == t.id))
            {
                t.status = "Done";
            }
            if v["start"] == t.id {
                t.status = "Working";
            }
        }
    }
}

impl Default for LogData {
    fn default() -> Self {
        LogData {
            tasks: vec![],
            parent: String::new(),
            nickname: String::new(),
            model: String::new(),
            branch: String::new(),
            origin: String::new(),
            cwd: String::new(),
            sid: String::new(),
            status: "Unknown".into(),
            last: 0,
            tokens: None,
            input: None,
            output: None,
            cached: None,
            context: None,
            limit: None,
        }
    }
}

/// What one read of a transcript yields: newest events and actions first.
#[derive(Clone, Debug, Default)]
pub struct LogSnapshot {
    pub data: LogData,
    pub events: Vec<Event>,
    pub actions: Vec<Action>,
}

#[derive(Default)]
pub struct Log {
    pos: u64,
    identity: u64,
    pub data: LogData,
    pub events: VecDeque<Event>,
    calls: Vec<(String, String)>,
    pub actions: VecDeque<Action>,
    pending: VecDeque<(String, u64)>,
    sequence: u64,
    next_id: u64,
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn or_str(v: &Value, key: &str, fallback: &str) -> String {
    match v.get(key).and_then(Value::as_str) {
        Some(x) if !x.is_empty() => x.to_string(),
        _ => fallback.to_string(),
    }
}

fn int(v: Option<&Value>) -> Option<i64> {
    v.and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64)))
}

fn call_id(v: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|k| v.get(*k).filter(|x| !is_falsy(x)))
        .map(|x| match x {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default()
}

/// Seconds since the epoch for an ISO 8601 timestamp, 0 when missing or unreadable.
pub fn epoch(value: Option<&Value>) -> i64 {
    let Some(text) = value.and_then(Value::as_str) else {
        return 0;
    };
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(text) {
        return t.timestamp();
    }
    let naive = chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f")
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S%.f"));
    match naive {
        Ok(n) => n
            .and_local_timezone(chrono::Local)
            .earliest()
            .map_or(0, |t| t.timestamp()),
        Err(_) => 0,
    }
}

fn base_name(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
}

impl Log {
    pub fn new() -> Log {
        Log::default()
    }

    fn event(&mut self, when: i64, what: impl Into<String>, kind: &'static str, status: &str) {
        self.data.status = status.to_string();
        self.data.last = when;
        self.sequence += 1;
        if self.events.len() == MAX_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(Event {
            seq: self.sequence,
            at: when,
            text: what.into(),
            kind,
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn action(
        &mut self,
        when: i64,
        command: String,
        files: Vec<FileInfo>,
        cwd: &str,
        outcome: &str,
        code: Option<i64>,
        call: Option<String>,
    ) {
        if command.is_empty() && files.is_empty() {
            return;
        }
        let files = if files.is_empty() {
            possible_writes(&command)
        } else {
            files
        };
        let cwd = if cwd.is_empty() {
            self.data.cwd.clone()
        } else {
            cwd.to_string()
        };
        self.next_id += 1;
        let id = self.next_id;
        if self.actions.len() == MAX_ACTIONS {
            self.actions.pop_front();
        }
        self.actions.push_back(Action {
            command,
            files,
            cwd: local_path(&cwd),
            at: when,
            seq: self.sequence as i64,
            outcome: outcome.to_string(),
            code,
            pid: None,
            thread: String::new(),
            id,
        });
        if let Some(call) = call {
            self.pending.retain(|(c, _)| *c != call);
            self.pending.push_back((call, id));
            if self.pending.len() > 100 {
                self.pending.pop_front();
            }
        }
    }

    fn take_pending(&mut self, call: &str) -> Option<u64> {
        let at = self.pending.iter().position(|(c, _)| c == call)?;
        self.pending.remove(at).map(|(_, id)| id)
    }

    fn pending_action(&mut self, call: &str) -> Option<&mut Action> {
        let id = self.take_pending(call)?;
        self.actions.iter_mut().find(|a| a.id == id)
    }

    fn tool(&mut self, when: i64, tool: &Value, call: String) {
        let name = s(tool, "name");
        let mut args = tool
            .get("input")
            .filter(|v| !is_falsy(v))
            .or_else(|| tool.get("arguments"))
            .cloned()
            .unwrap_or(Value::Null);
        if name == "apply_patch" {
            if args.is_object() {
                args = args.get("patch").cloned().unwrap_or(Value::Null);
            }
            let files = args.as_str().map(patch_files).unwrap_or_default();
            self.action(
                when,
                String::new(),
                files,
                "",
                "Requested",
                None,
                Some(call),
            );
            return;
        }
        if matches!(
            name,
            "TodoWrite"
                | "update_plan"
                | "mcp__ccd_turn__update_plan"
                | "wrap_up"
                | "mcp__ccd_turn__wrap_up"
                | "TaskCreate"
                | "TaskUpdate"
        ) {
            if let Some(raw) = args.as_str() {
                args = serde_json::from_str(raw).unwrap_or_default();
            }
            self.data.plan(name, &args);
            return;
        }
        let shell = matches!(name, "Bash" | "exec_command" | "shell_command" | "shell");
        if !shell
            && !matches!(
                name,
                "Read" | "Edit" | "MultiEdit" | "Write" | "NotebookEdit"
            )
        {
            return;
        }
        if let Value::String(raw) = &args {
            match serde_json::from_str(raw) {
                Ok(v) => args = v,
                Err(_) => return,
            }
        }
        if !args.is_object() {
            return;
        }
        if shell {
            let cmd = args
                .get("command")
                .filter(|v| !is_falsy(v))
                .or_else(|| args.get("cmd"));
            let command = display_value(cmd);
            let cwd = or_str(&args, "workdir", s(&args, "cwd"));
            self.action(
                when,
                command,
                Vec::new(),
                &cwd,
                "Requested",
                None,
                Some(call),
            );
        } else {
            let path = or_str(&args, "file_path", s(&args, "notebook_path"));
            if !path.is_empty() {
                self.action(
                    when,
                    String::new(),
                    vec![file_info(&path, name, false)],
                    "",
                    "Requested",
                    None,
                    Some(call),
                );
            }
        }
    }

    fn complete(&mut self, when: i64, item: &Value) {
        let kind = s(item, "type");
        let call = call_id(item, &["id", "call_id"]);
        let code = int(item.get("exit_code"));
        let status = match item
            .get("status")
            .and_then(Value::as_str)
            .filter(|x| !x.is_empty())
        {
            Some(x) => x.to_string(),
            None if item.get("success").is_none_or(|v| !is_falsy(v)) => "completed".into(),
            None => "failed".into(),
        };
        let mut outcome = match status.as_str() {
            "completed" => "Completed",
            "failed" => "Failed",
            "declined" => "Declined",
            "inProgress" | "in_progress" => "Running",
            _ => "Returned",
        };
        if let Some(code) = code {
            outcome = if code != 0 { "Failed" } else { "Completed" };
        }
        let (cmd, files, label);
        match kind {
            "CommandExecution" | "command_execution" | "exec_command_end" => {
                cmd = display_value(item.get("command"));
                if cmd.is_empty() {
                    return;
                }
                let first: String = cmd.lines().next().unwrap_or("").chars().take(96).collect();
                label = format!("Shell · {first}");
                files = Vec::new();
            }
            "FileChange" | "file_change" | "patch_apply_end" => {
                files = change_files(item.get("changes").unwrap_or(&Value::Null));
                let Some(first) = files.first() else { return };
                label = format!("{} · {}", first.operation, base_name(&first.path));
                cmd = String::new();
            }
            _ => return,
        }
        self.event(
            when,
            label,
            if outcome == "Failed" { "error" } else { "tool" },
            "Working",
        );
        if let Some(id) = self.take_pending(&call) {
            self.actions.retain(|a| a.id != id);
        }
        let cwd = local_path(s(item, "cwd"));
        self.action(when, cmd, files, &cwd, outcome, code, None);
    }

    /// Ingest one record (a JSON object; anything else is ignored).
    pub fn ingest(&mut self, obj: &Value) {
        if !obj.is_object() {
            return;
        }
        let t = s(obj, "type");
        let when = epoch(obj.get("timestamp"));
        let empty = Value::Object(Map::new());
        let p = obj
            .get("payload")
            .filter(|v| v.is_object())
            .unwrap_or(&empty);
        match t {
            "session_meta" => {
                let d = &mut self.data;
                d.sid = s(p, "id").to_string();
                d.cwd = s(p, "cwd").to_string();
                d.origin = s(p, "originator").to_string();
                d.branch = p
                    .get("git")
                    .map(|g| s(g, "branch"))
                    .unwrap_or("")
                    .to_string();
                if s(p, "thread_source") == "guardian_review" {
                    d.origin = "Auto-review".into();
                } else if p
                    .get("source")
                    .and_then(Value::as_object)
                    .is_some_and(|m| m.contains_key("subagent"))
                {
                    d.origin = "Subagent".into();
                    let spawn = &p["source"]["subagent"]["thread_spawn"];
                    d.parent = s(spawn, "parent_thread_id").to_owned();
                    d.nickname = caption(s(spawn, "agent_nickname"));
                    if d.nickname.is_empty() {
                        d.nickname = caption(s(spawn, "agent_path"));
                    }
                }
            }
            "turn_context" | "token_usage_record" => {
                self.data.model = or_str(p, "model", &self.data.model);
            }
            "event_msg" => match s(p, "type") {
                "item_completed" | "exec_command_end" | "patch_apply_end" => {
                    let item = p.get("item").filter(|v| !is_falsy(v)).unwrap_or(p).clone();
                    self.complete(when, &item);
                }
                "token_count" => {
                    let info = p.get("info").cloned().unwrap_or(Value::Null);
                    let usage = info.get("total_token_usage").filter(|v| !is_falsy(v));
                    if let Some(u) = usage {
                        let d = &mut self.data;
                        d.tokens = int(u.get("total_tokens"));
                        d.input = int(u.get("input_tokens"));
                        d.output = int(u.get("output_tokens"));
                        d.cached = int(u.get("cached_input_tokens"));
                        d.context = int(info
                            .get("last_token_usage")
                            .and_then(|l| l.get("total_tokens")));
                        d.limit = int(info.get("model_context_window"));
                    }
                }
                "task_started" | "turn_started" => {
                    self.event(when, "Turn started", "start", "Working")
                }
                "task_complete" | "turn_complete" => {
                    self.event(when, "Turn completed", "done", "Idle")
                }
                "turn_aborted" => self.event(when, "Turn stopped", "stop", "Idle"),
                "error" => self.event(when, "Agent error", "error", "Error"),
                "context_compacted" => self.event(when, "Context compacted", "note", "Working"),
                _ => {}
            },
            "response_item" => match s(p, "type") {
                "function_call" | "custom_tool_call" => {
                    let name = tool_name(p);
                    if self.calls.len() > 256 {
                        self.calls.clear();
                    }
                    let call = call_id(p, &["call_id"]);
                    self.calls.retain(|(c, _)| *c != call);
                    self.calls.push((call.clone(), name.clone()));
                    self.event(when, name, "tool", "Working");
                    self.tool(when, p, call);
                }
                "function_call_output" | "custom_tool_call_output" => {
                    let call = call_id(p, &["call_id"]);
                    let name = match self.calls.iter().position(|(c, _)| *c == call) {
                        Some(i) => self.calls.remove(i).1,
                        None => "Tool".into(),
                    };
                    self.event(when, format!("{name} returned"), "return", "Working");
                    if let Some(action) = self.pending_action(&call) {
                        action.outcome = "Returned".into();
                    }
                }
                "message" if s(p, "role") == "assistant" => {
                    self.event(when, "Assistant message", "note", "Working")
                }
                "web_search_call" => self.event(when, "Web search", "tool", "Working"),
                _ => {}
            },
            "user" | "assistant" | "system" => {
                {
                    let d = &mut self.data;
                    d.cwd = or_str(obj, "cwd", &d.cwd);
                    d.sid = or_str(obj, "sessionId", &d.sid);
                    d.branch = or_str(obj, "gitBranch", &d.branch);
                }
                let msg = obj.get("message").cloned().unwrap_or(Value::Null);
                let blocks: Vec<Value> = match msg.get("content") {
                    Some(Value::Array(items)) => {
                        items.iter().filter(|x| x.is_object()).cloned().collect()
                    }
                    _ => Vec::new(),
                };
                if t == "user" {
                    let results: Vec<&Value> = blocks
                        .iter()
                        .filter(|x| s(x, "type") == "tool_result")
                        .collect();
                    if results.is_empty() {
                        self.event(when, "User message", "start", "Working");
                    }
                    for result in results {
                        let failed = result.get("is_error").is_some_and(|v| !is_falsy(v));
                        let call = call_id(result, &["tool_use_id"]);
                        if let Some(action) = self.pending_action(&call) {
                            action.outcome = if failed { "Failed" } else { "Completed" }.into();
                        }
                        let (text, kind) = if failed {
                            ("Tool failed", "error")
                        } else {
                            ("Tool returned", "return")
                        };
                        self.event(when, text, kind, "Working");
                    }
                } else if t == "assistant" {
                    self.data.model = or_str(&msg, "model", &self.data.model);
                    if let Some(u) = msg.get("usage").filter(|v| !is_falsy(v)) {
                        let keys = [
                            "input_tokens",
                            "output_tokens",
                            "cache_creation_input_tokens",
                            "cache_read_input_tokens",
                        ];
                        self.data.context =
                            Some(keys.iter().map(|k| int(u.get(*k)).unwrap_or(0)).sum());
                    }
                    for x in &blocks {
                        if s(x, "type") == "tool_use" {
                            self.event(when, tool_name(x), "tool", "Working");
                            self.tool(when, x, call_id(x, &["id"]));
                        }
                    }
                    if s(&msg, "stop_reason") == "end_turn" {
                        self.event(when, "Turn completed", "done", "Idle");
                    } else if blocks.iter().any(|x| s(x, "type") == "text") {
                        self.event(when, "Assistant message", "note", "Working");
                    }
                } else if matches!(s(obj, "subtype"), "turn_duration" | "stop_hook_summary")
                    && self.data.status != "Idle"
                {
                    self.event(when, "Turn completed", "done", "Idle");
                }
            }
            "cost-state" => {
                if let Some(uses) = obj
                    .get("modelUsage")
                    .and_then(Value::as_object)
                    .filter(|m| !m.is_empty())
                {
                    let sum = |key: &str| {
                        uses.values()
                            .map(|u| int(u.get(key)).unwrap_or(0))
                            .sum::<i64>()
                    };
                    let cached = sum("cacheReadInputTokens");
                    let input = cached + sum("inputTokens") + sum("cacheCreationInputTokens");
                    let output = sum("outputTokens");
                    let d = &mut self.data;
                    d.tokens = Some(input + output);
                    d.input = Some(input);
                    d.cached = Some(cached);
                    d.output = Some(output);
                }
            }
            _ => {}
        }
    }

    /// Ingest one line; torn or malformed records and unknown schemas are skipped.
    pub fn parse(&mut self, line: &[u8]) {
        if let Ok(obj) = serde_json::from_slice::<Value>(line) {
            self.ingest(&obj);
        }
    }

    /// Read new complete lines. A replaced or truncated file starts over; a large backlog is
    /// read from its first record and its last 4 MiB only.
    pub fn read(&mut self, path: &Path) -> std::io::Result<LogSnapshot> {
        let (file, size, identity) = open_local(path)?;
        if self.identity != identity || self.pos > size {
            *self = Log::new();
            self.identity = identity;
        }
        if size == self.pos {
            return Ok(self.snapshot());
        }
        let mut reader = BufReader::new(file);
        let mut line = Vec::new();
        if size - self.pos > MAX_TAIL {
            if self.pos == 0 {
                read_line(&mut reader, &mut line)?;
                self.parse(&line);
            }
            reader.seek(SeekFrom::Start(size - MAX_TAIL))?;
            read_line(&mut reader, &mut line)?;
        } else {
            reader.seek(SeekFrom::Start(self.pos))?;
        }
        loop {
            read_line(&mut reader, &mut line)?;
            if line.is_empty() {
                break;
            }
            if line.last() != Some(&b'\n') {
                reader.seek_relative(-(line.len() as i64))?;
                break;
            }
            self.parse(&line);
        }
        self.pos = reader.stream_position()?;
        Ok(self.snapshot())
    }

    pub fn snapshot(&self) -> LogSnapshot {
        LogSnapshot {
            data: self.data.clone(),
            events: self.events.iter().rev().cloned().collect(),
            actions: self.actions.iter().rev().cloned().collect(),
        }
    }
}

fn read_line(reader: &mut BufReader<File>, line: &mut Vec<u8>) -> std::io::Result<()> {
    line.clear();
    reader.by_ref().take(MAX_TAIL).read_until(b'\n', line)?;
    Ok(())
}

/// Open a regular file owned by this user without following a final symlink.
#[cfg(unix)]
fn open_local(path: &Path) -> std::io::Result<(File, u64, u64)> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    // SAFETY: getuid has no preconditions and cannot fail.
    let uid = unsafe { libc::getuid() };
    if !meta.is_file() || meta.uid() != uid {
        return Err(std::io::Error::other("Not a local session"));
    }
    Ok((file, meta.len(), meta.ino()))
}

/// Open a regular file without following a reparse point; its creation time identifies it.
#[cfg(windows)]
fn open_local(path: &Path) -> std::io::Result<(File, u64, u64)> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_ALL)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 {
        return Err(std::io::Error::other("Not a local session"));
    }
    Ok((file, meta.len(), meta.creation_time()))
}

#[cfg(not(any(unix, windows)))]
fn open_local(path: &Path) -> std::io::Result<(File, u64, u64)> {
    let file = File::open(path)?;
    let meta = file.metadata()?;
    Ok((file, meta.len(), 0))
}

#[cfg(test)]
#[path = "log_tests.rs"]
mod tests;
