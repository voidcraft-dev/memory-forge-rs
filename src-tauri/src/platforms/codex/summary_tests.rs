use super::*;
use serde_json::json;
use std::fs;
use std::path::PathBuf;

struct Sample {
    db: Connection,
    key: PathBuf,
    // Drop the connection before removing the directory on Windows.
    home: Home,
}

impl Sample {
    fn new(rows: &[Value], packed: bool, summary: &str) -> Self {
        let home = std::env::temp_dir().join(format!("mf-summary-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(home.join("sessions")).unwrap();
        let key = home.join("sessions/rollout.jsonl");
        let mut text = String::from("{\"type\":\"session_meta\",\"payload\":{\"id\":\"t\"}}\n");
        for row in rows {
            text.push_str(&format!("{row}\n"));
        }
        if packed {
            fs::write(
                key.with_extension("jsonl.zst"),
                zstd::bulk::compress(text.as_bytes(), 3).unwrap(),
            )
            .unwrap();
        } else {
            fs::write(&key, text).unwrap();
        }
        let db = Connection::open(home.join("state_5.sqlite")).unwrap();
        db.execute_batch(
            "CREATE TABLE threads(id TEXT PRIMARY KEY, rollout_path TEXT,
            first_user_message TEXT, preview TEXT, title TEXT, name TEXT);",
        )
        .unwrap();
        db.execute(
            "INSERT INTO threads VALUES('t', ?1, ?2, ?2, ?2, 'My thread')",
            params![key.to_str().unwrap(), summary],
        )
        .unwrap();
        Self {
            home: Home(home),
            key,
            db,
        }
    }

    fn edit(&self, target: &str, new: &str) {
        let platform = CodexPlatform::new(self.home.0.clone(), None);
        platform
            .update_message(&format!("{}::{target}", self.key.to_str().unwrap()), new)
            .unwrap();
    }

    fn check(&self, first: &str, preview: &str, title: &str) {
        let values: [String; 4] = self
            .db
            .query_row(
                "SELECT first_user_message,preview,title,name FROM threads",
                [],
                |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?]),
            )
            .unwrap();
        assert_eq!(values, [first, preview, title, "My thread"]);
    }
}

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn question(text: &str) -> Value {
    json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":text}]}})
}

fn event(text: &str) -> Value {
    json!({"type":"event_msg","payload":{"type":"user_message","message":text}})
}

