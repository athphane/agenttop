use super::*;

#[test]
fn command_cleanup_hides_credentials_and_heredocs() {
    let cmd = "API_KEY=qwerty curl -H 'Authorization: Bearer secret' https://me:pass@host; cat > 'new file' <<'TAG'\nprivate\nTAG\ngit status";
    let clean = display_command(cmd);
    for part in ["qwerty", "secret", "me:pass", "private"] {
        assert!(!clean.contains(part), "{part} leaked in {clean}");
    }
    assert!(clean.contains("git status"));
    assert_eq!(possible_writes(&clean)[0].path, "new file");
    assert_eq!(display_command("grep -h hello"), "grep -h hello");
    assert!(possible_writes("echo 'foo > bar'").is_empty());
    assert_eq!(patch_files("*** Update File: foo.py\n+x")[0].path, "foo.py");
}

#[test]
fn tokens_and_passwords_are_masked() {
    assert!(!display_command("ls --password=secret").contains("secret"));
    assert!(!display_command("git show --token=private-data").contains("private-data"));
    assert_eq!(display_command("echo sk-abcdefghijklmnop"), "echo •••");
}

#[test]
fn shell_scripts_on_every_platform() {
    let argv = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        shell_script(&argv(&["zsh", "-lc", "make test"])).as_deref(),
        Some("make test")
    );
    assert_eq!(shell_script(&argv(&["/bin/bash", "-l"])), None);
    assert_eq!(
        shell_script(&argv(&[
            "C:\\Windows\\powershell.exe",
            "-NoProfile",
            "-Command",
            "Get-ChildItem"
        ]))
        .as_deref(),
        Some("Get-ChildItem")
    );
    assert_eq!(
        shell_script(&argv(&["cmd.exe", "/C", "dir", "/b"])).as_deref(),
        Some("dir /b")
    );
    assert_eq!(
        display_argv(&argv(&["git", "commit", "-m", "two words"])),
        "git commit -m 'two words'"
    );
}

#[test]
fn write_targets_from_common_commands() {
    let paths = |cmd| {
        possible_writes(cmd)
            .into_iter()
            .map(|f| (f.path, f.operation))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        paths("make test > report.txt"),
        [("report.txt".into(), "Write".into())]
    );
    assert_eq!(
        paths("rm -f a b"),
        [("a".into(), "Delete".into()), ("b".into(), "Delete".into())]
    );
    assert_eq!(
        paths("mv x y && sed -i s/a/b/ z"),
        [("y".into(), "Move to".into()), ("z".into(), "Edit".into())]
    );
    assert!(paths("echo $HOME > /dev/null; cat x > $OUT").is_empty());
}

#[test]
fn change_sets_and_file_urls() {
    let changes = serde_json::json!({
        "src/a.py": {"type": "update", "move_path": "src/b.py"},
        "src/delete.py": {"type": "delete"},
    });
    let files = change_files(&changes);
    let names: Vec<_> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(names, ["src/a.py", "src/b.py", "src/delete.py"]);
    assert_eq!(files[0].operation, "Update");
    if !cfg!(windows) {
        assert_eq!(local_path("file:///my%20project"), "/my project");
    }
    assert_eq!(exe_name("C:\\tools\\Codex.EXE"), "Codex");
}

#[test]
fn tool_names_never_carry_arguments() {
    let call = serde_json::json!({"name": "exec_command", "arguments": "{\"cmd\":\"git show --token=x\"}"});
    assert_eq!(tool_name(&call), "Shell · git");
    assert_eq!(
        tool_name(&serde_json::json!({"name": "mcp__github__search"})),
        "github / search"
    );
    assert_eq!(
        tool_name(&serde_json::json!({"name": "bad name; rm"})),
        "Tool call"
    );
}
