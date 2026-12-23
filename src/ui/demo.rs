//! Sample data for headless scenes and screenshots. Nothing here is read from the machine.

use crate::sampler::log::{Action, Event, LogData};
use crate::sampler::redact::{file_info, possible_writes};
use crate::sampler::{Frame, Host, Member, Session};

const HOME: &str = "/home/dev";

struct Spec {
    project: &'static str,
    agent: &'static str,
    origin: &'static str,
    status: &'static str,
    model: &'static str,
    branch: &'static str,
    tokens: i64,
    context: i64,
    limit: i64,
}

const SPECS: &[Spec] = &[
    Spec {
        project: "billing-api",
        agent: "Codex",
        origin: "Codex CLI",
        status: "Working",
        model: "gpt-5.5-codex",
        branch: "fix/invoice-rounding",
        tokens: 1_284_000,
        context: 182_000,
        limit: 272_000,
    },
    Spec {
        project: "storefront",
        agent: "Claude",
        origin: "pts/2",
        status: "Working",
        model: "claude-opus-5-5",
        branch: "feat/checkout",
        tokens: 3_420_000,
        context: 141_000,
        limit: 200_000,
    },
    Spec {
        project: "infra",
        agent: "Claude",
        origin: "pts/4",
        status: "Idle",
        model: "claude-sonnet-5-5",
        branch: "main",
        tokens: 412_000,
        context: 64_000,
        limit: 200_000,
    },
    Spec {
        project: "mobile-app",
        agent: "Codex",
        origin: "App server",
        status: "Working",
        model: "gpt-5.5-codex",
        branch: "release/2.4",
        tokens: 902_000,
        context: 98_000,
        limit: 272_000,
    },
    Spec {
        project: "docs-site",
        agent: "Gemini",
        origin: "CLI",
        status: "Running",
        model: "",
        branch: "",
        tokens: 0,
        context: 0,
        limit: 0,
    },
    Spec {
        project: "data-pipeline",
        agent: "Claude",
        origin: "pts/7",
        status: "Quiet",
        model: "claude-opus-5-5",
        branch: "etl-retry",
        tokens: 2_050_000,
        context: 171_000,
        limit: 200_000,
    },
];

const COMMANDS: &[&str] = &[
    "cargo test -p billing --lib",
    "git status -sb",
    "rg -n \"round_half\" src",
    "npm run build > build.log",
    "pytest tests/test_checkout.py -q",
    "git diff --stat",
    "sed -i s/v1/v2/ config.toml",
    "make lint",
];

const FILES: &[(&str, &str)] = &[
    ("src/invoice.rs", "Update"),
    ("src/lib.rs", "Read"),
    ("tests/rounding.rs", "Add"),
    ("Cargo.toml", "Read"),
    ("README.md", "Update"),
];

