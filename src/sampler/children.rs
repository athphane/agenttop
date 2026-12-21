use super::{Session, log::caption};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Serialize)]
pub struct Subagent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    pub name: String,
    pub description: String,
    pub status: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default, rename_all = "camelCase")]
struct Meta {
    agent_type: String,
    description: String,
    finished: bool,
}

#[derive(Default)]
pub struct Index {
    cache: HashMap<PathBuf, (SystemTime, Meta, bool)>,
}

impl Index {
    pub fn begin(&mut self) {
        self.cache.retain(|_, (_, _, used)| std::mem::take(used));
    }

    pub fn scan(&mut self, path: &Path, now: f64) -> Vec<Subagent> {
        let root = path.with_extension("").join("subagents");
        let mut dirs = vec![root.clone()];
        let mut out = vec![];
        while let Some(dir) = dirs.pop() {
            for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
                let path = e.path();
                let Ok(kind) = e.file_type() else { continue };
                if kind.is_dir() && (dir != root || e.file_name() == "workflows") {
                    dirs.push(path);
                    continue;
                }
                let Some(id) = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| n.strip_prefix("agent-"))
                    .and_then(|n| n.strip_suffix(".meta.json"))
                else {
                    continue;
                };
                if !kind.is_file() {
                    continue;
                }
                let Ok(time) = e.metadata().and_then(|m| m.modified()) else {
                    continue;
                };
                if self.cache.get(&path).is_none_or(|c| c.0 != time) {
                    let Some(mut meta) = fs::read(&path)
                        .ok()
                        .and_then(|b| serde_json::from_slice::<Meta>(&b).ok())
                    else {
                        continue;
                    };
                    meta.agent_type = caption(&meta.agent_type);
                    meta.description = caption(&meta.description);
                    self.cache.insert(path.clone(), (time, meta, true));
                }
                let (_, m, used) = self.cache.get_mut(&path).unwrap();
                *used = true;
                let status = if m.finished {
                    "Done"
                } else if fs::metadata(dir.join(format!("agent-{id}.jsonl")))
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .is_some_and(|t| now - t.as_secs_f64() < 300.0)
                {
                    "Working"
                } else {
                    "Quiet"
                };
                out.push(Subagent {
                    session: None,
                    name: if m.agent_type.is_empty() {
                        caption(id)
                    } else {
                        m.agent_type.clone()
                    },
                    description: m.description.clone(),
                    status: status.into(),
                });
            }
        }
        out.sort_by_key(|a| a.status != "Working");
        out
    }
}

pub fn link(items: &mut [Session]) {
    let mut links: HashMap<String, Vec<Subagent>> = HashMap::new();
    for child in items
        .iter()
        .filter(|x| x.agent == "Codex" && !x.data.parent.is_empty())
    {
        let d = &child.data;
        links.entry(d.parent.clone()).or_default().push(Subagent {
            session: Some(child.id.clone()),
            name: if d.nickname.is_empty() {
                child
                    .id
                    .chars()
                    .rev()
                    .take(8)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect()
            } else {
                d.nickname.clone()
            },
            description: d.model.clone(),
            status: d.status.clone(),
        });
    }
    for parent in items.iter_mut().filter(|x| x.agent == "Codex") {
        parent.subagents = links.remove(&parent.data.sid).unwrap_or_default();
    }
}
