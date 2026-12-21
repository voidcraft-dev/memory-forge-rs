//! A request-scoped overlay: renaming a thread does not change the rollout fingerprint.
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};

use super::{newest_codex_database, SessionListItem};

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Metadata {
    pub title: Option<String>,
    pub project_id: Option<String>,
    pub project_name: Option<String>,
}

#[derive(Default)]
struct Catalog {
    // Some(None) represents an explicit reset, not a missing index entry.
    names: HashMap<String, Option<String>>,
    threads: HashMap<String, Thread>,
    projects: HashMap<String, String>,
    roots: HashMap<String, Option<String>>,
}

struct Thread {
    name: Option<String>,
    project: Option<String>,
    rollout: Option<String>,
}

fn name(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty() && value.len() <= 2048 && !value.chars().any(char::is_control))
        .then(|| value.to_owned())
}

fn normalized(path: &str) -> String {
    let path = path.replace('\\', "/");
    let path = path
        .strip_prefix("//?/")
        .unwrap_or(&path)
        .trim_end_matches('/');
    if path.as_bytes().get(1) == Some(&b':') || path.starts_with("//") {
        path.to_lowercase()
    } else {
        path.to_owned()
    }
}

fn regular(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_file())
}

fn read_index(home: &Path, ids: &HashSet<&str>) -> HashMap<String, Option<String>> {
    #[derive(Deserialize)]
    struct Entry {
        id: String,
        thread_name: String,
    }
    const MAX: u64 = 8 * 1024 * 1024;
    let path = home.join("session_index.jsonl");
    let mut names = HashMap::new();
    if !regular(&path) {
        return names;
    }
    // The index is append-only. Keep recent renames even when the file grows
    // beyond the read budget, discarding any partial line at the boundary.
    let Ok(mut file) = File::open(path) else {
        return names;
    };
    let Ok(len) = file.metadata().map(|m| m.len()) else {
        return names;
    };
    let offset = len.saturating_sub(MAX + 1);
    let mut data = Vec::new();
    if file.seek(SeekFrom::Start(offset)).is_err()
        || file.take(len - offset).read_to_end(&mut data).is_err()
    {
        return names;
    }
    let mut lines = data
        .strip_prefix(b"\xef\xbb\xbf")
        .unwrap_or(&data)
        .split(|&b| b == b'\n');
    if len > MAX {
        lines.next();
    }
    for line in lines {
        if line.len() > 16384 {
            continue;
        }
        let Ok(entry) = serde_json::from_slice::<Entry>(line) else {
            continue;
        };
        if !ids.contains(entry.id.as_str()) {
            continue;
        }
        let title = name(&entry.thread_name);
        if title.is_some() || entry.thread_name.trim().is_empty() {
            names.insert(entry.id, title);
        }
    }
    names
}

fn columns(db: &Connection, table: &str) -> rusqlite::Result<HashSet<String>> {
    let mut stmt = db.prepare("SELECT name FROM pragma_table_info(?1)")?;
    let rows = stmt.query_map([table], |row| row.get(0))?;
    rows.collect()
}

impl Catalog {
    fn load(home: &Path, ids: &HashSet<&str>, projects: bool) -> Self {
        let mut result = newest_codex_database(home, "state")
            .filter(|path| regular(path))
            .and_then(|path| Self::database(&path, ids, projects).ok())
            .unwrap_or_default();
        result.names = read_index(home, ids);
        result
    }

