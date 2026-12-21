//! The inspector: a session's commands, files and stats, or a process group.

use rune::{Color, Cursor, El, ScrollSpec, Tx, col, el, row, text, text_input};

use crate::sampler::log::Action;
use crate::sampler::redact::FileInfo;
use crate::sampler::{Host, Session, short_path};

use super::theme::*;
use super::{Detail, Row, State, View, button, dim, dot, fmt, hrule, label, mono, tab};

fn field(caption: impl Into<String>, value: impl Into<String>) -> El {
    let value = value.into();
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(dim(caption))
        .child(
            mono(value.clone(), 13.0, ink())
                .align(rune::Align::End)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .help_when_truncated(value),
        )
}

fn section(t: impl Into<String>) -> El {
    text(t.into().to_uppercase())
        .font(sans(13.0, 500.0).tracking(2.2))
        .color(ink())
}

pub fn view(s: &State) -> El {
    let pv = s.view == View::Processes;
    let session = if pv { None } else { s.selected_session() };
    let host_row = if pv {
        s.selected()
            .and_then(|r| if let Row::Host(h) = r { Some(h) } else { None })
    } else {
        None
    };
    let title = if pv {
        "Process inspector".to_string()
    } else {
        session.map_or("Session inspector".into(), |x| x.project.clone())
    };
    let copy_value = if pv {
        host_row.map(|h| h.pid.to_string())
    } else {
        session
            .map(|x| x.data.sid.clone())
            .filter(|v| !v.is_empty())
    };
    let copied = s.copied_until > s.clock;
    let mut head = row()
        .w_full()
        .h(56.0)
        .pl(17.0)
        .pr(12.0)
        .items_center()
        .child(
            section(title.clone())
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .help_when_truncated(title),
        );
    if let Some(value) = copy_value {
        head = head.child(
            button(
                "copy-id",
                if copied {
                    "Copied"
                } else if pv {
                    "Copy PID"
                } else {
                    "Copy ID"
                },
                false,
                false,
            )
            .on_press(move |s: &mut State, tx: &mut Tx| {
                tx.copy(value.clone());
                s.copied_until = s.clock + 1.4;
                tx.wake_after(std::time::Duration::from_millis(1500));
            }),
        );
    }
    let mut out = col().w_full().h_full().child(head).child(hrule());
    match (session, pv) {
        (Some(x), false) => {
            let now = s.frame.at;
            out = out.child(
                col()
                    .w_full()
                    .px(13.0)
                    .pt(10.0)
                    .gap(5.0)
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .items_center()
                            .child(dot(state_color(&x.data.status), 7.0))
                            .child(
                                dim(format!(
                                    "{}  ·  {}  ·  {}",
                                    x.agent, x.data.origin, x.data.status
                                ))
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate(),
                            )
                            .child(mono(fmt::age(now, x.data.last), 12.0, muted())),
                    )
                    .child(
                        mono(short_path(&x.data.cwd, &s.frame.home), 11.0, muted())
                            .w_full()
                            .truncate_middle()
                            .help_when_truncated(x.data.cwd.clone()),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(10.0)
                            .child(
                                tab("commands", "Commands", s.detail == Detail::Commands, 36.0)
                                    .px(3.0)
                                    .on_press(|s: &mut State| s.detail = Detail::Commands),
                            )
                            .child(
                                tab("files", "Files", s.detail == Detail::Files, 36.0)
                                    .px(3.0)
                                    .on_press(|s: &mut State| s.detail = Detail::Files),
                            )
                            .child(
                                tab("tasks", "Tasks", s.detail == Detail::Tasks, 36.0)
                                    .px(3.0)
                                    .on_press(|s: &mut State| s.detail = Detail::Tasks),
                            )
                            .child(
                                tab("tree", "Tree", s.detail == Detail::Tree, 36.0)
                                    .px(3.0)
                                    .on_press(|s: &mut State| s.detail = Detail::Tree),
                            )
                            .child(
                                tab("stats", "Stats", s.detail == Detail::Stats, 36.0)
                                    .px(3.0)
                                    .on_press(|s: &mut State| s.detail = Detail::Stats),
                            ),
                    ),
            );
            if s.detail == Detail::Tree {
                out = out.child(super::tree::view(s, x));
            } else if s.detail == Detail::Tasks {
                out = out.child(tasks(x));
            } else if s.detail == Detail::Stats {
                out = out.child(stats(s, x));
            } else {
                out = out.child(action_list(s, x, s.detail == Detail::Files));
            }
        }
        _ => match host_row {
            Some(h) => out = out.child(process(s, h)),
            None => out = out.child(col().w_full().grow(1.0).center().child(dim("No selection"))),
        },
    }
    out
}

