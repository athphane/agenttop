use super::{State, dot, fmt, label, mono, theme::*};
use crate::sampler::{Member, Session};
use rune::{Color, Cursor, El, ScrollSpec, col, el, row};

const STEP: f32 = 13.;
const HEIGHT: f32 = 34.;

// A row carries the open vertical tracks from its ancestors, with an elbow to its own light.
fn branch(depth: usize, tracks: u32, opens: bool, color: Color) -> El {
    let mut rails = el().size(depth as f32 * STEP + 12., HEIGHT).a11y_hidden();
    for level in 0..depth {
        let x = level as f32 * STEP + 5.;
        let through = tracks & (1 << level) != 0;
        let end = level + 1 == depth;
        if through || end {
            rails = rails.child(
                el().absolute(x, 0.)
                    .size(1., if through { HEIGHT } else { HEIGHT / 2. })
                    .fill(tan()),
            );
        }
        if end {
            rails = rails.child(el().absolute(x, HEIGHT / 2.).size(STEP, 1.).fill(tan()));
        }
    }
    if opens {
        rails = rails.child(
            el().absolute(depth as f32 * STEP + 5., HEIGHT / 2.)
                .size(1., HEIGHT / 2.)
                .fill(tan()),
        );
    }
    rails.child(
        dot(color, 8.)
            .absolute(depth as f32 * STEP + 1., HEIGHT / 2. - 4.)
            .drop_shadow(0., 0., 7., color),
    )
}

fn line(name: String, depth: usize, tracks: u32, opens: bool, color: Color) -> El {
    entry(name, "", depth, tracks, opens, color)
}

fn entry(name: String, detail: &str, depth: usize, tracks: u32, opens: bool, color: Color) -> El {
    let mut words = col().grow(1.).min_w(0.).child(
        label(name.clone(), 13., ink())
            .w_full()
            .truncate()
            .help_when_truncated(name),
    );
    if !detail.is_empty() {
        words = words.child(label(detail, 10.5, muted()).w_full().truncate());
    }
    row()
        .w_full()
        .h(HEIGHT)
        .gap(6.)
        .items_center()
        .child(branch(depth, tracks, opens, color))
        .child(words)
}

fn link(item: El, id: String) -> El {
    item.role("button")
        .focusable(true)
        .cursor(Cursor::Pointer)
        .hover_fill(hover_bg())
        .child(mono("›", 15., accent()))
        .on_press(move |s: &mut State| s.select(id.clone()))
}

// Process groups arrive in depth-first order. A reverse pass finds which
// sibling rails continue, without scanning the remaining tree for each row.
fn tracks(members: &[Member]) -> Vec<u32> {
    let mut masks = vec![0; members.len()];
    let mut seen = 0u32;
    for (i, m) in members.iter().enumerate().rev() {
        let depth = m.depth.min(6);
        seen &= (1 << depth) - 1;
        masks[i] = seen;
        if depth > 0 {
            seen |= 1 << (depth - 1);
        }
    }
    masks
}

pub(super) fn view(s: &State, x: &Session) -> El {
    let mut body = col().w_full().px(14.).py(10.);
    if s.orbit()
        && !x.data.parent.is_empty()
        && let Some(parent) = s
            .frame
            .sessions
            .iter()
            .find(|p| p.data.sid == x.data.parent)
    {
        body = body.child(link(
            line(format!("↑  {}", parent.project), 0, 0, false, tan()),
            parent.id.clone(),
        ));
    }
    let children = &x.subagents;
    body = body.child(line(
        format!("SUBAGENTS   {:02}", children.len()),
        0,
        0,
        !children.is_empty(),
        accent(),
    ));
    for (i, a) in children.iter().enumerate() {
        let c = state_color(&a.status);
        let mut item = entry(
            a.name.clone(),
            &a.description,
            1,
            u32::from(i + 1 < children.len()),
            false,
            c,
        )
        .child(mono(a.status.clone(), 11., c))
        .help(a.description.clone());
        if s.orbit()
            && let Some(id) = &a.session
        {
            item = link(item, id.clone());
        }
        body = body.child(item);
    }
    body = body.child(super::hrule().my(10.));
    if let Some(h) = s.host_of(x.pid) {
        let shared = if h.count > 1 { "SHARED" } else { "PROCESSES" };
        body = body.child(
            row()
                .w_full()
                .items_center()
                .child(mono(format!("{shared}   {:02}", h.members.len()), 11., accent()).grow(1.))
                .child(mono("CPU    /    RAM", 10., muted())),
        );
        if h.count > 1 {
            body = body.child(super::dim(format!("Shared by {} sessions", h.count)));
        }
        let mut hidden = None;
        let masks = tracks(&h.members);
        for (i, m) in h.members.iter().enumerate() {
            if hidden.is_some_and(|d| m.depth > d) {
                continue;
            }
            hidden = None;
            let pid = m.pid;
            let has_children = h.members.get(i + 1).is_some_and(|n| n.depth > m.depth);
            let folded = has_children && s.folded.contains(&pid);
            let prefix = if folded {
                "+  "
            } else if has_children {
                "−  "
            } else {
                ""
            };
            let cpu = if s.frame.cpu.is_some() {
                format!("{:.1}%", m.cpu)
            } else {
                "—".into()
            };
            let c = if m.cpu >= 1. { glow() } else { tan() };
            let mut item = line(
                format!("{prefix}{}", m.label()),
                m.depth.min(6) as usize,
                masks[i],
                has_children && !folded,
                c,
            )
            .key(format!("proc-{pid}"))
            .child(mono(cpu, 11., c))
            .child(
                mono(fmt::mem(m.rss), 11., ink())
                    .w(72.)
                    .align(rune::Align::End),
            )
            .help(format!("{}  ·  PID {pid}", m.name));
            if folded {
                hidden = Some(m.depth);
            }
            if has_children {
                item = item
                    .role("button")
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .hover_fill(hover_bg())
                    .on_press(move |s: &mut State| {
                        if !s.folded.remove(&pid) {
                            s.folded.insert(pid);
                        }
                    });
            }
            body = body.child(item);
        }
    } else {
        body = body.child(super::dim("Process data unavailable"));
    }
    col()
        .key(format!("tree-{}", x.id))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .child(body)
        .scroll(ScrollSpec::default())
}

#[test]
fn sibling_tracks_end_at_last_child() {
    let members: Vec<_> = [0, 1, 2, 3, 2, 1, 2, 0]
        .into_iter()
        .map(|depth| Member {
            depth,
            ..Default::default()
        })
        .collect();
    assert_eq!(tracks(&members), [0, 1, 3, 3, 1, 0, 0, 0]);
}