    fn database(path: &Path, ids: &HashSet<&str>, projects: bool) -> rusqlite::Result<Self> {
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut sidecar = path.as_os_str().to_owned();
            sidecar.push(suffix);
            if Path::new(&sidecar)
                .symlink_metadata()
                .is_ok_and(|m| !m.is_file())
            {
                return Err(rusqlite::Error::InvalidPath(path.to_owned()));
            }
        }
        let mut db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.busy_timeout(Duration::from_millis(50))?;
        db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")?;
        let tx = db.transaction()?;
        let mut result = Self::default();
        let cols = columns(&tx, "threads")?;
        if cols.contains("id") && (cols.contains("name") || cols.contains("project_id")) {
            // threads.title can be generated from the first prompt. Only name is a rename.
            let fields = ["name", "project_id", "rollout_path"].map(|c| {
                if cols.contains(c) {
                    c
                } else {
                    "NULL"
                }
            });
            // One parameter for the page, including subagents. Avoid a full thread scan
            // per session and SQLite's variable limit for large search requests.
            let mut stmt = tx.prepare(&format!(
                "SELECT id,{} FROM threads WHERE id IN (SELECT value FROM json_each(?1))",
                fields.join(",")
            ))?;
            let mut rows = stmt.query([serde_json::json!(ids).to_string()])?;
            while let Some(row) = rows.next()? {
                let Ok(id) = row.get::<_, String>(0) else {
                    continue;
                };
                result.threads.insert(
                    id,
                    Thread {
                        name: row.get::<_, String>(1).ok().and_then(|s| name(&s)),
                        project: row.get(2).ok(),
                        rollout: row.get(3).ok(),
                    },
                );
            }
        }
        if !projects {
            return Ok(result);
        }
        let projects = columns(&tx, "projects")?;
        if projects.contains("id") && projects.contains("name") {
            let mut stmt = tx.prepare("SELECT id,name FROM projects LIMIT 10000")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                if let (Ok(id), Ok(label)) = (row.get::<_, String>(0), row.get::<_, String>(1)) {
                    if let Some(label) = name(&label) {
                        result.projects.insert(id, label);
                    }
                }
            }
        }
        let roots = columns(&tx, "project_roots")?;
        if roots.contains("project_id") && roots.contains("path") {
            let mut stmt = tx.prepare("SELECT project_id,path FROM project_roots LIMIT 50000")?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                let (Ok(id), Ok(path)) = (row.get::<_, String>(0), row.get::<_, String>(1)) else {
                    continue;
                };
                if result.projects.contains_key(&id) {
                    result
                        .roots
                        .entry(normalized(&path))
                        .and_modify(|old| {
                            if old.as_ref() != Some(&id) {
                                *old = None;
                            }
                        })
                        .or_insert(Some(id));
                }
            }
        }
        Ok(result)
    }

    fn root(&self, cwd: &str) -> Option<&String> {
        let cwd = normalized(cwd);
        let mut path = cwd.as_str();
        while !path.is_empty() {
            if let Some(project) = self.roots.get(path) {
                // Stop at an ambiguous root rather than guessing a parent.
                return project.as_ref();
            }
            path = path.rsplit_once('/')?.0;
        }
        None
    }

    fn resolve(&self, id: &str, key: &str, cwd: &str) -> Metadata {
        let thread = self.threads.get(id).filter(|t| {
            t.rollout.as_deref().is_none_or(|path| {
                normalized(path).trim_end_matches(".zst")
                    == normalized(key).trim_end_matches(".zst")
            })
        });
        let title = self
            .names
            .get(id)
            .cloned()
            .unwrap_or_else(|| thread.and_then(|t| t.name.clone()));
        let project = thread
            .and_then(|t| t.project.as_ref())
            .filter(|p| self.projects.contains_key(*p))
            .or_else(|| self.root(cwd));
        Metadata {
            title,
            project_id: project.cloned(),
            project_name: project.and_then(|p| self.projects.get(p)).cloned(),
        }
    }

    fn apply(&self, items: &mut [SessionListItem], out: &mut HashMap<String, Metadata>) {
        for item in items {
            let meta = self.resolve(&item.session_id, &item.session_key, &item.cwd);
            if item.alias_title.is_empty() {
                if let Some(title) = &meta.title {
                    item.display_title.clone_from(title);
                }
            }
            if meta.title.is_some() || meta.project_name.is_some() {
                out.insert(item.session_key.clone(), meta);
            }
            if let Some(group) = &mut item.agent_group {
                self.apply(&mut group.children, out);
            }
        }
    }
}

pub(crate) fn decorate(
    platform: &str,
    settings: &crate::settings::AppSettings,
    items: &mut [SessionListItem],
) -> HashMap<String, Metadata> {
    fn collect<'a>(items: &'a [SessionListItem], ids: &mut HashSet<&'a str>) {
        for item in items {
            ids.insert(&item.session_id);
            if let Some(group) = &item.agent_group {
                collect(&group.children, ids);
            }
        }
    }
    let mut out = HashMap::new();
    if platform == "codex" && !items.is_empty() {
        if let Some(home) = crate::platforms::codex_home(settings) {
            let mut ids = HashSet::new();
            collect(items, &mut ids);
            Catalog::load(&home, &ids, true).apply(items, &mut out);
        }
    }
    out
}

pub(super) fn title(home: &Path, id: &str, key: &str) -> Option<String> {
    Catalog::load(home, &HashSet::from([id]), false)
        .resolve(id, key, "")
        .title
}

#[cfg(test)]
mod tests;
