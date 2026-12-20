//! Command display, credential masking and conservative file-target hints.
//!
//! Nothing here runs a shell. Commands are only shown as text, with heredoc bodies and
//! common credentials removed, and file targets are guessed from literal shell syntax.

use std::sync::LazyLock;

use fancy_regex::Regex as FancyRegex;
use regex::Regex;
use serde::Serialize;
use serde_json::Value;

/// Shell executables whose `-c` style script is the command worth showing.
pub const POSIX_SHELLS: &[&str] = &["sh", "bash", "zsh", "fish", "dash", "ksh"];
pub const WINDOWS_SHELLS: &[&str] = &["cmd", "powershell", "pwsh"];

const COMMAND_LIMIT: usize = 4096;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FileInfo {
    pub path: String,
    pub operation: String,
    pub inferred: bool,
}

/// Executable name without directories or a Windows `.exe` suffix.
pub fn exe_name(path: &str) -> &str {
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match base.len().checked_sub(4) {
        Some(cut) if base.is_char_boundary(cut) && base[cut..].eq_ignore_ascii_case(".exe") => {
            &base[..cut]
        }
        _ => base,
    }
}

pub fn is_shell(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    POSIX_SHELLS.contains(&name.as_str()) || WINDOWS_SHELLS.contains(&name.as_str())
}

/// The script a shell was asked to run: `sh -c`, `bash -lc`, `pwsh -Command`, `cmd /c`.
pub fn shell_script(argv: &[String]) -> Option<String> {
    let exe = exe_name(argv.first()?).to_ascii_lowercase();
    if POSIX_SHELLS.contains(&exe.as_str()) {
        let flag = argv.get(1)?;
        return (flag.starts_with('-') && flag.contains('c') && argv.len() > 2)
            .then(|| argv[2].clone());
    }
    if exe == "cmd" {
        let at = argv
            .iter()
            .position(|a| a.eq_ignore_ascii_case("/c") || a.eq_ignore_ascii_case("/k"))?;
        let rest = &argv[at + 1..];
        return (!rest.is_empty()).then(|| rest.join(" "));
    }
    if exe == "powershell" || exe == "pwsh" {
        let at = argv.iter().position(|a| {
            let a = a.to_ascii_lowercase();
            a == "-c" || a == "-command" || a == "/c" || a == "/command"
        })?;
        let rest = &argv[at + 1..];
        return (!rest.is_empty()).then(|| rest.join(" "));
    }
    None
}

fn truncate_chars(s: &str, max: usize) -> (&str, bool) {
    match s.char_indices().nth(max) {
        Some((cut, _)) => (&s[..cut], true),
        None => (s, false),
    }
}

static HEREDOC: LazyLock<FancyRegex> = LazyLock::new(|| {
    FancyRegex::new(r#"(?m)<<-?\s*['"]?(\w+)['"]?[^\n]*\n[\s\S]*?^\t*\1[ \t]*$"#).unwrap()
});
static OPEN_HEREDOC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?m)<<-?\s*['"]?\w+['"]?\s*\n[\s\S]*"#).unwrap());
static URL_USER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(https?://)[^/\s@]+@").unwrap());
static BEARER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)(bearer\s+)[^\s'";]+"#).unwrap());
static AUTH_HEADER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)(authorization:\s*(?:basic|bearer)\s+)[^\s'";]+"#).unwrap());
static SECRET: LazyLock<FancyRegex> = LazyLock::new(|| {
    let name = r"(?:[\w.-]*(?:password|passwd|secret|token|api[_-]?key|access[_-]?key|credential|private[_-]?key)|--?(?:user|password|token|header|cookie)|(?-i:-u|-H|-b))";
    let value = r#"(?:"[^"]*"|'[^']*'|[^\s;&|]+)"#;
    FancyRegex::new(&format!(
        r#"(?i)(?<![\w.-])({name}['"]?\s*(?:[:=]\s*|\s+)){value}"#
    ))
    .unwrap()
});
static TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:sk-|gh[pousr]_|github_pat_)[a-zA-Z0-9_-]{12,}").unwrap());
static CONTROL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("[\u{0}-\u{8}\u{b}-\u{1f}\u{7f}\u{202a}-\u{202e}\u{2066}-\u{2069}]").unwrap()
});

/// Show a command as plain text. Drop heredoc bodies and common credentials.
pub fn display_command(cmd: &str) -> String {
    let (cmd, _) = truncate_chars(cmd, 65536);
    let cmd = HEREDOC.replace_all(cmd, "<<${1}  [body hidden]");
    let cmd = OPEN_HEREDOC.replace_all(&cmd, "<< [body hidden]");
    let cmd = URL_USER.replace_all(&cmd, "${1}•••@");
    let cmd = BEARER.replace_all(&cmd, "${1}•••");
    let cmd = AUTH_HEADER.replace_all(&cmd, "${1}•••");
    let cmd = SECRET.replace_all(&cmd, "${1}•••");
    let cmd = TOKEN.replace_all(&cmd, "•••");
    let cmd = CONTROL.replace_all(&cmd, "");
    let cmd = cmd.trim();
    match truncate_chars(cmd, COMMAND_LIMIT) {
        (head, true) => format!("{head} …"),
        (all, false) => all.to_string(),
    }
}

