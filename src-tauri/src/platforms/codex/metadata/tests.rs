use super::*;
use crate::database::{self, DbState};
use crate::session_service::{session_detail, session_list, session_set_alias};
use crate::settings::AppSettings;
use std::fs;
use std::path::PathBuf;

struct Home(PathBuf);
impl Home {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("mf-codex-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(path.join("sessions")).unwrap();
        Self(path)
    }
    fn state(&self) -> Connection {
        Connection::open(self.0.join("state_10.sqlite")).unwrap()
    }
    fn index(&self, data: &str) {
        fs::write(self.0.join("session_index.jsonl"), data).unwrap();
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn index_renames_and_resets_override_state_without_using_prompt_titles() {
    let home = Home::new();
    home.state().execute_batch("CREATE TABLE threads(id TEXT, name TEXT, title TEXT);
        INSERT INTO threads VALUES ('a','old','prompt'),('b','fallback','prompt'),('c',NULL,'prompt');").unwrap();
    fs::write(home.0.join("state_9.sqlite"), "older").unwrap();
    home.index("\u{feff}{\"id\":\"a\",\"thread_name\":\"first\"}\r\nbad row\n");
    assert_eq!(title(&home.0, "a", "key").as_deref(), Some("first"));
    home.index(
        r#"{"id":"a","thread_name":"first"}
{"id":"a","thread_name":"新标题"}
{"id":"a","thread_name":"invalid\nname"}
{"id":"b","thread_name":"  "}
{"id":"a","thread_name":"incomplete"#,
    );
    assert_eq!(title(&home.0, "a", "key").as_deref(), Some("新标题"));
    assert_eq!(title(&home.0, "b", "key"), None);
    assert_eq!(title(&home.0, "c", "key"), None);
    home.index("");
    assert_eq!(title(&home.0, "b", "key").as_deref(), Some("fallback"));
}

#[test]
fn oversized_index_uses_recent_complete_lines_only() {
    use std::io::Write;
    let home = Home::new();
    let mut file = File::create(home.0.join("session_index.jsonl")).unwrap();
    file.set_len(9 * 1024 * 1024).unwrap();
    file.seek(SeekFrom::End(-8 * 1024 * 1024)).unwrap();
    writeln!(file, r#"{{"id":"a","thread_name":"partial"}}"#).unwrap();
    writeln!(file, r#"{{"id":"b","thread_name":"recent"}}"#).unwrap();
    drop(file);
    let names = read_index(&home.0, &HashSet::from(["a", "b"]));
    assert!(!names.contains_key("a"));
    assert_eq!(names["b"].as_deref(), Some("recent"));
}

#[test]
fn live_wal_reader_sees_only_committed_renames() {
    let home = Home::new();
    let db = home.state();
    db.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE threads(id TEXT PRIMARY KEY, name TEXT);
         INSERT INTO threads VALUES ('a','before');
         BEGIN IMMEDIATE;
         UPDATE threads SET name='after';",
    )
    .unwrap();
    assert_eq!(title(&home.0, "a", "key").as_deref(), Some("before"));
    db.execute_batch("COMMIT;").unwrap();
    assert_eq!(title(&home.0, "a", "key").as_deref(), Some("after"));
}

#[test]
fn project_membership_beats_deepest_unambiguous_path_component() {
    let home = Home::new();
    home.state()
        .execute_batch(
            "CREATE TABLE threads(id TEXT, project_id TEXT, rollout_path TEXT);
        INSERT INTO threads VALUES ('a','p','C:/log.jsonl.zst');
        CREATE TABLE projects(id TEXT, name TEXT);
        INSERT INTO projects VALUES ('p','Workspace'),('q','Nested');
        CREATE TABLE project_roots(project_id TEXT,path TEXT);
        INSERT INTO project_roots VALUES ('p','/ws'),('q','/ws/sub'),('q','C:/Work/Repo'),
            ('q','/ws/shared'),('p','/ws/shared');",
        )
        .unwrap();
    let catalog = Catalog::load(&home.0, &HashSet::from(["a"]), true);
    let project = |key, cwd| catalog.resolve("a", key, cwd).project_name;
    assert_eq!(
        project(r"\\?\c:\log.jsonl", "/ws/sub").as_deref(),
        Some("Workspace")
    );
    assert_eq!(project("other", "/ws/sub/src").as_deref(), Some("Nested"));
    assert_eq!(
        project("other", "c:/work/repo/app").as_deref(),
        Some("Nested")
    );
    for path in ["/ws/shared/app", "/ws2", "/WS/sub", "C:/Work/Repo2"] {
        assert_eq!(project("other", path), None);
    }
}

#[test]
fn missing_locked_or_broken_state_does_not_block_the_index() {
    let home = Home::new();
    home.index(r#"{"id":"a","thread_name":"available"}"#);
    let check = || assert_eq!(title(&home.0, "a", "key").as_deref(), Some("available"));
    check();
    let path = home.0.join("state_10.sqlite");
    assert!(!path.exists());
    let db = home.state();
    db.execute_batch("CREATE TABLE threads(id TEXT);").unwrap();
    check();
    db.execute_batch("BEGIN EXCLUSIVE").unwrap();
    check();
    drop(db);
    fs::write(path, b"not sqlite").unwrap();
    check();
}

#[test]
fn list_detail_and_search_refresh_native_names_without_changing_rollouts() {
    let home = Home::new();
    let db = DbState::new(home.0.join("forge.db").to_str().unwrap()).unwrap();
    database::init_tables(&db.conn.lock().unwrap()).unwrap();
    let settings = AppSettings {
        codex_home: Some(home.0.to_string_lossy().into_owned()),
        codex_project_root: Some("/work".into()),
        ..AppSettings::default()
    };
    home.state()
        .execute_batch(
            "CREATE TABLE threads(id TEXT PRIMARY KEY, name TEXT, project_id TEXT);
        INSERT INTO threads VALUES ('a','Database name','p'),('b','Second','p');
        CREATE TABLE projects(id TEXT, name TEXT);
        INSERT INTO projects VALUES ('p','Atlas');",
        )
        .unwrap();
    let mut originals = Vec::new();
    for id in ["a", "b"] {
        let data = format!("{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"cwd\":\"/work/src\"}}}}\n\
            {{\"type\":\"event_msg\",\"payload\":{{\"type\":\"user_message\",\"message\":\"hello\"}}}}\n");
        let mut path = home.0.join(format!("sessions/{id}.jsonl"));
        let bytes = if id == "a" {
            path.set_extension("jsonl.zst");
            zstd::bulk::compress(data.as_bytes(), 3).unwrap()
        } else {
            data.into_bytes()
        };
        fs::write(&path, &bytes).unwrap();
        originals.push((path, bytes));
    }
    let list = |q, limit| session_list(&db, &settings, "codex", q, limit, 0, false).unwrap();
    let page = list(None, None);
    assert_eq!(page.total, 2);
    for item in &page.items {
        assert!(item.session_key.ends_with(".jsonl"));
        assert_eq!(item.cwd, "/work/src");
        let detail = session_detail(&db, &settings, "codex", &item.session_key).unwrap();
        assert_eq!(detail.title, item.display_title);
    }
    let item = page.items.iter().find(|i| i.session_id == "a").unwrap();
    assert_eq!(item.display_title, "Database name");
    let key = &item.session_key;
    let wire = serde_json::to_value(&page).unwrap();
    assert_eq!(wire["codexMetadata"][key]["projectId"], "p");
    assert_eq!(wire["codexMetadata"][key]["projectName"], "Atlas");
    home.index(r#"{"id":"a","thread_name":"Summer"}"#);
    assert_eq!(
        session_detail(&db, &settings, "codex", key).unwrap().title,
        "Summer"
    );
    let page = list(Some("atlas"), Some(1));
    assert_eq!((page.total, page.codex_metadata.len()), (2, 1));
    assert_eq!(
        page.codex_metadata[&page.items[0].session_key]
            .project_name
            .as_deref(),
        Some("Atlas")
    );
    session_set_alias(&db, "codex", key, "Favorite").unwrap();
    let page = list(Some("summer"), None);
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].display_title, "Favorite");
    assert_eq!(
        session_detail(&db, &settings, "codex", key).unwrap().title,
        "Favorite"
    );
    session_set_alias(&db, "codex", key, "").unwrap();
    assert_eq!(list(Some("summer"), None).items[0].display_title, "Summer");
    for (path, bytes) in originals {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}