fn tasks(x: &Session) -> El {
    let list = &x.data.tasks;
    let mut body = col()
        .w_full()
        .px(16.0)
        .py(18.0)
        .gap(10.0)
        .child(section(format!(
            "Tasks   {} / {}",
            x.data.done(),
            list.len()
        )));
    if list.is_empty() {
        body = body.child(dim("No plan recorded"));
    } else {
        body = body.child(row().w_full().gap(2.0).children(list.iter().map(|t| {
            el().grow(1.0).h(3.0).fill(match t.status {
                "Done" => cream(),
                "Working" => accent(),
                _ => rule(),
            })
        })));
    }
    for (i, t) in list.iter().enumerate() {
        let active = t.status == "Working";
        let color = match t.status {
            "Done" => cream(),
            "Working" => accent(),
            _ => muted(),
        };
        body = body.child(
            col()
                .w_full()
                .gap(4.0)
                .px(8.0)
                .py(8.0)
                .radius(4.0)
                .fill(if active {
                    Color::srgba(0xf5b83d1c)
                } else {
                    Color::srgba(0x00000000)
                })
                .child(
                    row()
                        .items_center()
                        .gap(8.0)
                        .child(dot(color, 6.0))
                        .child(mono(
                            format!("{:02}   {}", i + 1, t.status.to_uppercase()),
                            11.0,
                            color,
                        )),
                )
                .child(label(t.title.clone(), 14.0, ink()).w_full()),
        );
    }
    body = body
        .child(hrule())
        .child(section(format!("Subagents   {:02}", x.subagents.len())));
    if x.subagents.is_empty() {
        body = body.child(dim("No subagents recorded"));
    }
    for a in &x.subagents {
        let color = state_color(&a.status);
        body = body.child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(dot(color, 7.0))
                .child(
                    label(a.name.clone(), 14.0, ink())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate()
                        .help_when_truncated(a.name.clone()),
                )
                .child(mono(a.status.clone(), 12.0, color)),
        );
        if !a.description.is_empty() {
            body = body.child(dim(a.description.clone()).w_full());
        }
        body = body.child(hrule());
    }
    col()
        .key(format!("tasks-{}", x.id))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(body)
        .scroll(ScrollSpec::default())
}
fn stats(s: &State, x: &Session) -> El {
    let host = s.host_of(x.pid);
    let d = &x.data;
    let mut body = col().w_full().px(17.0).py(15.0).gap(10.0);
    if !d.sid.is_empty() {
        body = body.child(field(
            x.agent.clone(),
            format!("{}  ·  {}", d.origin, tail(&d.sid, 8)),
        ));
    }
    body = body.child(field(
        "Model",
        if d.model.is_empty() {
            "—".into()
        } else {
            d.model.clone()
        },
    ));
    if !d.branch.is_empty() {
        body = body.child(field("Branch", d.branch.clone()));
    }
    body = body.child(hrule().my(4.0));
    body = body.child(pid_line(s, host));
    let pid = x.pid;
    let shared = host.map_or(0, |h| h.count);
    body = body.child(
        button(
            "inspectGroup",
            format!(
                "{}    →",
                if shared > 1 {
                    format!("Shared by {shared} sessions")
                } else {
                    "Process group".into()
                }
            ),
            false,
            true,
        )
        .w_full()
        .on_press(move |s: &mut State| {
            s.show_view(View::Processes);
            s.select(pid.to_string());
        }),
    );
    body = body.child(hrule().my(4.0));
    let ctx = format!(
        "{}{}",
        fmt::count(d.context),
        d.limit
            .map_or(String::new(), |l| format!(" / {}", fmt::count(Some(l))))
    );
    body = body.child(
        row()
            .w_full()
            .items_center()
            .child(section("Last context"))
            .child(el().grow(1.0))
            .child(mono(ctx, 13.0, muted())),
    );
    if let (Some(c), Some(l)) = (d.context, d.limit.filter(|l| *l > 0)) {
        let frac = (c as f32 / l as f32).clamp(0.0, 1.0);
        body = body.child(
            row()
                .w_full()
                .h(5.0)
                .radius(2.0)
                .fill(Color::srgb(0x3a2d20))
                .child(
                    el().h(5.0)
                        .grow(frac.max(0.0001))
                        .radius(2.0)
                        .fill(if frac > 0.85 { amber() } else { accent() }),
                )
                .child(el().h(5.0).grow((1.0 - frac).max(0.0001))),
        );
    }
    body = body
        .child(field("Input tokens", fmt::count(d.input)))
        .child(field("Of which cached", fmt::count(d.cached)))
        .child(field("Output tokens", fmt::count(d.output)))
        .child(hrule().my(5.0))
        .child(section("Recent activity"));
    if x.events.is_empty() {
        body = body.child(dim("No session activity available."));
    }
    for e in &x.events {
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(mono(fmt::hms(e.at), 12.0, muted()))
                .child(dot(
                    if e.kind == "error" {
                        danger()
                    } else if matches!(e.kind, "tool" | "done") {
                        accent()
                    } else {
                        Color::srgb(0x6a5640)
                    },
                    5.0,
                ))
                .child(
                    label(
                        e.text.clone(),
                        13.0,
                        if e.kind == "return" { muted() } else { ink() },
                    )
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate()
                    .help_when_truncated(e.text.clone()),
                ),
        );
    }
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(body)
        .scroll(ScrollSpec::default())
}

