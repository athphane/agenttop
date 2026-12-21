//! Friendly names for helper processes: the tool behind a runtime or launcher.
//!
//! Only a script, package or program name is ever used, never other arguments.

use super::redact::exe_name;

/// Folder and file names that say nothing about which tool this is.
const GENERIC: &[&str] = &[
    "index", "main", "server", "cli", "start", "run", "app", "dist", "build", "src", "lib", "bin",
    "scripts", "__main__",
];

/// Whether a program only launches another one, so its arguments name the tool.
pub fn is_launcher(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    matches!(
        n.as_str(),
        "node" | "nodejs" | "bun" | "deno" | "cmd" | "uv" | "uvx" | "npx"
    ) || n.starts_with("python")
}

fn clean(s: &str) -> Option<String> {
    let ok = s.len() <= 40
        && s.chars().any(|c| c.is_ascii_alphabetic())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    ok.then(|| s.to_string())
}

/// `@scope/tool@1.2` as `tool`.
fn package(spec: &str) -> Option<String> {
    let name = spec.rsplit('/').next()?;
    clean(name.split('@').next()?)
}

fn script(path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    let parts: Vec<&str> = path
        .split('/')
        .filter(|p| !matches!(*p, "" | "." | ".." | ".bin"))
        .collect();
    if let Some(at) = parts.iter().rposition(|p| *p == "node_modules") {
        let first = parts.get(at + 1)?;
        let name = if first.starts_with('@') {
            parts.get(at + 2)?
        } else {
            first
        };
        return clean(name);
    }
    let file = exe_name(parts.last()?);
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    std::iter::once(stem)
        .chain(parts.iter().rev().skip(1).copied())
        .find(|p| !GENERIC.contains(&p.to_ascii_lowercase().as_str()))
        .and_then(clean)
}

fn first_word<'a>(args: &'a [String], skip: &[&str]) -> Option<&'a str> {
    args.iter()
        .map(String::as_str)
        .find(|a| !a.starts_with('-') && !skip.contains(a))
}

/// The tool a launcher runs, or `None` when its arguments do not name one.
pub fn title(name: &str, argv: &[String]) -> Option<String> {
    let n = name.to_ascii_lowercase();
    let args = argv.get(1..)?;
    match n.as_str() {
        "cmd" => {
            let at = args
                .iter()
                .position(|a| a.eq_ignore_ascii_case("/c") || a.eq_ignore_ascii_case("/k"))?;
            // Some launchers pass the whole command as one argument.
            let words: Vec<String> = args[at + 1..]
                .iter()
                .flat_map(|a| a.split_whitespace())
                .map(|w| w.trim_matches('"').to_string())
                .collect();
            // `chcp 65001 & tool` only sets the console encoding before the tool.
            let mut words = words.as_slice();
            if exe_name(words.first()?).trim_end_matches(".com") == "chcp" {
                let next = words.iter().position(|w| w.ends_with('&'))? + 1;
                words = &words[next..];
            }
            let program = words.first()?;
            let stem = exe_name(program);
            let stem = stem.strip_suffix(".cmd").unwrap_or(stem);
            if is_launcher(stem) {
                title(stem, words)
            } else {
                clean(stem)
            }
        }
        "uv" | "uvx" | "npx" => package(first_word(args, &["tool", "run", "uvx", "x"])?),
        _ => {
            let first = args.first()?;
            if first == "-m" {
                return clean(args.get(1)?);
            }
            // Inline code has no script to name.
            if matches!(first.as_str(), "-c" | "-e" | "-p" | "--eval" | "--print") {
                return None;
            }
            let at = args.iter().position(|a| !a.starts_with('-'))?;
            if args[at].ends_with("npx-cli.js") {
                return package(first_word(&args[at + 1..], &[])?);
            }
            script(&args[at])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::title;

    fn named(argv: &[&str]) -> Option<String> {
        let argv: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
        title(&argv[0], &argv)
    }

    #[test]
    fn launchers_are_named_after_their_tool() {
        for (argv, want) in [
            (
                &[
                    "node",
                    r"C:\npm\\node_modules\@me\photoshop-mcp\dist\index.js",
                ][..],
                "photoshop-mcp",
            ),
            (
                &[
                    "node",
                    r"C:\_npx\a1\node_modules\.bin\\..\rea-agents\scripts\rea.mjs",
                    "mcp",
                ],
                "rea-agents",
            ),
            (&["node", "C:/MCP/agent-bridge/server.js"], "agent-bridge"),
            (
                &[
                    "node",
                    r"C:\npm\node_modules\npm\bin\npx-cli.js",
                    "-y",
                    "@me/tool@6.7.0",
                ],
                "tool",
            ),
            (
                &["cmd", "/d", "/c", "npx", "-y", "rea-agents@6.7.0", "mcp"],
                "rea-agents",
            ),
            (&["cmd", "/d", "/s", "/c", "rea mcp"], "rea"),
            (
                &[
                    "cmd",
                    "/q",
                    "/d",
                    "/s",
                    "/c",
                    r#""C:\W\System32\chcp.com" 65001 >nul & "C:\W\powershell.exe" -NoProfile"#,
                ],
                "powershell",
            ),
            (&["uv", "tool", "uvx", "blender-mcp"], "blender-mcp"),
            (&["python", r"C:\bin\md-mcp.exe", "serve"], "md-mcp"),
            (&["python3.11", "-m", "http.server"], "http.server"),
        ] {
            assert_eq!(named(argv).as_deref(), Some(want), "{argv:?}");
        }
    }

    #[test]
    fn inline_code_and_odd_text_are_never_shown() {
        assert_eq!(named(&["node", "-e", "secret()"]), None);
        assert_eq!(named(&["python", "-c", "token"]), None);
        assert_eq!(named(&["cmd", "/c", "KEY=abc", "x"]), None);
        assert_eq!(named(&["node"]), None);
    }
}