fn session(i: usize, at: i64) -> Session {
    let spec = &SPECS[i];
    let cwd = format!("{HOME}/src/{}", spec.project);
    let mut events = Vec::new();
    let mut actions = Vec::new();
    if spec.status != "Running" {
        let n = 10 + (i * 7) % 30;
        for k in 0..n {
            let when = at - i as i64 * 4 - (k as i64) * (11 + i as i64 * 3);
            let seq = (n - k) as u64;
            let (text, kind) = match k % 5 {
                0 => ("Shell · cargo".to_string(), "tool"),
                1 => ("Tool returned".to_string(), "return"),
                2 => (
                    format!(
                        "Update · {}",
                        FILES[k % FILES.len()].0.rsplit('/').next().unwrap()
                    ),
                    "tool",
                ),
                3 => ("Assistant message".to_string(), "note"),
                _ => {
                    if k % 13 == 4 {
                        ("Tool failed".to_string(), "error")
                    } else {
                        ("Turn started".to_string(), "start")
                    }
                }
            };
            events.push(Event {
                seq,
                at: when,
                text,
                kind,
            });
            if k % 2 == 0 {
                let command = COMMANDS[(k + i) % COMMANDS.len()].to_string();
                let failed = k % 11 == 6;
                let files = if k % 4 == 2 {
                    let (path, op) = FILES[(k / 2) % FILES.len()];
                    vec![file_info(path, op, false)]
                } else {
                    possible_writes(&command)
                };
                let command = if k % 4 == 2 { String::new() } else { command };
                actions.push(Action {
                    command,
                    files,
                    cwd: cwd.clone(),
                    at: when,
                    seq: seq as i64,
                    outcome: if failed { "Failed" } else { "Completed" }.into(),
                    code: if failed { Some(1) } else { None },
                    ..Action::default()
                });
            }
        }
    }
    let live = if spec.status == "Working" && i != 3 {
        vec![Action {
            command: COMMANDS[i % COMMANDS.len()].into(),
            cwd: cwd.clone(),
            at: at - 4,
            seq: -(41_000 + i as i64),
            outcome: "Running".into(),
            pid: Some(41_000 + i as u32),
            ..Action::default()
        }]
    } else {
        Vec::new()
    };
    let sid = format!("01a2{i:04x}-5ee7-79f1-965d-0e8a36dc{:04x}", i * 4099);
    Session {
        data: LogData {
            model: spec.model.into(),
            branch: spec.branch.into(),
            origin: spec.origin.into(),
            cwd,
            sid: if spec.status == "Running" {
                String::new()
            } else {
                sid.clone()
            },
            status: spec.status.into(),
            last: at - (i as i64) * 37,
            tokens: (spec.tokens > 0).then_some(spec.tokens),
            input: (spec.tokens > 0).then_some(spec.tokens * 9 / 10),
            output: (spec.tokens > 0).then_some(spec.tokens / 10),
            cached: (spec.tokens > 0).then_some(spec.tokens * 7 / 10),
            context: (spec.context > 0).then_some(spec.context),
            limit: (spec.limit > 0).then_some(spec.limit),
            tasks: if i == 1 {
                [
                    ("Trace checkout state", "Done"),
                    ("Update payment form", "Done"),
                    ("Verify cart totals", "Working"),
                    ("Run browser tests", "Pending"),
                ]
                .into_iter()
                .enumerate()
                .map(|(j, (title, status))| crate::sampler::log::Task {
                    id: j + 1,
                    title: title.into(),
                    status,
                })
                .collect()
            } else {
                vec![]
            },
            ..Default::default()
        },
        subagents: match i {
            1 => &[
                ("Browser", "Check mobile checkout", "Working"),
                ("Explore", "Map payment routes", "Done"),
            ][..],
            2 => &[("Explore", "Compare module versions", "Done")],
            3 => &[
                ("Worker", "Rebuild login screen", "Working"),
                ("Worker", "Port push notifications", "Working"),
                ("Review", "Check accessibility", "Done"),
            ],
            _ => &[],
        }
        .iter()
        .map(|(name, description, status)| crate::sampler::Subagent {
            session: None,
            name: name.to_string(),
            description: description.to_string(),
            status: status.to_string(),
        })
        .collect(),
        agent: spec.agent.into(),
        pid: 40_000 + i as u32 * 17,
        id: if spec.status == "Running" {
            (40_000 + i * 17).to_string()
        } else {
            sid
        },
        project: spec.project.into(),
        events,
        actions,
        live,
    }
}

/// A minute of frames ending now, so charts have history.
pub fn frames() -> Vec<Frame> {
    let now = crate::sampler::now() as i64;
    (0..60)
        .map(|k| {
            let at = now - 59 + k;
            let sessions: Vec<Session> = (0..SPECS.len()).map(|i| session(i, at)).collect();
            let wave = |i: usize| (k as f32 * 0.21 + i as f32).sin() * 0.5 + 0.5;
            let hosts: Vec<Host> = sessions
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    let names = ["node", "bash", "cargo", "rustc"];
                    let members: Vec<Member> = (0..if i == 1 { 5 } else { 1 + i % 4 })
                        .map(|m| Member {
                            pid: x.pid + m as u32,
                            depth: if m == 4 { 1 } else { m as u32 },
                            name: if m == 0 {
                                x.agent.to_lowercase()
                            } else {
                                names[m % names.len()].into()
                            },
                            title: (m % names.len() == 0 && m > 0)
                                .then(|| "browser-mcp".to_string()),
                            cpu: if x.data.status == "Working" {
                                (wave(i + m) * 40.0 * 10.0).round() / 10.0
                            } else {
                                0.2
                            },
                            rss: (180 + 60 * i as u64 + 40 * m as u64) << 20,
                        })
                        .collect();
                    Host {
                        pid: x.pid,
                        agent: x.agent.clone(),
                        cwd: x.data.cwd.clone(),
                        start: at - 3600 - i as i64 * 900,
                        origin: x.data.origin.clone(),
                        server: x.data.origin == "App server",
                        cpu: members.iter().map(|m| m.cpu).sum(),
                        rss: members.iter().map(|m| m.rss).sum(),
                        members,
                        live: x.live.clone(),
                        count: usize::from(x.data.status != "Running"),
                    }
                })
                .collect();
            Frame {
                at,
                home: HOME.into(),
                cpu: Some(hosts.iter().map(|h| h.cpu).sum()),
                rss: hosts.iter().map(|h| h.rss).sum(),
                cores: 16,
                hosts,
                sessions,
            }
        })
        .collect()
}