#[test]
fn preserves_each_fields_line_ending_policy_on_edit_and_restore() {
    for end in ["\n", "\r\n"] {
        let old = format!(" old  {end}");
        let new = format!(" 新内容  {end}");
        let s = Sample::new(&[question(&old)], false, " old  ");
        s.db.execute(
            "UPDATE threads SET preview=?1, title='Pinned title'",
            [&old],
        )
        .unwrap();
        let index = s.home.0.join("session_index.jsonl");
        fs::write(&index, r#"{"id":"t","thread_name":"Pinned title"}"#).unwrap();
        let original = fs::read(&index).unwrap();
        s.edit("1::0::text", &new);
        s.check(" 新内容  ", &new, "Pinned title");
        s.edit("1::0::text", &old);
        s.check(" old  ", &old, "Pinned title");
        assert_eq!(fs::read(index).unwrap(), original);
    }
}

#[test]
fn later_equal_question_cannot_change_the_thread_list() {
    let s = Sample::new(
        &[
            question("ok"),
            event("ok"),
            json!({}),
            json!({}),
            json!({}),
            question("ok"),
        ],
        false,
        "ok",
    );
    s.edit("6::0::text", "later");
    s.check("ok", "ok", "ok");
    assert!(fs::read_to_string(&s.key).unwrap().contains("later"));
}

#[test]
fn same_id_with_another_rollout_is_not_enough() {
    let s = Sample::new(&[question("same")], false, "same");
    s.db.execute(
        "UPDATE threads SET rollout_path=?1",
        [s.home.0.join("other/rollout.jsonl").to_str().unwrap()],
    )
    .unwrap();
    s.edit("1::0::text", "updated");
    s.check("same", "same", "same");
}

#[test]
fn packed_session_accepts_both_logical_and_physical_paths() {
    for physical in [false, true] {
        let s = Sample::new(&[event("old\n")], true, "old");
        if physical {
            s.db.execute("UPDATE threads SET rollout_path=rollout_path||'.zst'", [])
                .unwrap();
        }
        s.edit("1", "new\n");
        s.check("new", "new", "new");
        assert!(!s.key.exists());
    }
}

#[test]
fn only_one_missing_terminator_is_allowed() {
    for (raw, stored) in [
        ("old\n\n", "old"),
        ("old \n", "old"),
        (" old\n", "old"),
        ("old\r", "old"),
        ("OLD", "old"),
    ] {
        let s = Sample::new(&[question(raw)], false, stored);
        s.edit("1::0::text", "new");
        s.check(stored, stored, stored);
    }
}

#[test]
fn ignores_injected_context_but_not_a_question_quoting_instructions() {
    let wrapper = "# AGENTS.md instructions for /example\n<INSTRUCTIONS>\nhelp\n</INSTRUCTIONS>";
    let s = Sample::new(
        &[
            question(wrapper),
            question("<environment_context>env</environment_context>"),
            event("old"),
            question("old"),
        ],
        false,
        "old",
    );
    s.edit("4::0::text", "new");
    s.check("new", "new", "new");
    let s = Sample::new(
        &[
            question(&format!("{wrapper}\nExplain this.")),
            question("old"),
        ],
        false,
        "old",
    );
    s.edit("2::0::text", "later");
    s.check("old", "old", "old");
}

#[test]
fn later_text_part_and_event_after_a_turn_boundary_are_not_first() {
    let mut row = question("ok");
    row["payload"]["content"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"input_text","text":"ok"}));
    let s = Sample::new(&[row], false, "ok");
    s.edit("1::1::text", "later");
    s.check("ok", "ok", "ok");
    let s = Sample::new(
        &[
            event("ok"),
            json!({"type":"event_msg","payload":{"type":"task_started"}}),
            question("ok"),
        ],
        false,
        "ok",
    );
    s.edit("3::0::text", "later");
    s.check("ok", "ok", "ok");
}

