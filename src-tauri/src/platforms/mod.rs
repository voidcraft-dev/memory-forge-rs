pub mod antigravity;
pub mod cindy;
pub mod claude;
pub mod cline;
pub mod codebuddy;
pub mod codex;
pub mod cursor;
pub mod devin;
pub mod dsh;
pub mod gemini;
pub mod grok;
pub mod kiro;
pub mod kiro_ide;
pub mod opencode;
pub mod pi;
pub mod qoder;
pub mod qwen;
pub mod safe_write;
pub mod workbuddy;
pub mod zcode;
pub mod zed;

use serde::Serialize;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use crate::database::{SessionContentEntry, SessionContentIndex, SessionSummaryCache};
use crate::settings::AppSettings;

const MAX_IN_MEMORY_SESSION_INDEX_BYTES: usize = 256 * 1024;
pub const MAX_INDEX_SOURCE_LINE_BYTES: usize = 1024 * 1024;
const EMPTY_PROBE_MAX_BYTES: u64 = 256 * 1024;

type EmptyProbeStamp = (u64, Option<SystemTime>);

pub(crate) fn probe_empty_transcript(path: &Path, probe: impl FnOnce() -> bool) -> bool {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, (EmptyProbeStamp, bool)>>> = OnceLock::new();
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if meta.len() > EMPTY_PROBE_MAX_BYTES {
        return false;
    }
    let stamp = (meta.len(), meta.modified().ok());
    let cache = CACHE.get_or_init(Default::default);
    if let Some((cached_stamp, empty)) = cache.lock().ok().and_then(|map| map.get(path).copied()) {
        if cached_stamp == stamp {
            return empty;
        }
    }
    let empty = probe();
    if let Ok(mut map) = cache.lock() {
        map.insert(path.to_path_buf(), (stamp, empty));
    }
    empty
}

pub const BACKUP_WRITE_PLATFORMS: &[&str] = &[
    "claude",
    "codebuddy",
    "qoder-cn",
    "cline",
    "codex",
    "cindy",
    "cindy-global",
    "dsh",
    "gemini",
    "grok",
    "kiro",
    "kiro-ide",
    "pi",
    "qwen",
];

/// Coerce a timestamp into epoch milliseconds as a string, the format the
/// frontend expects. Accepts RFC 3339 text as well as epoch seconds,
/// milliseconds, microseconds or nanoseconds.
pub(crate) fn timestamp_millis_string(value: &str) -> Option<String> {
    let text = value.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(number) = text.parse::<i128>() {
        let millis = if number > 100_000_000_000_000_000 {
            number / 1_000_000
        } else if number > 1_000_000_000_000_000 {
            number / 1_000
        } else if number > 1_000_000_000_000 {
            number
        } else {
            number * 1_000
        };
        return Some(millis.to_string());
    }
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.timestamp_millis().to_string())
}