/// An argv vector as shown text: a shell's script itself, or the arguments quoted for a shell.
pub fn display_argv(argv: &[String]) -> String {
    if argv.is_empty() {
        return String::new();
    }
    if let Some(script) = shell_script(argv) {
        return display_command(&script);
    }
    let joined =
        shlex::try_join(argv.iter().map(String::as_str)).unwrap_or_else(|_| argv.join(" "));
    display_command(&joined)
}

/// A command from a transcript: a string, or an argv array.
pub fn display_value(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => display_command(s),
        Some(Value::Array(items)) => {
            let argv: Option<Vec<String>> = items
                .iter()
                .map(|v| v.as_str().map(str::to_string))
                .collect();
            argv.map(|a| display_argv(&a)).unwrap_or_default()
        }
        _ => String::new(),
    }
}

/// `file:///x%20y` → `/x y` (and `file:///C:/x` → `C:/x`); anything else unchanged.
pub fn local_path(path: &str) -> String {
    let Some(rest) = path.strip_prefix("file://") else {
        return path.to_string();
    };
    if !rest.starts_with('/') {
        return path.to_string();
    }
    let decoded = percent_encoding::percent_decode_str(rest)
        .decode_utf8_lossy()
        .into_owned();
    let b = decoded.as_bytes();
    if cfg!(windows) && b.len() > 2 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
        return decoded[1..].to_string();
    }
    decoded
}

pub fn file_info(path: &str, operation: &str, inferred: bool) -> FileInfo {
    let path = local_path(path);
    let (path, _) = truncate_chars(&path, 1024);
    FileInfo {
        path: path.to_string(),
        operation: operation.to_string(),
        inferred,
    }
}

/// Split one line the way Python's `shlex` does with `punctuation_chars=";&|<>"`.
/// Returns `None` for unbalanced quotes.
fn shell_words(line: &str) -> Option<Vec<String>> {
    const PUNCT: &str = ";&|<>";
    #[derive(PartialEq)]
    enum Kind {
        None,
        Word,
        Punct,
    }
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut kind = Kind::None;
    let mut chars = line.chars().peekable();
    let flush = |cur: &mut String, kind: &mut Kind, words: &mut Vec<String>| {
        if *kind != Kind::None {
            words.push(std::mem::take(cur));
            *kind = Kind::None;
        }
    };
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            flush(&mut cur, &mut kind, &mut words);
        } else if PUNCT.contains(c) {
            if kind == Kind::Word {
                flush(&mut cur, &mut kind, &mut words);
            }
            kind = Kind::Punct;
            cur.push(c);
        } else {
            if kind == Kind::Punct {
                flush(&mut cur, &mut kind, &mut words);
            }
            if kind == Kind::None && c == '#' {
                break;
            }
            kind = Kind::Word;
            match c {
                '\'' => loop {
                    match chars.next()? {
                        '\'' => break,
                        q => cur.push(q),
                    }
                },
                '"' => loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            e @ ('"' | '\\' | '$' | '`') => cur.push(e),
                            e => {
                                cur.push('\\');
                                cur.push(e);
                            }
                        },
                        q => cur.push(q),
                    }
                },
                '\\' => cur.push(chars.next()?),
                c => cur.push(c),
            }
        }
    }
    flush(&mut cur, &mut kind, &mut words);
    Some(words)
}

static UNSAFE_TARGET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("[$*?\u{0}-\u{1f}`]|•••").unwrap());

