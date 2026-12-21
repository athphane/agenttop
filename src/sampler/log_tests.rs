use super::*;
use serde_json::json;

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("agenttop-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn incremental_reads_and_rotation() {
    let dir = temp_dir("rotation");
    let path = dir.join("rollout-unit.jsonl");
    std::fs::write(
        &path,
        "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_started\"}}\n{\"type\":",
    )
    .unwrap();
    let mut log = Log::new();
    assert_eq!(log.read(&path).unwrap().data.status, "Working");
    assert_eq!(log.read(&path).unwrap().events.len(), 1);
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        f.write_all(b"\"event_msg\",\"payload\":{\"type\":\"task_complete\"}}\ninvalid\n")
            .unwrap();
    }
    let d = log.read(&path).unwrap();
    assert_eq!((d.data.status.as_str(), d.events.len()), ("Idle", 2));
    std::fs::write(&path, "{}\n").unwrap();
    assert!(log.read(&path).unwrap().events.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn codex_token_usage_and_privacy() {
    let mut log = Log::new();
    log.ingest(&json!({"type": "session_meta", "payload": {"id": "a", "cwd": "/src", "originator": "codex-tui"}}));
    log.ingest(&json!({"type": "event_msg", "payload": {"type": "token_count", "info": {
        "total_token_usage": {"total_tokens": 250, "input_tokens": 200, "cached_input_tokens": 50, "output_tokens": 50},
        "last_token_usage": {"total_tokens": 180}, "model_context_window": 8000}}}));
    log.ingest(&json!({"type": "response_item", "payload": {"type": "function_call", "name": "exec_command",
        "arguments": "{\"cmd\":\"git show --token=private-data\"}", "call_id": "c"}}));
    log.ingest(&json!({"type": "response_item", "payload": {"type": "function_call_output", "call_id": "c", "output": "private-data"}}));
    assert_eq!((log.data.tokens, log.data.context), (Some(250), Some(180)));
    assert_eq!(log.events.back().unwrap().text, "Shell · git returned");
    assert!(!format!("{:?}{:?}{:?}", log.data, log.events, log.actions).contains("private-data"));
}

#[test]
fn codex_completed_items() {
    let mut log = Log::new();
    let mut complete = |item: Value| {
        log.ingest(
            &json!({"type": "event_msg", "payload": {"type": "item_completed", "item": item}}),
        )
    };
    complete(
        json!({"type": "CommandExecution", "command": ["zsh", "-lc", "make test > report.txt"],
        "exit_code": 1, "status": "failed", "cwd": "file:///my%20project", "aggregated_output": "never-show"}),
    );
    complete(
        json!({"type": "FileChange", "status": "completed", "changes": {
        "src/a.py": {"type": "update", "move_path": "src/b.py", "unified_diff": "never-show"},
        "src/delete.py": {"type": "delete"}}}),
    );
    let a = &log.actions[0];
    assert_eq!(
        (a.code, a.outcome.as_str(), a.command.as_str()),
        (Some(1), "Failed", "make test > report.txt")
    );
    if !cfg!(windows) {
        assert_eq!(a.cwd, "/my project");
    }
    assert!(a.files[0].inferred);
    assert_eq!(a.files[0].path, "report.txt");
    let a = &log.actions[1];
    assert_eq!(a.outcome, "Completed");
    let paths: Vec<_> = a.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["src/a.py", "src/b.py", "src/delete.py"]);
    assert!(a.files.iter().all(|f| !f.inferred));
    assert!(!format!("{:?}", log.actions).contains("never-show"));
}

#[test]
fn claude_interleaved_results() {
    let mut log = Log::new();
    log.ingest(&json!({"type": "assistant", "message": {"content": [
        {"type": "tool_use", "name": "Edit", "id": "a", "input": {"file_path": "/a", "new_string": "hidden-edit"}},
        {"type": "tool_use", "name": "Bash", "id": "b", "input": {"command": "git status -sb"}}]}}));
    assert_eq!(log.actions[0].outcome, "Requested");
    log.ingest(&json!({"type": "user", "message": {"content": [
        {"type": "tool_result", "tool_use_id": "b", "content": "hidden-result"},
        {"type": "tool_result", "tool_use_id": "a", "is_error": true}]}}));
    assert_eq!(log.actions[1].command, "git status -sb");
    let outcomes: Vec<_> = log.actions.iter().map(|a| a.outcome.as_str()).collect();
    assert_eq!(outcomes, ["Failed", "Completed"]);
    assert!(!format!("{:?}{:?}", log.events, log.actions).contains("hidden-"));
}