pub(crate) fn file_mtime_millis_string(path: &Path) -> Option<String> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let millis = modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis();
    Some(millis.to_string())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentMatch {
    pub snippet: String,
    pub match_index: usize,
    pub role: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionAgentGroup {
    pub parent_session_id: Option<String>,
    pub depth: Option<i32>,
    pub nickname: Option<String>,
    pub role: Option<String>,
    pub path: Option<String>,
    #[serde(default)]
    pub orphaned: bool,
    #[serde(default)]
    pub children: Vec<SessionListItem>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionListItem {
    pub platform: String,
    pub session_key: String,
    pub session_id: String,
    pub display_title: String,
    pub alias_title: String,
    pub preview: String,
    pub updated_at: String,
    pub cwd: String,
    pub editable: bool,
    #[serde(default)]
    pub content_matches: Vec<ContentMatch>,
    #[serde(default)]
    pub total_content_matches: usize,
    #[serde(default)]
    pub favorite: bool,
    /// Optional badge shown on session cards, e.g. `CLI` for conversations
    /// that only have a transcript in the Antigravity CLI store.
    #[serde(default)]
    pub source_label: String,
    #[serde(default)]
    pub agent_group: Option<SessionAgentGroup>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallBlock {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub status: String,
    pub input: Option<String>,
    pub output: Option<String>,
    pub error: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
    pub source_meta: serde_json::Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineBlock {
    pub id: String,
    pub role: String,
    pub content: String,
    pub editable: bool,
    pub edit_target: String,
    pub source_meta: serde_json::Value,
    #[serde(default)]
    pub tool_calls: Vec<ToolCallBlock>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionDetail {
    pub platform: String,
    pub session_key: String,
    pub session_id: String,
    pub title: String,
    pub alias_title: String,
    pub cwd: String,
    pub commands: HashMap<String, String>,
    pub blocks: Vec<TimelineBlock>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionListResult {
    pub total: usize,
    pub items: Vec<SessionListItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionKey {
    pub key: String,
    pub sort_key: i128,
    pub session_id: String,
    pub parent_session_id: Option<String>,
}

impl SessionKey {
    pub fn standalone(key: String, sort_key: i128) -> Self {
        Self {
            session_id: key.clone(),
            key,
            sort_key,
            parent_session_id: None,
        }
    }
}

pub trait PlatformAdapter: Send + Sync {
    fn list_sessions(
        &self,
        alias_map: &HashMap<String, String>,
        limit: Option<usize>,
        offset: usize,
    ) -> SessionListResult;
    fn list_sessions_with_cache(
        &self,
        alias_map: &HashMap<String, String>,
        limit: Option<usize>,
        offset: usize,
        _cache: Option<&SessionSummaryCache<'_>>,
    ) -> SessionListResult {
        self.list_sessions(alias_map, limit, offset)
    }
    fn list_session_keys(&self) -> Option<Vec<SessionKey>> {
        None
    }
    fn session_list_item(
        &self,
        _session_key: &str,
        _alias_map: &HashMap<String, String>,
        _cache: Option<&SessionSummaryCache<'_>>,
    ) -> Option<SessionListItem> {
        None
    }
    fn is_empty_session(&self, _session_key: &str) -> bool {
        false
    }
    fn get_session_detail(
        &self,
        session_key: &str,
        alias_map: &HashMap<String, String>,
    ) -> Result<SessionDetail, String>;
    fn update_message(&self, edit_target: &str, new_content: &str) -> Result<String, String>;
    fn replace_tool_call(
        &self,
        _session_key: &str,
        _tool_call_id: &str,
        _record: Option<&str>,
    ) -> Result<Option<String>, String> {
        Err("Tool call erasure is not supported for this platform".to_string())
    }
    fn matches_query(&self, session_key: &str, query: &str) -> bool;
    fn warm_content_index(
        &self,
        _session_key: &str,
        _index: Option<&SessionContentIndex<'_>>,
    ) -> bool {
        false
    }
    fn has_current_content_index(
        &self,
        _session_key: &str,
        _index: Option<&SessionContentIndex<'_>>,
    ) -> bool {
        false
    }
    fn content_search(&self, session_key: &str, query: &str) -> Vec<ContentMatch>;
    fn content_search_with_index(
        &self,
        session_key: &str,
        query: &str,
        _index: Option<&SessionContentIndex<'_>>,
    ) -> Vec<ContentMatch> {
        self.content_search(session_key, query)
    }
    fn resolve_execution_output(
        &self,
        _session_key: &str,
        _edit_target: &str,
    ) -> Result<String, String> {
        Err("Execution output loading is not supported for this platform".to_string())
    }
    fn resolve_execution_outputs(
        &self,
        session_key: &str,
        edit_targets: &[String],
    ) -> Result<HashMap<String, String>, String> {
        let mut outputs = HashMap::new();
        for edit_target in edit_targets {
            if let Ok(output) = self.resolve_execution_output(session_key, edit_target) {
                outputs.insert(edit_target.clone(), output);
            }
        }
        Ok(outputs)
    }
}

/// Extract a snippet of ~120 chars around the first occurrence of `needle` in `text`.
pub fn extract_snippet(text: &str, needle: &str) -> String {
    let lower = text.to_lowercase();
    let Some(pos) = lower.find(needle) else {
        return text.chars().take(120).collect();
    };
    let char_pos = text[..pos].chars().count();
    let chars: Vec<char> = text.chars().collect();
    let start = char_pos.saturating_sub(40);
    let end = (char_pos + needle.len() + 80).min(chars.len());
    let mut snippet: String = chars[start..end].iter().collect();
    if start > 0 {
        snippet = format!("...{snippet}");
    }
    if end < chars.len() {
        snippet.push_str("...");
    }
    snippet
}

pub fn content_entries_to_matches(
    entries: Vec<SessionContentEntry>,
    needle: &str,
) -> Vec<ContentMatch> {
    entries
        .into_iter()
        .filter_map(|entry| {
            if !entry.search_text_lower.contains(needle) {
                return None;
            }
            let best_text = entry
                .texts
                .iter()
                .find(|text| text.to_lowercase().contains(needle))
                .cloned()
                .unwrap_or_else(|| entry.texts.join(" "));
            if best_text.is_empty() {
                return None;
            }
            Some(ContentMatch {
                snippet: extract_snippet(&best_text, needle),
                match_index: entry.match_index,
                role: entry.role,
            })
        })
        .collect()
}

pub fn push_bounded_index_entry(
    entries: &mut Vec<SessionContentEntry>,
    indexed_bytes: &mut usize,
    entry: SessionContentEntry,
) -> bool {
    let entry_bytes = entry
        .texts
        .iter()
        .map(String::len)
        .sum::<usize>()
        .saturating_add(entry.search_text_lower.len());
    if indexed_bytes.saturating_add(entry_bytes) > MAX_IN_MEMORY_SESSION_INDEX_BYTES {
        return false;
    }
    *indexed_bytes = indexed_bytes.saturating_add(entry_bytes);
    entries.push(entry);
    true
}

pub fn visit_bounded_jsonl_lines(
    path: &std::path::Path,
    max_line_bytes: usize,
    visitor: impl FnMut(&[u8]) -> bool,
) -> io::Result<()> {
    visit_bounded_jsonl_reader(BufReader::new(File::open(path)?), max_line_bytes, visitor)
}

pub fn visit_bounded_jsonl_reader(
    mut reader: impl BufRead,
    max_line_bytes: usize,
    mut visitor: impl FnMut(&[u8]) -> bool,
) -> io::Result<()> {
    let mut line = Vec::new();
    let mut oversized = false;

    loop {
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            if !line.is_empty() && !oversized {
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                let _ = visitor(&line);
            }
            return Ok(());
        }

        let newline = buffer.iter().position(|byte| *byte == b'\n');
        let take = newline.unwrap_or(buffer.len());
        if !oversized {
            if line.len().saturating_add(take) <= max_line_bytes {
                line.extend_from_slice(&buffer[..take]);
            } else {
                oversized = true;
                line.clear();
            }
        }
        reader.consume(take + usize::from(newline.is_some()));

        if newline.is_some() {
            if !oversized {
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                if !visitor(&line) {
                    return Ok(());
                }
            }
            line.clear();
            oversized = false;
        }
    }
}

#[cfg(test)]
mod index_reader_tests {
    use super::*;
    use std::fs;

    #[test]
    fn bounded_jsonl_reader_skips_oversized_lines_and_continues() {
        let root = std::env::var_os("MEMORY_FORGE_TEST_TMP")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!("memory-forge-index-reader-{}", std::process::id()));
        fs::create_dir_all(&root).expect("create temp dir");
        let path = root.join("bounded.jsonl");
        fs::write(
            &path,
            format!("{{\"id\":1}}\n{}\n{{\"id\":2}}\n", "x".repeat(4096)),
        )
        .expect("write bounded jsonl");
        let mut lines = Vec::new();
        visit_bounded_jsonl_lines(&path, 128, |line| {
            lines.push(String::from_utf8_lossy(line).into_owned());
            true
        })
        .expect("visit lines");
        fs::remove_dir_all(&root).ok();

        assert_eq!(lines, vec!["{\"id\":1}", "{\"id\":2}"]);
    }
}

pub fn read_head_tail_lines(
    path: &std::path::Path,
    head_n: usize,
    tail_n: usize,
) -> io::Result<(Vec<String>, Vec<String>)> {
    let file = File::open(path)?;
    let file_len = file.metadata()?.len();

    if file_len < 16_384 {
        let reader = BufReader::new(file);
        let all: Vec<String> = reader.lines().map_while(Result::ok).collect();
        let head = all.iter().take(head_n).cloned().collect();
        let skip = all.len().saturating_sub(tail_n);
        let tail = all.into_iter().skip(skip).collect();
        return Ok((head, tail));
    }

    let reader = BufReader::new(file);
    let head: Vec<String> = reader.lines().take(head_n).map_while(Result::ok).collect();

    let seek_pos = file_len.saturating_sub(16_384);
    let mut tail_file = File::open(path)?;
    tail_file.seek(SeekFrom::Start(seek_pos))?;
    let tail_reader = BufReader::new(tail_file);
    let all_tail: Vec<String> = tail_reader.lines().map_while(Result::ok).collect();

    let skip_first = if seek_pos > 0 { 1 } else { 0 };
    let usable: Vec<String> = all_tail.into_iter().skip(skip_first).collect();
    let skip = usable.len().saturating_sub(tail_n);
    let tail = usable.into_iter().skip(skip).collect();

    Ok((head, tail))
}

pub fn tool_text_from_value(value: &serde_json::Value, max_chars: usize) -> Option<String> {
    if value.is_null() {
        return None;
    }

    let raw = value.as_str().map(ToString::to_string).unwrap_or_else(|| {
        serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
    });

    tool_text_from_str(&raw, max_chars)
}

pub fn tool_text_from_str(value: &str, max_chars: usize) -> Option<String> {
    if value.is_empty() {
        return None;
    }

    let char_count = value.chars().count();
    if char_count <= max_chars {
        return Some(value.to_string());
    }

    let truncated: String = value.chars().take(max_chars).collect();
    Some(format!(
        "{truncated}\n\n[truncated: showing first {max_chars} chars of {char_count}]"
    ))
}

pub(crate) fn codex_home(settings: &AppSettings) -> Option<PathBuf> {
    settings
        .codex_home
        .as_ref()
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("CODEX_HOME").map(PathBuf::from))
        .or_else(|| dirs::home_dir().map(|home| home.join(".codex")))
}

pub fn get_adapter(
    platform: &str,
    settings: &AppSettings,
) -> Result<Box<dyn PlatformAdapter>, String> {
    let home = dirs::home_dir().ok_or("Cannot determine home directory")?;
    match platform {
        "claude" => {
            let path = settings
                .claude_home
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".claude"));
            Ok(Box::new(claude::ClaudePlatform::new(path)))
        }
        "codex" => {
            let path = codex_home(settings).ok_or("Cannot determine Codex home")?;
            let project_root = settings.codex_project_root.as_ref().map(PathBuf::from);
            Ok(Box::new(codex::CodexPlatform::new(path, project_root)))
        }
        "cursor" => {
            let path = settings
                .cursor_home
                .as_ref()
                .map(PathBuf::from)
                .or_else(cursor::default_cursor_home)
                .unwrap_or_else(|| home.join(".config/Cursor/User"));
            Ok(Box::new(cursor::CursorPlatform::new(path)))
        }
        "opencode" => {
            let path = settings
                .opencode_path
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".local/share/opencode/opencode.db"));
            Ok(Box::new(opencode::OpenCodePlatform::new(path)))
        }
        "kiro" => {
            let path = settings
                .kiro_home
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".kiro"));
            Ok(Box::new(kiro::KiroPlatform::new(path)))
        }
        "kiro-ide" => {
            // New Kiro versions store sessions under `~/.kiro/sessions/<workspace>/sess_<id>/`.
            let kiro_home = settings
                .kiro_home
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".kiro"));
            // Older versions keep sessions under `globalStorage/kiro.kiroagent/workspace-sessions/`.
            let legacy_agent_home = settings
                .kiro_ide_home
                .as_ref()
                .map(PathBuf::from)
                .or_else(kiro_ide::default_legacy_agent_home);
            Ok(Box::new(kiro_ide::KiroIdePlatform::new(
                kiro_home,
                legacy_agent_home,
            )))
        }
        "gemini" => {
            let path = settings
                .gemini_home
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".gemini"));
            Ok(Box::new(gemini::GeminiPlatform::new(path)))
        }
        "grok" => {
            let path = settings
                .grok_home
                .as_ref()
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("GROK_HOME").map(PathBuf::from))
                .unwrap_or_else(|| home.join(".grok"));
            Ok(Box::new(grok::GrokPlatform::new(path)))
        }
        "pi" => {
            let path = settings
                .pi_home
                .as_ref()
                .map(PathBuf::from)
                .or_else(pi::default_pi_home)
                .unwrap_or_else(|| home.join(".pi").join("agent"));
            let sessions_root = pi::default_pi_sessions_root(&path);
            Ok(Box::new(pi::PiPlatform::new(path, sessions_root)))
        }
        "zcode" => {
            let path = settings
                .zcode_home
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".zcode"));
            Ok(Box::new(zcode::ZcodePlatform::new(path)))
        }
        "workbuddy" => {
            let path = settings
                .workbuddy_home
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".workbuddy"));
            Ok(Box::new(workbuddy::WorkBuddyPlatform::new(path)))
        }
        "cindy" => {
            let path = settings
                .cindy_home
                .as_ref()
                .map(PathBuf::from)
                .or_else(|| dirs::config_dir().map(|dir| dir.join("Cindy")))
                .unwrap_or_else(|| home.join("AppData").join("Roaming").join("Cindy"));
            Ok(Box::new(cindy::CindyPlatform::new(path, "cindy")))
        }
        "cindy-global" => {
            let path = settings
                .cindy_global_home
                .as_ref()
                .map(PathBuf::from)
                .or_else(|| dirs::config_dir().map(|dir| dir.join("CindyGlobal")))
                .unwrap_or_else(|| home.join("AppData").join("Roaming").join("CindyGlobal"));
            Ok(Box::new(cindy::CindyPlatform::new(path, "cindy-global")))
        }
        "zed" => {
            let path = settings
                .zed_home
                .as_ref()
                .map(PathBuf::from)
                .or_else(|| dirs::data_local_dir().map(|dir| dir.join("Zed")))
                .unwrap_or_else(|| home.join("AppData").join("Local").join("Zed"));
            Ok(Box::new(zed::ZedPlatform::new(path)))
        }
        "dsh" => {
            let path = settings
                .dsh_home
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".dsh"));
            Ok(Box::new(dsh::DshPlatform::new(path)))
        }
        "qoder-cn" => {
            let path = settings
                .qoder_cn_home
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".qoder-cn"));
            Ok(Box::new(qoder::QoderPlatform::new(path)))
        }
        "qwen" => {
            let path = settings
                .qwen_home
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".qwen"));
            Ok(Box::new(qwen::QwenPlatform::new(path)))
        }
        "cline" => {
            let path = settings
                .cline_home
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".cline"));
            Ok(Box::new(cline::ClinePlatform::new(path)))
        }
        "antigravity" => {
            let path = settings
                .antigravity_home
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".gemini").join("antigravity"));
            Ok(Box::new(antigravity::AntigravityPlatform::new(path)))
        }
        "codebuddy" => {
            let path = settings
                .codebuddy_home
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".codebuddy"));
            Ok(Box::new(codebuddy::CodeBuddyPlatform::new(path)))
        }
        "devin" => {
            let path = settings
                .devin_home
                .as_ref()
                .map(PathBuf::from)
                .or_else(devin::default_devin_home)
                .unwrap_or_else(|| home.join("AppData").join("Roaming").join("devin").join("cli"));
            Ok(Box::new(devin::DevinPlatform::new(path)))
        }
        _ => Err(format!("Unknown platform: {platform}")),
    }
}