/// Conservative hints from common literal shell destinations, never running the shell.
pub fn possible_writes(cmd: &str) -> Vec<FileInfo> {
    let mut files: Vec<FileInfo> = Vec::new();
    let mut add = |path: &str, op: &str| {
        if path.is_empty()
            || ["-", "/dev/", "/proc/", "&", "["]
                .iter()
                .any(|p| path.starts_with(p))
            || path.eq_ignore_ascii_case("nul")
            || UNSAFE_TARGET.is_match(path)
        {
            return;
        }
        let info = file_info(path, op, true);
        match files.iter_mut().find(|f| f.path == info.path) {
            Some(existing) => *existing = info,
            None => files.push(info),
        }
    };
    for line in cmd.lines() {
        let Some(tokens) = shell_words(line) else {
            continue;
        };
        let mut args: Vec<&str> = Vec::new();
        let end = [";".to_string()];
        for (i, word) in tokens.iter().chain(end.iter()).enumerate() {
            let word = word.as_str();
            if matches!(word, ">" | ">>" | "&>") && i + 1 < tokens.len() {
                add(&tokens[i + 1], "Write");
            }
            if matches!(word, ";" | "|" | "&&" | "||" | "&") {
                if let Some(first) = args.first() {
                    let exe = exe_name(first);
                    let names: Vec<&str> = args[1..]
                        .iter()
                        .copied()
                        .filter(|a| !a.starts_with('-'))
                        .collect();
                    match exe {
                        "tee" | "touch" | "rm" | "unlink" => {
                            let op = if matches!(exe, "rm" | "unlink") {
                                "Delete"
                            } else {
                                "Write"
                            };
                            for path in &names {
                                add(path, op);
                            }
                        }
                        "cp" | "mv" if !names.is_empty() => {
                            add(
                                names[names.len() - 1],
                                if exe == "mv" { "Move to" } else { "Copy to" },
                            );
                        }
                        "sed" | "perl"
                            if !names.is_empty() && args.iter().any(|a| a.starts_with("-i")) =>
                        {
                            add(names[names.len() - 1], "Edit");
                        }
                        _ => {}
                    }
                }
                args.clear();
            } else {
                args.push(word);
            }
        }
    }
    files.truncate(40);
    files
}

static PATCH_FILE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^\*\*\* (Add|Update|Delete|Move to)(?: File)?: (.+)$").unwrap()
});

pub fn patch_files(patch: &str) -> Vec<FileInfo> {
    PATCH_FILE
        .captures_iter(patch)
        .take(80)
        .map(|c| file_info(c[2].trim_end_matches('\r'), &c[1], false))
        .collect()
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect(),
        None => String::new(),
    }
}

/// Files from a structured change set: `{path: change}` or `[{path, ...}]`.
pub fn change_files(changes: &Value) -> Vec<FileInfo> {
    let pairs: Vec<(&str, &Value)> = match changes {
        Value::Object(map) => map.iter().map(|(k, v)| (k.as_str(), v)).collect(),
        Value::Array(items) => items
            .iter()
            .filter_map(|c| Some((c.get("path")?.as_str()?, c)))
            .collect(),
        _ => Vec::new(),
    };
    let mut files = Vec::new();
    for (path, change) in pairs {
        let kind = change.get("kind").unwrap_or(change);
        let op = match kind {
            Value::Object(_) => kind
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("edit")
                .to_string(),
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        files.push(file_info(path, &capitalize(&op), false));
        if let Some(target) = kind
            .get("move_path")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
        {
            files.push(file_info(target, "Move to", false));
        }
    }
    files.truncate(80);
    files
}

const KNOWN_EXES: &[&str] = &[
    "ls", "cat", "git", "rg", "grep", "find", "sed", "pwd", "go", "cargo", "php", "composer",
    "python", "python3", "node", "npm", "pnpm", "bun", "make", "cmake", "pytest", "vim", "curl",
    "docker", "podman",
];

static TOOL_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\w.:-]{1,120}$").unwrap());
static INNER_TOOL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\btools\.(\w+)").unwrap());

/// A tool call's display name. Only identifiers: never arguments, commands or messages.
pub fn tool_name(data: &Value) -> String {
    let mut name = data
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if name == "exec" {
        let input = data.get("input").and_then(Value::as_str).unwrap_or("");
        if let Some(inner) = INNER_TOOL.captures(input) {
            name = inner[1].to_string();
        }
    }
    if matches!(name.as_str(), "Bash" | "exec_command" | "shell_command") {
        let mut args = data.get("input").cloned().unwrap_or(Value::Null);
        let empty = match &args {
            Value::Null => true,
            Value::Object(m) => m.is_empty(),
            Value::String(s) => s.is_empty(),
            Value::Array(a) => a.is_empty(),
            _ => false,
        };
        if empty && let Some(raw) = data.get("arguments").and_then(Value::as_str) {
            args = serde_json::from_str(raw).unwrap_or(Value::Null);
        }
        let cmd = args
            .get("cmd")
            .filter(|v| !is_falsy(v))
            .or_else(|| args.get("command"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if let Some(exe) = cmd.split_whitespace().next()
            && KNOWN_EXES.contains(&exe)
        {
            return format!("Shell · {exe}");
        }
    }
    if !TOOL_ID.is_match(&name) {
        return "Tool call".to_string();
    }
    let alias = match name.as_str() {
        "exec_command" => "Shell",
        "exec" => "Code",
        "write_stdin" => "Terminal",
        "apply_patch" => "Apply patch",
        "view_image" => "View image",
        "update_plan" => "Update plan",
        "request_user_input_async" => "Ask user",
        _ => {
            return name
                .strip_prefix("mcp__")
                .unwrap_or(&name)
                .replace("__", " / ");
        }
    };
    alias.to_string()
}

/// Python truthiness for JSON values: `null`, `false`, `0`, `""`, `[]` and `{}` are false.
pub fn is_falsy(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
    }
}

#[cfg(test)]
#[path = "redact_tests.rs"]
mod tests;
