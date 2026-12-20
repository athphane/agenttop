//! Monitor view: session counts, CPU and memory charts, and the sortable table.

use rune::{
    Color, Cursor, Cx, El, LineCap, ScrollSpec, Shape, canvas_with, col, el, row, text, text_input,
};

use super::theme::*;
use super::{Row, Sort, State, View, button, dim, dot, fmt, hrule, label, mono, panel, tab, vrule};

pub fn summary(s: &State, slim: bool, compact: bool) -> El {
    let f = &s.frame;
    let n = f.sessions.len();
    let working = f
        .sessions
        .iter()
        .filter(|x| x.data.status == "Working")
        .count();
    let idle = f
        .sessions
        .iter()
        .filter(|x| x.data.status == "Idle")
        .count();
    let procs: usize = f.hosts.iter().map(|h| h.members.len()).sum();
    let bar = if n > 35 {
        let part = |k: usize, c: Color| el().h(7.0).grow(k as f32).fill(c);
        row()
            .w_full()
            .h(7.0)
            .child(part(working, accent()))
            .child(part(n - idle - working, amber()))
            .child(part(idle, idle_bar()))
    } else {
        row()
            .w_full()
            .h(7.0)
            .gap(3.0)
            .children(f.sessions.iter().map(|x| {
                el().h(7.0)
                    .grow(1.0)
                    .radius(1.0)
                    .fill(if x.data.status == "Idle" {
                        idle_bar()
                    } else {
                        state_color(&x.data.status)
                    })
            }))
    };
    let other = n - working - idle;
    let stats = col()
        .w(if slim { 180.0 } else { 232.0 })
        .h_full()
        .gap(5.0)
        .child(
            row()
                .w_full()
                .child(text("Sessions").font(sans(14.0, 500.0)).color(subtle()))
                .child(el().grow(1.0))
                .child(label(format!("{procs} processes"), 12.0, muted())),
        )
        .child(
            text(if s.connected || s.demo {
                n.to_string()
            } else {
                "—".into()
            })
            .font(sans(30.0, 600.0))
            .color(ink()),
        )
        .child(el().grow(1.0))
        .child(bar)
        .child(
            row()
                .w_full()
                .mt(5.0)
                .gap(6.0)
                .items_center()
                .child(dot(accent(), 7.0))
                .child(label(format!("{working} working"), 13.0, ink()))
                .child(el().grow(1.0))
                .child(dot(Color::srgb(0x8c7759), 7.0))
                .child(dim(format!("{idle} idle"))),
        )
        .child(
            label(
                format!(
                    "{} process groups{}",
                    f.hosts.len(),
                    if other > 0 {
                        format!("  ·  {other} other")
                    } else {
                        String::new()
                    }
                ),
                12.0,
                muted(),
            )
            .hidden(compact),
        );
    panel()
        .w_full()
        .h(if compact { 141.0 } else { 180.0 })
        .child(
            row()
                .w_full()
                .h_full()
                .padding(if compact { 12.0 } else { 18.0 })
                .gap(if slim { 15.0 } else { 24.0 })
                .child(stats)
                .child(vrule())
                .child(graph(s, true))
                .child(vrule())
                .child(graph(s, false)),
        )
}

fn graph_value(cpu: bool, v: f64) -> String {
    if cpu {
        format!("{v:.1}%")
    } else {
        fmt::mem(v as u64)
    }
}