#[test]
fn claude_cost_state_totals() {
    let mut log = Log::new();
    log.parse(br#"{"type":"assistant","message":{"stop_reason":"end_turn"}}"#);
    log.parse(br#"{"type":"cost-state","modelUsage":{"test":{"inputTokens":10,"cacheReadInputTokens":3,"outputTokens":5}}}"#);
    assert_eq!(
        (log.data.tokens, log.data.status.as_str()),
        (Some(18), "Idle")
    );
}

#[test]
fn timestamps() {
    assert_eq!(epoch(Some(&json!("2026-01-01T00:00:00Z"))), 1_767_225_600);
    assert_eq!(
        epoch(Some(&json!("2026-01-01T00:00:00.500+00:00"))),
        1_767_225_600
    );
    assert_eq!(epoch(Some(&json!(5))), 0);
}

#[test]
fn plans_update_without_capturing_messages() {
    let mut log = Log::new();
    log.ingest(&json!({"type":"response_item","payload":{"type":"function_call","name":"update_plan","arguments":json!({"plan":[{"step":"Check totals","status":"in_progress"}],"explanation":"private"}).to_string()}}));
    assert_eq!(log.data.tasks[0].title, "Check totals");
    assert!(
        !serde_json::to_string(&log.data)
            .unwrap()
            .contains("private")
    );
    for input in [
        json!({"items":[{"content":"Read","status":"in_progress"},{"content":"Write"},{"content":"Test"}]}),
        json!({"advance":true}),
        json!({"done":[2],"start":3}),
    ] {
        log.ingest(&json!({"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__ccd_turn__update_plan","input":input}]}}));
    }
    assert_eq!(log.data.done(), 2);
    assert_eq!(log.data.tasks[2].status, "Working");
    log.data.plan("wrap_up", &json!({}));
    assert_eq!(log.data.done(), 3);
    log.data.plan("TodoWrite", &json!({"todos":[]}));
    assert!(log.data.tasks.is_empty());
    log.data
        .plan("TaskCreate", &json!({"subject":"x".repeat(180)}));
    log.data
        .plan("TaskUpdate", &json!({"taskId":"1","status":"completed"}));
    assert_eq!(log.data.tasks[0].title.len(), 160);
    assert_eq!(log.data.done(), 1);
}

#[test]
fn child_rollout_links_only_to_parent() {
    use crate::sampler::{Session, children};
    let mut log = Log::new();
    log.ingest(&json!({"type":"session_meta","payload":{"id":"child","source":{"subagent":{"thread_spawn":{"parent_thread_id":"parent","agent_nickname":"Scout"}}}}}));
    let mut sessions = vec![
        Session {
            agent: "Codex".into(),
            id: "child-session".into(),
            data: log.snapshot().data,
            ..Default::default()
        },
        Session {
            agent: "Codex".into(),
            data: LogData {
                sid: "parent".into(),
                ..Default::default()
            },
            ..Default::default()
        },
    ];
    children::link(&mut sessions);
    assert!(sessions[0].subagents.is_empty());
    assert_eq!(sessions[1].subagents[0].name, "Scout");
    assert_eq!(
        sessions[1].subagents[0].session.as_deref(),
        Some("child-session")
    );
}

#[test]
fn workflow_metadata_skips_model_calls() {
    let dir = temp_dir("children");
    let root = dir.join("session/subagents");
    for sub in ["workflows/wf_a", "model-calls"] {
        let folder = root.join(sub);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("agent-1.meta.json"),json!({"agentType":"Explore","finished":true,"description":"Find routes","message":"private"}).to_string()).unwrap();
    }
    let mut index = crate::sampler::children::Index::default();
    let list = index.scan(&dir.join("session.jsonl"), 0.0);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].status, "Done");
    assert_eq!(list[0].description, "Find routes");
    std::fs::remove_dir_all(dir).unwrap();
}
