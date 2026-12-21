use super::*;

struct Sample {
    home: PathBuf,
    path: PathBuf,
}

impl Sample {
    fn new(rows: &[Value], packed: bool) -> Self {
        let home = std::env::temp_dir().join(format!("mf-scope-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(home.join("sessions")).unwrap();
        let path = home.join("sessions/rollout.jsonl");
        let body = rows
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        if packed {
            fs::write(
                path.with_extension("jsonl.zst"),
                zstd::bulk::compress(body.as_bytes(), 3).unwrap(),
            )
            .unwrap();
        } else {
            fs::write(&path, body).unwrap();
        }
        Self { home, path }
    }

    fn edit(&self, target: &str) -> Vec<Value> {
        let platform = CodexPlatform::new(self.home.clone(), None);
        let key = self.path.to_str().unwrap();
        platform
            .update_message(&format!("{key}::{target}"), "longer")
            .unwrap();
        platform.read_jsonl(&CodexRollout::resolve(key).unwrap())
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.home);
    }
}

fn response(role: &str) -> Value {
    json!({"type":"response_item","payload":{"type":"message","role":role,"content":"ok"}})
}

fn event(kind: &str) -> Value {
    json!({"type":"event_msg","payload":{"type":kind,"message":"ok"}})
}

#[test]
fn repeating_a_question_does_not_share_its_mirror_even_when_compressed() {
    let pair = [response("user"), event("user_message")];
    for packed in [false, true] {
        for target in [0, 2] {
            let mut rows = [pair.clone(), pair.clone()].concat();
            let sample = Sample::new(&rows, packed);
            rows[target]["payload"]["content"] = json!("longer");
            rows[target + 1]["payload"]["message"] = json!("longer");
            assert_eq!(sample.edit(&format!("{target}::0::content")), rows);
        }
        let rows = [pair[0].clone(), pair[1].clone(), response("user")];
        assert_eq!(Sample::new(&rows, packed).edit("2::0::content")[..2], pair);
    }
}

#[test]
fn only_the_final_answer_owns_the_turn_summary() {
    let summary =
        json!({"type":"event_msg","payload":{"type":"task_complete","last_agent_message":"ok"}});
    for boundary in [
        event("task_started"),
        event("turn_aborted"),
        json!({"type":"turn_context","payload":{}}),
        response("assistant"),
    ] {
        let mut rows = [
            response("assistant"),
            boundary,
            event("agent_message"),
            summary.clone(),
        ];
        let sample = Sample::new(&rows, false);
        rows[0]["payload"]["content"] = json!("longer");
        assert_eq!(sample.edit("0::0::content"), rows);
    }
    let rows = [
        response("assistant"),
        event("agent_message"),
        event("token_count"),
        event("token_count"),
        summary,
    ];
    let result = Sample::new(&rows, false).edit("0::0::content");
    assert_eq!(result[1]["payload"]["message"], "longer");
    assert_eq!(result[4]["payload"]["last_agent_message"], "longer");
}

#[test]
fn direct_events_and_earlier_copies_respect_ids() {
    let mut rows = [
        event("user_message"),
        response("user"),
        event("user_message"),
    ];
    rows[0]["payload"]["turn_id"] = json!("a");
    rows[1]["payload"]["turn_id"] = json!("a");
    rows[2]["payload"]["turn_id"] = json!("b");
    for target in ["0", "1::0::content"] {
        let result = Sample::new(&rows, false).edit(target);
        assert_eq!(result[0]["payload"]["message"], "longer");
        assert_eq!(result[1]["payload"]["content"], "longer");
        assert_eq!(result[2], rows[2]);
    }
}

#[test]
fn history_uses_only_verified_ordinals_and_item_ids() {
    let meta = json!({"type":"session_meta","payload":{"id":"t"}});
    let mut question = response("user");
    question["ordinal"] = json!(4);
    let completed = json!({"type":"event_msg","ordinal":5,"payload":{"type":"item_completed",
        "thread_id":"t","turn_id":"b","item":{"type":"UserMessage","id":"chosen","content":[{"text":"ok"}]}}});
    let sample = Sample::new(&[meta, question, completed], false);
    let db = Connection::open(sample.home.join("thread_history_1.sqlite")).unwrap();
    db.execute_batch(r#"CREATE TABLE thread_items(thread_id TEXT,turn_id TEXT,item_id TEXT,rollout_ordinal INTEGER,item_json TEXT,item_type TEXT);
        INSERT INTO thread_items VALUES
            ('t','a','earlier',2,'{"text":"ok"}','userMessage'),
            ('t','b','other',5,'{"text":"ok"}','userMessage'),
            ('t','b','chosen',5,'{"text":"ok"}','userMessage');
        CREATE TABLE thread_turns(thread_id TEXT,rollout_byte_offset INTEGER,rollout_end_byte_offset INTEGER);
        CREATE TABLE thread_history_projection_state(thread_id TEXT,next_rollout_byte_offset INTEGER);"#).unwrap();
    let result = sample.edit("1::0::content");
    assert_eq!(result[2]["payload"]["item"]["content"][0]["text"], "longer");
    let changed:String=db.query_row("SELECT group_concat(item_id) FROM thread_items WHERE json_extract(item_json,'$.text')='longer'",[],|row|row.get(0)).unwrap();
    assert_eq!(changed, "chosen");
}

#[test]
fn ambiguous_history_keeps_its_text_but_shifts_offsets() {
    let meta = json!({"type":"session_meta","payload":{"id":"t"}});
    let mut question = response("user");
    question["ordinal"] = json!(1);
    let sample = Sample::new(&[meta, question], false);
    let db = Connection::open(sample.home.join("thread_history_1.sqlite")).unwrap();
    db.execute_batch(r#"CREATE TABLE thread_items(thread_id TEXT,turn_id TEXT,item_id TEXT,rollout_ordinal INTEGER,item_json TEXT,item_type TEXT);
        INSERT INTO thread_items VALUES
            ('t','a','one',1,'{"text":"ok"}','userMessage'),
            ('t','b','two',1,'{"text":"ok"}','userMessage');
        CREATE TABLE thread_turns(thread_id TEXT,rollout_byte_offset INTEGER,rollout_end_byte_offset INTEGER);
        CREATE TABLE thread_history_projection_state(thread_id TEXT,next_rollout_byte_offset INTEGER);
        INSERT INTO thread_history_projection_state VALUES ('t',1000);"#).unwrap();
    sample.edit("1::0::content");
    let unchanged: i64 = db
        .query_row(
            "SELECT count(*) FROM thread_items WHERE json_extract(item_json,'$.text')='ok'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(unchanged, 2);
    let offset: i64 = db
        .query_row(
            "SELECT next_rollout_byte_offset FROM thread_history_projection_state",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(offset, 1004);
}

#[test]
fn repeated_parts_never_replace_the_first_occurrence_by_guessing() {
    let content = json!([{"type":"input_text","text":"ok"},{"type":"input_text","text":"ok"}]);
    let mut message = response("user");
    message["payload"]["content"] = content.clone();
    let completed = json!({"type":"event_msg","payload":{"type":"item_completed","item":{"type":"UserMessage","content":content}}});
    let rows = Sample::new(&[message, completed], false).edit("0::1::text");
    assert_eq!(rows[0]["payload"]["content"][1]["text"], "longer");
    assert_eq!(rows[1]["payload"]["item"]["content"][0]["text"], "ok");
}

#[test]
fn conflicting_identifiers_do_not_match() {
    let mut message = response("user");
    message["payload"]["item_id"] = json!("chosen");
    let meta = json!({"type":"session_meta","payload":{"id":"t"}});
    for (thread, id) in [("other", "chosen"), ("t", "other")] {
        let completed = json!({"type":"event_msg","payload":{"type":"item_completed","thread_id":thread,"item":{"type":"UserMessage","id":id,"content":[{"text":"ok"}]}}});
        let rows = [meta.clone(), message.clone(), completed];
        assert_eq!(Sample::new(&rows, false).edit("1::0::content")[2], rows[2]);
    }
}

#[test]
fn repeated_events_before_responses_stay_with_their_own_message() {
    for target in ["0", "1::0::content", "2", "3::0::content"] {
        let pair = [event("user_message"), response("user")];
        let mut rows = [pair.clone(), pair].concat();
        let sample = Sample::new(&rows, false);
        let first = if target == "0" || target == "1::0::content" {
            0
        } else {
            2
        };
        rows[first]["payload"]["message"] = json!("longer");
        rows[first + 1]["payload"]["content"] = json!("longer");
        assert_eq!(sample.edit(target), rows);
    }
}

fn check_incomplete_pairs(packed: bool) {
    for (role, kind) in [("user", "user_message"), ("assistant", "agent_message")] {
        for reversed in [false, true] {
            let (mut a, mut b) = (response(role), event(kind));
            if reversed {
                std::mem::swap(&mut a, &mut b);
            }
            for index in 0..3 {
                let mut rows = [a.clone(), b.clone(), a.clone()];
                let sample = Sample::new(&rows, packed);
                let target = if rows[index]["type"] == "response_item" {
                    rows[index]["payload"]["content"] = json!("longer");
                    format!("{index}::0::content")
                } else {
                    rows[index]["payload"]["message"] = json!("longer");
                    index.to_string()
                };
                assert_eq!(sample.edit(&target), rows, "{role}, target {target}");
            }
        }
    }
}

#[test]
fn incomplete_pairs_do_not_guess_ownership_in_jsonl() {
    check_incomplete_pairs(false);
}

#[test]
fn incomplete_pairs_do_not_guess_ownership_in_zstd() {
    check_incomplete_pairs(true);
}

#[test]
fn incomplete_pair_excludes_the_unverified_event_from_history() {
    let mut rows = [
        json!({"type":"session_meta","payload":{"id":"t"}}),
        response("user"),
        event("user_message"),
        response("user"),
    ];
    rows[1]["ordinal"] = json!(1);
    rows[2]["ordinal"] = json!(2);
    rows[3]["ordinal"] = json!(3);
    let sample = Sample::new(&rows, true);
    let db = Connection::open(sample.home.join("thread_history_1.sqlite")).unwrap();
    db.execute_batch(r#"CREATE TABLE thread_items(thread_id TEXT,turn_id TEXT,item_id TEXT,rollout_ordinal INTEGER,item_json TEXT,item_type TEXT);
        INSERT INTO thread_items VALUES
            ('t','a','one',1,'{"text":"ok"}','userMessage'),
            ('t','b','two',2,'{"text":"ok"}','userMessage');
        CREATE TABLE thread_turns(thread_id TEXT,rollout_byte_offset INTEGER,rollout_end_byte_offset INTEGER);
        CREATE TABLE thread_history_projection_state(thread_id TEXT,next_rollout_byte_offset INTEGER);"#).unwrap();
    sample.edit("1::0::content");
    let text = |ordinal: i64| {
        db.query_row(
            "SELECT json_extract(item_json,'$.text') FROM thread_items WHERE rollout_ordinal=?1",
            [ordinal],
            |row| row.get::<_, String>(0),
        )
        .unwrap()
    };
    assert_eq!(text(1), "longer");
    assert_eq!(text(2), "ok");
}