fn graph(s: &State, cpu: bool) -> El {
    let tint = if cpu { accent() } else { Color::srgb(0xf2e2c2) };
    let end = s.history.last().map_or(0, |x| x.at);
    let span = s.span;
    let values: Vec<(i64, f64)> = s
        .history
        .iter()
        .filter(|x| x.at > end - span)
        .filter_map(|x| {
            if cpu {
                x.cpu.map(|c| (x.at, c as f64))
            } else {
                Some((x.at, x.rss as f64))
            }
        })
        .collect();
    let peak = values.iter().map(|v| v.1).fold(0.0, f64::max);
    let ceiling = if cpu {
        (peak / 5.0).ceil().max(1.0) * 5.0
    } else {
        let step = 134_217_728.0;
        (peak / step).ceil().max(1.0) * step
    };
    let current = values.last().map(|v| v.1);
    let caption = |t: String| mono(t, 11.0, Color::srgb(0xa58e6e));
    let hover = s.hover.filter(|(m, _)| *m == cpu).and_then(|(_, frac)| {
        let target = end as f64 - span as f64 * (1.0 - frac as f64);
        values
            .iter()
            .find(|v| (v.0 as f64 - target).abs() <= 0.55)
            .map(|v| (frac, *v))
    });
    let points = values.clone();
    let plot = canvas_with(move |[w, h], _| {
        let (pw, ph) = (w - 8.0, h - 7.0);
        let mut shape = Shape::new();
        for i in 0..3 {
            let y = (3.0 + ph * i as f32 / 2.0).floor() + 0.5;
            shape = shape.line([0.0, y], [w, y], 1.0, LineCap::Butt, Color::srgb(0x2e2419));
        }
        let mut run: Vec<[f32; 2]> = Vec::new();
        let mut prev = 0i64;
        let mut last = None;
        for (at, v) in &points {
            let x = 4.0 + pw * (1.0 - (end - at) as f32 / span as f32);
            let y = 3.0 + ph * (1.0 - (*v / ceiling) as f32);
            if at - prev > 2 && run.len() > 1 {
                shape = shape.stroke(std::mem::take(&mut run), 2.0, tint);
            } else if at - prev > 2 {
                run.clear();
            }
            run.push([x, y]);
            prev = *at;
            last = Some([x, y]);
        }
        if run.len() > 1 {
            shape = shape.stroke(run, 2.0, tint);
        }
        if let Some([x, y]) = last {
            shape = shape.fill(circle(x, y, 3.3, 16), tint);
        }
        if let Some((frac, _)) = hover {
            let x = 4.0 + pw * frac;
            shape = shape.line([x, 0.0], [x, h], 1.0, LineCap::Butt, Color::srgb(0x8a7354));
        }
        shape
    })
    .key(if cpu { "plot-cpu" } else { "plot-rss" })
    .w_full()
    .grow(1.0)
    .min_h(0.0)
    .on_pointer_move_local(move |s: &mut State, p, _| {
        s.hover = Some((cpu, ((p.x - 4.0) / (p.w - 8.0).max(1.0)).clamp(0.0, 1.0)));
    })
    .on_hover_change(move |s: &mut State, inside, _| {
        if !inside && s.hover.is_some_and(|h| h.0 == cpu) {
            s.hover = None;
        }
    });
    let tip = hover.map(|(_, (at, v))| format!("{}  {}", fmt::hms(at), graph_value(cpu, v)));
    let mut plot_area = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(9.0)
        .child(
            col()
                .h_full()
                .child(caption(if cpu {
                    format!("{ceiling}%")
                } else {
                    fmt::mem(ceiling as u64)
                }))
                .child(el().grow(1.0))
                .child(caption(if cpu { "0%".into() } else { "0".into() })),
        )
        .child(plot);
    if let Some(tip) = tip {
        plot_area = plot_area.child(
            el().absolute(0.0, -26.0)
                .h(24.0)
                .px(8.0)
                .radius(4.0)
                .fill(Color::srgb(0x3a2d20))
                .items_center()
                .child(mono(tip, 12.0, ink())),
        );
    }
    col()
        .grow(1.0)
        .w(400.0)
        .shrink()
        .h_full()
        .gap(2.0)
        .child(
            row()
                .w_full()
                .child(
                    text(if cpu { "CPU usage" } else { "Memory · RSS" })
                        .font(sans(14.0, 500.0))
                        .color(subtle()),
                )
                .child(el().grow(1.0))
                .child(mono(
                    if values.is_empty() {
                        "Sampling…".into()
                    } else {
                        format!("Peak {}", graph_value(cpu, peak))
                    },
                    12.0,
                    Color::srgb(0xa58e6e),
                )),
        )
        .child(
            text(current.map_or("—".into(), |v| graph_value(cpu, v)))
                .font(sans(26.0, 600.0))
                .color(ink()),
        )
        .child(plot_area)
        .child(
            row()
                .w_full()
                .child(label(
                    if span == 60 { "60s ago" } else { "5m ago" },
                    12.0,
                    Color::srgb(0xa58e6e),
                ))
                .child(el().grow(1.0))
                .child(label(
                    if end > 0 { fmt::hms(end) } else { "—".into() },
                    12.0,
                    Color::srgb(0xa58e6e),
                )),
        )
}

fn header_cell(s: &State, caption: &str, sort: Sort, numeric: bool) -> El {
    let marker = if s.sort == Some(sort) {
        if s.ascending { " ↑" } else { " ↓" }
    } else {
        ""
    };
    let t = text(format!("{caption}{marker}"))
        .font(sans(12.0, 500.0))
        .color(muted());
    let t = if numeric {
        t.align(rune::Align::End).w_full()
    } else {
        t
    };
    row()
        .key(format!("sort-{caption}"))
        .role("button")
        .label(format!("Sort by {caption}"))
        .cursor(Cursor::Pointer)
        .items_center()
        .child(t)
        .on_press(move |s: &mut State| {
            s.ascending = if s.sort == Some(sort) {
                !s.ascending
            } else {
                !numeric
            };
            s.sort = Some(sort);
        })
}