fn tail(s: &str, n: usize) -> String {
    let count = s.chars().count();
    s.chars().skip(count.saturating_sub(n)).collect()
}

fn pid_line(s: &State, host: Option<&Host>) -> El {
    let pid = host.map_or("—".into(), |h| h.pid.to_string());
    let cpu = match (s.frame.cpu, host) {
        (Some(_), Some(h)) => format!("{:.1}% CPU", h.cpu),
        _ => "—".into(),
    };
    row()
        .w_full()
        .items_center()
        .child(
            text(format!("PID {pid}"))
                .font(mono_font(13.0))
                .color(ink()),
        )
        .child(el().grow(1.0))
        .child(label(
            format!("{cpu}  ·  {}", fmt::mem(host.map_or(0, |h| h.rss))),
            12.0,
            muted(),
        ))
}

fn process(s: &State, h: &Host) -> El {
    let mut body = col()
        .w_full()
        .px(17.0)
        .py(15.0)
        .gap(10.0)
        .child(
            text(format!("{} · {}", h.agent, h.origin).to_uppercase())
                .font(sans(15.0, 500.0).tracking(2.2))
                .color(ink())
                .wrap(),
        )
        .child(
            mono(short_path(&h.cwd, &s.frame.home), 12.0, muted())
                .w_full()
                .wrap_anywhere()
                .selectable(true),
        );
    for a in &h.live {
        body = body.child(
            mono(
                format!("{}  {}", a.pid.unwrap_or(0), a.command),
                12.0,
                accent(),
            )
            .w_full()
            .wrap_anywhere(),
        );
    }
    body = body.child(field("Uptime", fmt::age(s.frame.at, h.start)));
    if h.count > 0 {
        let pid = h.pid;
        body = body.child(
            button(
                "view-sessions",
                format!("View sessions ({})    →", h.count),
                false,
                true,
            )
            .w_full()
            .on_press(move |s: &mut State| {
                s.show_view(View::Sessions);
                s.search = rune::TextEdit::new(pid.to_string());
            }),
        );
    }
    body = body
        .child(hrule().my(4.0))
        .child(pid_line(s, Some(h)))
        .child(hrule().my(4.0))
        .child(section("Processes"));
    for m in &h.members {
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(mono(m.pid.to_string(), 12.0, muted()))
                .child(
                    label(
                        format!("{}{}", "  ".repeat(m.depth.min(3) as usize), m.name),
                        13.0,
                        ink(),
                    )
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
                )
                .child(mono(
                    format!("{:.1}%  {}", m.cpu, fmt::mem(m.rss)),
                    12.0,
                    muted(),
                )),
        );
    }
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(body)
        .scroll(ScrollSpec::default())
}

/// Commands or file operations: live commands first, then logged ones, newest first.
fn action_list(s: &State, x: &Session, files: bool) -> El {
    let q = s.action_search.text.trim().to_lowercase();
    let event_seq = s.selected().and_then(|r| {
        if let Row::Event(x, i) = r {
            Some(x.events[i].seq as i64)
        } else {
            None
        }
    });
    let mut records: Vec<(&Action, Option<&FileInfo>)> = Vec::new();
    for a in x.live.iter().chain(&x.actions) {
        if files {
            for f in &a.files {
                if format!("{} {} {}", f.path, f.operation, a.cwd)
                    .to_lowercase()
                    .contains(&q)
                {
                    records.push((a, Some(f)));
                }
            }
        } else if !a.command.is_empty()
            && format!("{} {}", a.command, a.cwd)
                .to_lowercase()
                .contains(&q)
        {
            records.push((a, None));
        }
    }
    let search = text_input(&s.action_search, sans(13.0, 400.0))
        .key("actionSearch")
        .label("Filter commands or files")
        .single_line()
        .align_y(rune::Align::Center)
        .on_edit(|s: &mut State| &mut s.action_search)
        .placeholder(
            if files {
                "Filter paths or operations…"
            } else {
                "Filter commands…"
            },
            muted(),
        )
        .color(ink())
        .selection_color(selection_bg())
        .w_full()
        .h(31.0)
        .px(10.0)
        .radius(5.0)
        .fill(window_bg())
        .border(1.0, field_border())
        .focus_border(accent())
        .on_escape(|s: &mut State, tx| {
            s.action_search = rune::TextEdit::default();
            tx.blur();
        });
    let list = if records.is_empty() {
        col().w_full().grow(1.0).center().px(8.0).child(
            label(
                if !q.is_empty() {
                    "No matches"
                } else if files {
                    "No file operations in the recent log."
                } else {
                    "No commands in the recent log."
                },
                13.0,
                Color::srgb(0xae977a),
            )
            .wrap(),
        )
    } else {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .children(
                records
                    .iter()
                    .map(|(a, f)| action_row(s, a, *f, event_seq == Some(a.seq))),
            )
            .scroll(ScrollSpec::default())
    };
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(13.0)
        .gap(9.0)
        .child(search)
        .child(list)
}