pub fn build_commands(platform: &str, session_id: &str) -> HashMap<String, String> {
    match platform {
        "claude" => {
            let mut m = HashMap::new();
            m.insert("resume".into(), format!("claude --resume {session_id}"));
            m.insert(
                "fork".into(),
                format!("claude --resume {session_id} --fork-session"),
            );
            m
        }
        "codex" => {
            let mut m = HashMap::new();
            m.insert("resume".into(), format!("codex resume {session_id}"));
            m
        }
        "cursor" => HashMap::new(),
        "opencode" => {
            let mut m = HashMap::new();
            m.insert("resume".into(), format!("opencode -s {session_id}"));
            m.insert("fork".into(), format!("opencode -s {session_id} --fork"));
            m
        }
        "kiro" => {
            let mut m = HashMap::new();
            m.insert(
                "resume".into(),
                format!("kiro-cli chat --resume-id {session_id}"),
            );
            m
        }
        "kiro-ide" => HashMap::new(),
        "zcode" => HashMap::new(),
        "workbuddy" => HashMap::new(),
        "cindy" | "cindy-global" | "zed" | "dsh" | "qoder-cn" | "qwen" | "cline" | "antigravity" => {
            HashMap::new()
        }
        "gemini" => {
            let mut m = HashMap::new();
            m.insert("resume".into(), format!("gemini --resume '{session_id}'"));
            m
        }
        "grok" => {
            let mut m = HashMap::new();
            m.insert("resume".into(), format!("grok --resume {session_id}"));
            m.insert(
                "fork".into(),
                format!("grok --resume {session_id} --fork-session"),
            );
            m
        }
        "pi" => {
            let mut m = HashMap::new();
            m.insert("resume".into(), format!("pi --session {session_id}"));
            m
        }
        "codebuddy" => {
            let mut m = HashMap::new();
            m.insert("resume".into(), format!("codebuddy --resume {session_id}"));
            m
        }
        "devin" => {
            let mut m = HashMap::new();
            m.insert("resume".into(), format!("devin -r {session_id}"));
            m
        }
        _ => {
            let mut m = HashMap::new();
            m.insert("session".into(), session_id.into());
            m
        }
    }
}