pub fn table(s: &State, cx: &mut Cx<State>, window_w: f32) -> El {
    let table_w = cx.layout_size("table").map_or(window_w * 0.6, |[w, _]| w);
    let rows = s.rows();
    let procs: usize = s.frame.hosts.iter().map(|h| h.members.len()).sum();
    let pv = s.view == View::Processes;
    let av = s.view == View::Activity;
    let wide = table_w > 730.0;
    let search = text_input(&s.search, sans(13.0, 400.0))
        .key("filter")
        .label("Filter rows")
        .single_line()
        .align_y(rune::Align::Center)
        .on_edit(|s: &mut State| &mut s.search)
        .placeholder(
            if window_w < 1120.0 {
                "Filter…"
            } else {
                "Filter   Ctrl+F"
            },
            muted(),
        )
        .color(ink())
        .selection_color(selection_bg())
        .w(if table_w < 600.0 {
            114.0
        } else if table_w < 720.0 {
            136.0
        } else {
            190.0
        })
        .h(32.0)
        .px(10.0)
        .radius(5.0)
        .fill(window_bg())
        .border(1.0, field_border())
        .focus_border(accent())
        .on_escape(|s: &mut State, tx| {
            s.search = rune::TextEdit::default();
            tx.blur();
        });
    let tabs = row()
        .w_full()
        .padding(10.0)
        .gap(2.0)
        .items_center()
        .child(
            tab(
                "sessions",
                format!("Sessions  {}", s.frame.sessions.len()),
                s.view == View::Sessions,
                36.0,
            )
            .on_press(|s: &mut State| s.show_view(View::Sessions)),
        )
        .child(
            tab("activity", "Activity", av, 36.0)
                .on_press(|s: &mut State| s.show_view(View::Activity)),
        )
        .child(
            tab("processes", format!("Processes  {procs}"), pv, 36.0)
                .on_press(|s: &mut State| s.show_view(View::Processes)),
        )
        .child(el().grow(1.0))
        .child(
            button(
                "working",
                if s.working_only {
                    "✓ Working"
                } else {
                    "Working"
                },
                s.working_only,
                false,
            )
            .hidden(pv || av || table_w <= 575.0)
            .on_press(|s: &mut State| s.working_only = !s.working_only),
        )
        .child(search);
    let headers = row()
        .w_full()
        .h(37.0)
        .px(18.0)
        .gap(12.0)
        .items_center()
        .child(
            header_cell(
                s,
                if pv { "Agent / PID" } else { "Project / Agent" },
                Sort::Name,
                false,
            )
            .grow(1.25)
            .min_w(0.0),
        )
        .child(
            header_cell(
                s,
                if pv {
                    "Group"
                } else if av {
                    "Event"
                } else {
                    "Activity"
                },
                Sort::State,
                false,
            )
            .grow(1.0)
            .min_w(0.0),
        )
        .child(
            header_cell(
                s,
                if pv { "Directory" } else { "Model" },
                Sort::Third,
                false,
            )
            .w(143.0)
            .hidden(!wide),
        )
        .child(
            header_cell(s, if pv { "CPU" } else { "Tokens" }, Sort::Number, true)
                .w(75.0)
                .hidden(av),
        )
        .child(
            header_cell(
                s,
                if pv {
                    "Memory"
                } else if av {
                    "Time"
                } else {
                    "Last"
                },
                Sort::Time,
                true,
            )
            .w(if pv {
                92.0
            } else if av {
                90.0
            } else {
                64.0
            }),
        );
    let selected = s.selected().map(|r| r.key()).unwrap_or_default();
    let compact = cx.window_size().1 < 730.0;
    let list = if rows.is_empty() {
        let filtered = !s.search.text.is_empty() || s.working_only;
        let title = if !s.connected && !s.demo {
            "Reading local processes…"
        } else if filtered {
            "No matches"
        } else if av {
            "No recent activity"
        } else if pv {
            "No open agents"
        } else {
            "No open sessions"
        };
        col()
            .w_full()
            .grow(1.0)
            .center()
            .gap(8.0)
            .child(text(title).font(sans(15.0, 600.0)).color(ink()))
            .child(dim(if filtered {
                "Clear the filters to see all rows."
            } else {
                "Start a local coding agent to see it here."
            }))
            .child(
                button("clear-filters", "Clear filters", false, true)
                    .hidden(!filtered)
                    .on_press(|s: &mut State| {
                        s.search = rune::TextEdit::default();
                        s.working_only = false;
                    }),
            )
    } else {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .children(
                rows.iter()
                    .map(|r| table_row(s, r, &selected, wide, compact)),
            )
            .scroll(ScrollSpec::default())
    };
    col()
        .key("table")
        .w_full()
        .h_full()
        .child(tabs)
        .child(hrule())
        .child(headers)
        .child(hrule())
        .child(list)
}

