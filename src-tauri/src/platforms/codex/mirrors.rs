//! Match representations of one message without crossing message or turn boundaries.
use super::{matching_text, JsonlEditor, Value};

const WINDOW: usize = 3;

#[derive(Default)]
pub(super) struct Scope {
    pub ordinals: Vec<i64>,
    pub turn: Option<String>,
    pub item: Option<String>,
}

fn item_id(payload: &Value) -> Option<&str> {
    payload["item_id"]
        .as_str()
        .or_else(|| payload["item"]["id"].as_str())
}

fn boundary(row: &Value) -> bool {
    matches!(
        row["type"].as_str(),
        Some("turn_context" | "session_meta" | "compacted")
    ) || matches!(
        row["payload"]["type"].as_str(),
        Some("task_started" | "task_complete" | "turn_context" | "turn_aborted")
    )
}

fn compatible(known: Option<&str>, candidate: Option<&str>) -> bool {
    known.zip(candidate).is_none_or(|(a, b)| a == b)
}

impl Scope {
    fn include(&mut self, row: &Value) {
        let payload = &row["payload"];
        if self.turn.is_none() {
            self.turn = payload["turn_id"].as_str().map(str::to_owned);
        }
        if self.item.is_none() {
            self.item = item_id(payload).map(str::to_owned);
        }
        if let Some(n) = row["ordinal"].as_i64() {
            self.ordinals.push(n);
        }
    }
}

fn representation(row: &Value) -> Option<&'static str> {
    let payload = &row["payload"];
    match payload["type"].as_str()? {
        "message" => Some("response"),
        "user_message" | "agent_message" => Some("event"),
        "item_completed"
            if matches!(
                payload["item"]["type"].as_str(),
                Some("UserMessage" | "AgentMessage")
            ) =>
        {
            Some("item_completed")
        }
        _ => None,
    }
}

fn mirror_text<'a>(row: &'a mut Value, role: &str, old: &str) -> Option<&'a mut Value> {
    let payload = row.get_mut("payload")?;
    match (payload["type"].as_str()?, role) {
        ("user_message", "user") | ("agent_message", "assistant") => payload
            .get_mut("message")
            .filter(|value| value.as_str() == Some(old)),
        ("message", _) if payload["role"] == role => {
            matching_text(payload.get_mut("content")?, old)
        }
        ("item_completed", _) => {
            let item = payload.get_mut("item")?;
            match (item["type"].as_str()?, role) {
                ("UserMessage", "user") | ("AgentMessage", "assistant") => {
                    matching_text(item.get_mut("content")?, old)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

// Events can precede or follow responses. Group a run of identical messages
// in file order: R E | R E and E R | E R must pair the same way regardless
// of which representation the user selected.
fn group_start(
    editor: &JsonlEditor,
    lines: &[usize],
    target: usize,
    selected: &Value,
    thread: Option<&str>,
    role: &str,
    old: &str,
) -> usize {
    let mut previous = Vec::new();
    let mut last = target;
    for i in (0..target).rev() {
        if last - i > WINDOW {
            break;
        }
        let Some(mut row) = editor
            .line(lines[i])
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
        else {
            break;
        };
        if boundary(&row)
            || !compatible(thread, row["payload"]["thread_id"].as_str())
            || !compatible(item_id(&selected["payload"]), item_id(&row["payload"]))
            || !compatible(
                selected["payload"]["turn_id"].as_str(),
                row["payload"]["turn_id"].as_str(),
            )
        {
            break;
        }
        let Some(kind) = representation(&row) else {
            continue;
        };
        if previous.is_empty() && Some(kind) == representation(selected) {
            return target;
        }
        if mirror_text(&mut row, role, old).is_none() {
            break;
        }
        previous.push((i, kind));
        last = i;
    }
    let mut seen = Vec::new();
    let mut start = target;
    for (index, kind) in previous.into_iter().rev() {
        if seen.contains(&kind) {
            seen.clear();
        }
        if seen.is_empty() {
            start = index;
        }
        seen.push(kind);
    }
    if seen.contains(&representation(selected).unwrap_or_default()) {
        target
    } else {
        start.max(target.saturating_sub(WINDOW))
    }
}

pub(super) fn sync(
    editor: &mut JsonlEditor,
    lines: &[usize],
    target: usize,
    thread: Option<&str>,
    role: &str,
    old: &str,
    new: &str,
) -> Result<Scope, String> {
    let mut scope = Scope::default();
    if old.is_empty() || !matches!(role, "user" | "assistant") {
        return Ok(scope);
    }
    let selected: Value =
        serde_json::from_str(editor.line(lines[target]).ok_or("Missing Codex message")?)
            .map_err(|e| e.to_string())?;
    let selected_thread = selected["payload"]["thread_id"].as_str();
    if !compatible(thread, selected_thread) {
        return Ok(scope);
    }
    let thread = thread.or(selected_thread);
    scope.include(&selected);
    let start = group_start(editor, lines, target, &selected, thread, role, old);
    let mut seen = vec![representation(&selected).unwrap_or_default()];
    for (i, &raw) in lines.iter().enumerate().skip(start) {
        if i == target {
            continue;
        }
        let distance = i.abs_diff(target);
        if distance > WINDOW && role != "assistant" {
            break;
        }
        let Some(line) = editor.line(raw) else { break };
        // A final answer's summary may be separated by many token counts.
        if distance > WINDOW
            && ![
                "message",
                "item_completed",
                "task_",
                "turn_",
                "session_meta",
                "compacted",
            ]
            .iter()
            .any(|tag| line.contains(tag))
        {
            continue;
        }
        let row: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        let payload = &row["payload"];
        if !compatible(thread, payload["thread_id"].as_str())
            || !compatible(scope.turn.as_deref(), payload["turn_id"].as_str())
        {
            break;
        }
        if boundary(&row) {
            if i > target
                && role == "assistant"
                && payload["type"] == "task_complete"
                && payload["last_agent_message"] == old
            {
                editor.edit_line(raw, |r| {
                    r["payload"]["last_agent_message"] = Value::String(new.to_owned());
                    Ok(())
                })?;
            }
            break;
        }
        let Some(kind) = representation(&row) else {
            continue;
        };
        if seen.contains(&kind)
            || distance > WINDOW
            || !compatible(scope.item.as_deref(), item_id(payload))
        {
            break;
        }
        let changed = editor.edit_line(raw, |candidate| {
            let Some(text) = mirror_text(candidate, role, old) else {
                return Ok(false);
            };
            *text = Value::String(new.to_owned());
            Ok(true)
        })?;
        if !changed {
            break;
        }
        seen.push(kind);
        scope.include(&row);
    }
    Ok(scope)
}