fn action_row(s: &State, a: &Action, f: Option<&FileInfo>, selected: bool) -> El {
    let key = format!("{}-{}", a.seq, f.map_or("", |f| f.path.as_str()));
    let open = s.expanded == key;
    let failed = matches!(a.outcome.as_str(), "Failed" | "Declined");
    let inferred = f.is_some_and(|f| f.inferred);
    let status_color = if failed {
        red()
    } else if inferred {
        gold()
    } else if a.outcome == "Running" {
        accent()
    } else {
        Color::srgb(0xd8c6a4)
    };
    let status = match f {
        Some(f) => format!(
            "{} · {}",
            f.operation,
            if inferred { "Inferred" } else { &a.outcome }
        ),
        None => a.code.map_or(a.outcome.clone(), |c| format!("Exit {c}")),
    };
    let (value, value_color) = match f {
        Some(f) => (
            short_path(&f.path, &s.frame.home),
            if f.operation == "Read" {
                blue()
            } else {
                gold()
            },
        ),
        None => (a.command.clone(), Color::srgb(0xf3e6cc)),
    };
    let home = &s.frame.home;
    let place = format!(
        "{}{}",
        a.pid.map_or(String::new(), |p| format!("PID {p}  ")),
        if a.cwd.is_empty() {
            String::new()
        } else {
            short_path(&a.cwd, home)
        }
    );
    let mut body = col().w_full().pr(10.0).py(10.0).gap(5.0).child(
        row()
            .w_full()
            .gap(7.0)
            .child(mono(
                fmt::clock(a.at, "%d %b  %H:%M:%S"),
                11.0,
                Color::srgb(0xa58e6e),
            ))
            .child(el().grow(1.0))
            .child(text(status).font(sans(12.0, 500.0)).color(status_color)),
    );
    // Offer details only when the row holds something back.
    let more = inferred
        || f.is_some() && !a.command.is_empty()
        || value.lines().count() > 3
        || value.chars().count() > 90
        || place.chars().count() > 34;
    let value_el = mono(value, 13.0, value_color).w_full().wrap_anywhere();
    body = body.child(if open || !more {
        value_el.selectable(true)
    } else {
        value_el.max_lines(3)
    });
    if open && f.is_some() && !a.command.is_empty() {
        body = body.child(
            mono(a.command.clone(), 12.0, Color::srgb(0xdcc8a4))
                .w_full()
                .wrap_anywhere()
                .selectable(true),
        );
    }
    let toggle_key = key.clone();
    let place_el = mono(place, 11.0, Color::srgb(0x9c8669))
        .grow(1.0)
        .min_w(0.0);
    body = body.child(
        row()
            .w_full()
            .gap(8.0)
            .child(if open {
                place_el.wrap_anywhere()
            } else {
                place_el.truncate_middle()
            })
            .child(
                text(if open { "Less" } else { "Details" })
                    .font(sans(12.0, 400.0))
                    .color(accent())
                    .key(format!("expand-{key}"))
                    .role("button")
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut State| {
                        s.expanded = if s.expanded == toggle_key {
                            String::new()
                        } else {
                            toggle_key.clone()
                        };
                    })
                    .hidden(!more),
            ),
    );
    if open && inferred {
        body = body.child(label(
            format!(
                "Shell target · {}{}",
                a.outcome,
                a.code.map_or(String::new(), |c| format!(" (exit {c})"))
            ),
            12.0,
            Color::srgb(0xc9b38f),
        ));
    }
    col()
        .key(format!("action-{key}"))
        .w_full()
        .fill(if selected || open {
            Color::srgb(0x3a2a12)
        } else {
            Color::TRANSPARENT
        })
        .border_sides([0.0, 0.0, 1.0, 0.0], Color::srgb(0x2e2419))
        .child(body)
}