fn kind_caption(kind: &str) -> &'static str {
    match kind {
        "tool" => "Tool call",
        "return" => "Tool result",
        "done" => "Complete",
        "note" => "Update",
        "start" => "New turn",
        "stop" => "Stopped",
        "error" => "Error",
        _ => "",
    }
}

#[allow(clippy::type_complexity)]
fn table_row(s: &State, r: &Row<'_>, selected: &str, wide: bool, compact: bool) -> El {
    let key = r.key();
    let picked = key == selected;
    let now = s.frame.at;
    let (title, sub, dot_color, state, state_color_, note, third, number, time, date): (
        String,
        String,
        Option<Color>,
        String,
        Color,
        String,
        String,
        Option<String>,
        String,
        Option<String>,
    ) = match r {
        Row::Host(h) => (
            h.agent.clone(),
            format!("PID {}", h.pid),
            None,
            h.origin.clone(),
            ink(),
            if h.members.len() == 1 {
                "1 process".into()
            } else {
                format!("{} processes", h.members.len())
            },
            crate::sampler::short_path(&h.cwd, &s.frame.home),
            Some(if s.frame.cpu.is_none() {
                "—".into()
            } else {
                format!("{:.1}%", h.cpu)
            }),
            fmt::mem(h.rss),
            None,
        ),
        Row::Event(x, i) => {
            let e = &x.events[*i];
            (
                x.project.clone(),
                format!("{}  ·  {}", x.agent, x.data.origin),
                Some(event_color(e.kind)),
                e.text.clone(),
                ink(),
                kind_caption(e.kind).into(),
                if x.data.model.is_empty() {
                    "—".into()
                } else {
                    x.data.model.clone()
                },
                None,
                fmt::hms(e.at),
                Some(fmt::clock(e.at, "%d %b")),
            )
        }
        Row::Session(x) => (
            x.project.clone(),
            format!("{}  ·  {}", x.agent, x.data.origin),
            Some(state_color(&x.data.status)),
            x.data.status.clone(),
            state_color(&x.data.status),
            x.live
                .first()
                .map(|a| a.command.lines().next().unwrap_or("").to_string())
                .or_else(|| x.events.first().map(|e| e.text.clone()))
                .unwrap_or_else(|| "Process only".into()),
            if x.data.model.is_empty() {
                "—".into()
            } else {
                x.data.model.clone()
            },
            Some(fmt::count(x.data.tokens)),
            fmt::age(now, x.data.last),
            None,
        ),
    };
    let pv = matches!(r, Row::Host(_));
    let height = if compact || matches!(r, Row::Event(..)) {
        56.0
    } else {
        66.0
    };
    let time_w = if pv {
        92.0
    } else if date.is_some() {
        90.0
    } else {
        64.0
    };
    let mut state_line = row().w_full().gap(7.0).items_center();
    if let Some(c) = dot_color {
        state_line = state_line.child(dot(c, 7.0));
    }
    state_line = state_line.child(
        text(state.clone())
            .font(sans(13.0, 400.0))
            .color(state_color_)
            .truncate()
            .shrink()
            .help_when_truncated(state),
    );
    let third_el = if pv {
        label(third.clone(), 13.0, muted())
            .truncate_head()
            .help_when_truncated(third)
    } else {
        label(third.clone(), 13.0, muted())
            .truncate()
            .help_when_truncated(third)
    };
    let mut time_col = col().w(time_w).items_end().child(mono(time, 13.0, muted()));
    if let Some(d) = date {
        time_col = time_col.child(label(d, 11.0, muted()));
    }
    let key_for_press = key.clone();
    row()
        .key(format!("row-{key}"))
        .role("row")
        .a11y_selected(picked)
        .w_full()
        .h(height)
        .px(18.0)
        .gap(12.0)
        .items_center()
        .fill(if picked {
            row_picked()
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(if picked { row_picked() } else { row_hover() })
        .border_sides([0.0, 0.0, 1.0, if picked { 2.0 } else { 0.0 }], row_rule())
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
            tx.blur();
            s.choose(key_for_press.clone());
        })
        .child(if picked {
            el().absolute(0.0, 0.0).w(2.0).h(height).fill(accent())
        } else {
            el().hidden(true)
        })
        .child(
            col()
                .grow(1.25)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(title.clone())
                        .font(sans(14.0, 600.0))
                        .color(ink())
                        .truncate()
                        .help_when_truncated(title),
                )
                .child(label(sub, 12.0, muted()).truncate()),
        )
        .child(
            col().grow(1.0).min_w(0.0).gap(3.0).child(state_line).child(
                label(note.clone(), 12.0, muted())
                    .truncate()
                    .help_when_truncated(note),
            ),
        )
        .child(third_el.w(143.0).hidden(!wide))
        .child(match number {
            Some(n) => mono(n, 13.0, ink()).align(rune::Align::End).w(75.0),
            None => el().hidden(true),
        })
        .child(time_col)
}