#[test]
fn legacy_preview_only_schema_still_syncs() {
    let s = Sample::new(&[question("old\n")], false, "old");
    s.db.execute_batch(
        "DROP TABLE threads; CREATE TABLE threads(id TEXT,preview TEXT);
        INSERT INTO threads VALUES ('t','old');",
    )
    .unwrap();
    s.edit("1::0::text", "new");
    assert_eq!(
        s.db.query_row("SELECT preview FROM threads", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "new"
    );
}

#[test]
fn a_stale_first_message_cannot_authorize_other_fields() {
    let s = Sample::new(&[question("old")], false, "old");
    s.db.execute("UPDATE threads SET first_user_message='external'", [])
        .unwrap();
    s.edit("1::0::text", "new");
    s.check("external", "old", "old");
}

#[test]
fn a_failed_field_update_does_not_leave_partial_metadata() {
    let s = Sample::new(&[question("old")], false, "old");
    s.db.execute_batch(
        "CREATE TRIGGER refused BEFORE UPDATE OF preview ON threads
        BEGIN SELECT RAISE(ABORT,'test refusal'); END;",
    )
    .unwrap();
    s.edit("1::0::text", "new");
    s.check("old", "old", "old");
    assert!(fs::read_to_string(s.key.as_path()).unwrap().contains("new"));
}

#[test]
fn protects_custom_title_and_preserves_additional_newlines() {
    let s = Sample::new(&[event("old\n\n")], false, "old\n");
    s.db.execute("UPDATE threads SET title='custom',preview='old'", [])
        .unwrap();
    s.edit("1", "new\r\n\r\n");
    s.check("new\r\n", "old", "custom");
}

#[test]
fn missing_or_conflicting_identity_leaves_summary_alone() {
    for path in ["NULL", "''"] {
        let s = Sample::new(&[event("ok")], false, "ok");
        s.db.execute(&format!("UPDATE threads SET rollout_path={path}"), [])
            .unwrap();
        s.edit("1", "new");
        s.check("ok", "ok", "ok");
    }
    let mut other = event("ok");
    other["payload"]["thread_id"] = json!("different-thread");
    let s = Sample::new(&[other], false, "ok");
    s.edit("1", "new");
    s.check("ok", "ok", "ok");
}

#[test]
fn completed_item_cannot_bridge_a_different_turn() {
    let first = json!({"type":"event_msg","payload":{"type":"item_completed","turn_id":"a","item":{"type":"UserMessage","content":[{"text":"old"}]}}});
    let mut other = question("old");
    other["payload"]["turn_id"] = json!("b");
    let s = Sample::new(&[first, other], false, "old");
    s.edit("2::0::text", "new");
    s.check("old", "old", "old");
}

#[test]
fn plain_session_does_not_claim_an_existing_compressed_sibling() {
    let s = Sample::new(&[question("same")], false, "same");
    let sibling = s.key.with_extension("jsonl.zst");
    let bytes = zstd::bulk::compress(&fs::read(&s.key).unwrap(), 3).unwrap();
    fs::write(&sibling, &bytes).unwrap();
    s.db.execute("UPDATE threads SET rollout_path=rollout_path||'.zst'", [])
        .unwrap();
    s.edit("1::0::text", "updated");
    s.check("same", "same", "same");
    assert_eq!(fs::read(sibling).unwrap(), bytes);
}

#[cfg(windows)]
#[test]
fn windows_verbatim_paths_match_the_desktop_format() {
    let s = Sample::new(&[question("same")], false, "same");
    let stored = s.key.to_str().unwrap().replace('\\', "/").to_uppercase();
    s.db.execute("UPDATE threads SET rollout_path=?1", [stored])
        .unwrap();
    let platform = CodexPlatform::new(s.home.0.clone(), None);
    let target = format!("{}::1::0::text", encode_path_key(&s.key));
    platform.update_message(&target, "changed").unwrap();
    s.check("changed", "changed", "changed");
}

fn check_explicit_same_title(packed: bool) {
    let s = Sample::new(&[question("same text")], packed, "same text");
    let index = s.home.0.join("session_index.jsonl");
    let original = b"{\"id\":\"t\",\"thread_name\":\"same text\"}\n";
    fs::write(&index, original).unwrap();
    s.edit("1::0::text", "new text");
    s.check("new text", "new text", "same text");
    s.edit("1::0::text", "same text");
    s.check("same text", "same text", "same text");
    assert_eq!(fs::read(index).unwrap(), original);
}

#[test]
fn explicit_same_title_survives_plain_edit() {
    check_explicit_same_title(false);
}

#[test]
fn explicit_same_title_survives_compressed_edit() {
    check_explicit_same_title(true);
}

#[test]
fn last_rename_is_scoped_to_the_edited_thread() {
    for (names, expected) in [
        (vec![("other", "same")], "new"),
        (vec![("t", "same"), ("t", "")], "new"),
        (vec![("t", ""), ("t", "same"), ("other", "")], "same"),
    ] {
        let s = Sample::new(&[event("same")], false, "same");
        let mut index = String::from("\u{feff}");
        for (id, name) in names {
            index.push_str(&json!({"id":id, "thread_name":name}).to_string());
            index.push_str("\r\n");
        }
        fs::write(s.home.0.join("session_index.jsonl"), index).unwrap();
        s.edit("1", "new");
        s.check("new", "new", expected);
    }
}

#[test]
fn uncertain_index_only_suppresses_title_sync() {
    for directory in [true, false] {
        let s = Sample::new(&[event("same")], false, "same");
        let index = s.home.0.join("session_index.jsonl");
        if directory {
            fs::create_dir(index).unwrap();
        } else {
            fs::write(index, r#"{"id":"t","thread_name":"#).unwrap();
        }
        s.edit("1", "new");
        s.check("new", "new", "same");
    }
}

#[test]
fn truncated_index_preserves_unknown_title_but_honors_recent_reset() {
    let s = Sample::new(&[event("same")], false, "same");
    let path = s.home.0.join("session_index.jsonl");
    let mut index = String::from(r#"{"id":"t","thread_name":"same"}"#);
    index.push('\n');
    index.push_str(&" ".repeat(8 * 1024 * 1024));
    index.push('\n');
    fs::write(&path, &index).unwrap();
    s.edit("1", "new");
    s.check("new", "new", "same");

    index.push_str(r#"{"id":"t","thread_name":""}"#);
    fs::write(path, index).unwrap();
    s.db.execute("UPDATE threads SET title='new'", []).unwrap();
    s.edit("1", "updated");
    s.check("updated", "updated", "updated");
}
