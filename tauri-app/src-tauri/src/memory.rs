//! Aside's memory: the one thing kept beyond a session (see PRODUCT.md, "Memory").
//!
//! - While answering, the model may leave hidden `[remember: …]` notes (stripped from the reply).
//! - A curator runs when a conversation ends (New chat, or 10 idle minutes). It is the only thing
//!   that writes memory: it reads the notes and the conversation, and rewrites the entries.
//! - Memory is a small local JSON file, capped at about a page. Entries carry the date they were last
//!   confirmed; ones not confirmed for six months are dropped.
//! - Settings shows every entry; the user can edit, delete, clear, or turn memory off.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::ai::{self, Message, Role};

/// Deterministic secret patterns scrubbed before sending transcripts to the curator
/// or persisting any memory entry to disk (PRODUCT.md v5).
fn secret_patterns() -> &'static [Regex] {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        [
            r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|$)",
            r"\bsk-(?:proj|ant|or-v1|live|test)-[A-Za-z0-9_-]{16,}\b",
            r"\b(?:sk|rk)_(?:live|test)_[A-Za-z0-9]{16,}\b",
            r"\bsk_[0-9a-fA-F]{32,}\b",
            r"\bxai-[A-Za-z0-9_-]{20,}\b",
            r"\bAIza[0-9A-Za-z_-]{35}\b",
            r"\bgh[pousr]_[A-Za-z0-9_]{36,}\b",
            r"\bgithub_pat_[A-Za-z0-9_]{22,}\b",
            r"\bxox[baprs]-[0-9A-Za-z-]{10,}\b",
            r"\bAKIA[0-9A-Z]{16}\b",
            r"\bgsk_[A-Za-z0-9]{20,}\b",
            r"(?i)\bBearer\s+[A-Za-z0-9._~+/=-]{20,}",
            r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b",
            r"(?i)\b(?:postgres(?:ql)?|mysql|mongodb(?:\+srv)?|redis)://[^\s:@/]+:[^\s@/]+@",
            r#"(?i)\b(?:password|passwd|pwd|api[_-]?key|secret[_-]?key|client[_-]?secret|access[_-]?token|private[_-]?key)\s*[:=]\s*["']?[^\s"']{8,}["']?"#,
        ]
        .into_iter()
        .filter_map(|p| Regex::new(p).ok())
        .collect()
    })
}

/// Replaces any detected API keys, tokens, JWTs, PEM blocks, or credentials with `[REDACTED]`.
pub fn scrub_secrets(input: &str) -> String {
    let mut out = input.to_string();
    for re in secret_patterns() {
        if re.is_match(&out) {
            out = re.replace_all(&out, "[REDACTED]").into_owned();
        }
    }
    out
}

fn contains_secret(input: &str) -> bool {
    secret_patterns().iter().any(|re| re.is_match(input))
}

fn render_markdown(entries: &[Entry]) -> String {
    let mut out = String::from("# Aside memory\n");
    let prefs: Vec<&Entry> = entries.iter().filter(|e| e.kind == "preference").collect();
    let facts: Vec<&Entry> = entries.iter().filter(|e| e.kind != "preference").collect();

    if !prefs.is_empty() {
        out.push_str("\n## How I like answers\n\n");
        for e in prefs {
            out.push_str(&format!("- {} ({})\n", e.text, e.confirmed));
        }
    }
    if !facts.is_empty() {
        out.push_str("\n## About me and my work\n\n");
        for e in facts {
            out.push_str(&format!("- {} ({})\n", e.text, e.confirmed));
        }
    }
    if entries.is_empty() {
        out.push_str("\nNo remembered entries yet.\n");
    }
    out
}

const MAX_ENTRIES: usize = 30;
const MAX_CHARS: usize = 2_400;
const MAX_ENTRY_CHARS: usize = 200;
const STALE_DAYS: i64 = 183;
const MAX_TRANSCRIPT_CHARS: usize = 8_000;

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub text: String,
    /// "preference" (how the user likes answers) or "fact" (about them and their work).
    pub kind: String,
    /// The date (YYYY-MM-DD) this was last confirmed.
    pub confirmed: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct MemoryFile {
    #[serde(default = "enabled_default")]
    enabled: bool,
    #[serde(default)]
    entries: Vec<Entry>,
    #[serde(default)]
    next_id: u64,
}

fn enabled_default() -> bool {
    true
}

impl Default for MemoryFile {
    fn default() -> Self {
        Self { enabled: true, entries: Vec::new(), next_id: 1 }
    }
}

pub struct MemoryState {
    path: Option<PathBuf>,
    file: Mutex<MemoryFile>,
}

#[derive(Clone, Serialize)]
pub struct MemoryView {
    enabled: bool,
    entries: Vec<Entry>,
}

impl MemoryState {
    pub fn load(app: &AppHandle) -> Self {
        let path = app.path().app_data_dir().ok().map(|dir| dir.join("memory.json"));
        let file = path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str::<MemoryFile>(&text).ok())
            .unwrap_or_default();
        Self { path, file: Mutex::new(file) }
    }

    fn save(&self, file: &MemoryFile) -> Result<(), String> {
        let path = self.path.as_ref().ok_or("The app data folder could not be found.")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|err| format!("Couldn't save memory: {err}"))?;
        }
        let mut clean = file.clone();
        clean.entries.retain_mut(|entry| {
            let scrubbed = scrub_secrets(&entry.text);
            if scrubbed.trim().is_empty() || scrubbed.trim() == "[REDACTED]" {
                return false;
            }
            entry.text = scrubbed;
            true
        });
        let text = serde_json::to_string_pretty(&clean).map_err(|err| err.to_string())?;
        std::fs::write(path, text).map_err(|err| format!("Couldn't save memory: {err}"))
    }

    pub fn enabled(&self) -> bool {
        self.file.lock().unwrap().enabled
    }

    fn view(&self) -> MemoryView {
        let file = self.file.lock().unwrap();
        MemoryView { enabled: file.enabled, entries: file.entries.clone() }
    }

    /// The part of the system prompt memory adds: what Aside knows, and how to leave notes.
    pub fn prompt(&self) -> String {
        let file = self.file.lock().unwrap();
        if !file.enabled {
            return String::new();
        }
        let mut prompt = String::new();
        if !file.entries.is_empty() {
            prompt.push_str("\n- What you remember about the user from earlier conversations. Use it quietly to fit your answers to them; don't mention that you remember unless asked:");
            for entry in &file.entries {
                prompt.push_str("\n  - ");
                prompt.push_str(&entry.text);
            }
        }
        prompt.push_str("\n- If the user tells you something lasting about how they like answers (length, format, tools, language) or a stable fact about themselves or their work, end your reply with a hidden note: [remember: one short sentence]. Only for things worth knowing in future conversations. Never for secrets, passwords, keys, or sensitive personal details (health, money, relationships).");
        prompt
    }
}

/// Runs the curator over a finished stretch of conversation and rewrites memory. Only this writes memory.
pub async fn curate(app: &AppHandle, transcript: &[Message], notes: &[String]) {
    let state = app.state::<MemoryState>();
    if !state.enabled() {
        return;
    }
    let user_turns = transcript.iter().filter(|m| m.role == Role::User).count();
    if notes.is_empty() && user_turns < 3 {
        return;
    }

    let today = ai::local_date();
    let current: Vec<Entry> = {
        let mut file = state.file.lock().unwrap();
        file.entries.retain(|entry| days_between(&entry.confirmed, &today).is_none_or(|d| d <= STALE_DAYS));
        file.entries.clone()
    };

    let mut text = String::new();
    for message in transcript {
        let who = if message.role == Role::User { "User" } else { "Aside" };
        let safe = scrub_secrets(&message.text);
        text.push_str(&format!("{who}: {safe}\n\n"));
    }
    if text.len() > MAX_TRANSCRIPT_CHARS {
        let cut = text.len() - MAX_TRANSCRIPT_CHARS;
        let cut = (cut..text.len()).find(|&i| text.is_char_boundary(i)).unwrap_or(0);
        text = text[cut..].to_string();
    }

    let safe_notes: Vec<String> = notes
        .iter()
        .filter(|n| !contains_secret(n))
        .map(|n| scrub_secrets(n))
        .collect();

    let input = serde_json::json!({
        "today": today,
        "current_memory": current.iter().map(|e| serde_json::json!({ "text": e.text, "kind": e.kind, "confirmed": e.confirmed })).collect::<Vec<_>>(),
        "notes_from_this_conversation": safe_notes,
        "conversation": text,
    });

    let Some(reply) = ai::complete_once(app, CURATOR_PROMPT, &input.to_string()).await else {
        return;
    };
    let Some(entries) = parse_entries(&reply) else {
        return;
    };

    let mut file = state.file.lock().unwrap();
    let mut next = Vec::new();
    let mut total = 0;
    for (raw_text, kind, confirmed) in entries {
        if contains_secret(&raw_text) {
            continue;
        }
        let text = scrub_secrets(&raw_text);
        if text.trim().is_empty() || next.len() >= MAX_ENTRIES || total + text.len() > MAX_CHARS {
            break;
        }
        total += text.len();
        let id = match file.entries.iter().find(|e| e.text == text) {
            Some(existing) => existing.id,
            None => {
                file.next_id = file.next_id.max(1);
                let id = file.next_id;
                file.next_id += 1;
                id
            }
        };
        let confirmed = if confirmed.len() == 10 { confirmed } else { today.clone() };
        next.push(Entry { id, text, kind, confirmed });
    }
    file.entries = next;
    let snapshot = file.clone();
    drop(file);
    crate::diag::info(format!("memory curated: {} entries", snapshot.entries.len()));
    if state.save(&snapshot).is_ok() {
        let _ = app.emit("memory-changed", ());
    }
}

const CURATOR_PROMPT: &str = "You maintain a small memory about one user of a desktop assistant called Aside. \
You get today's date, the current memory, notes the assistant flagged during the conversation, and the conversation itself. \
Return the complete updated memory as JSON: {\"entries\": [{\"text\": \"...\", \"kind\": \"preference\" | \"fact\", \"confirmed\": \"YYYY-MM-DD\"}]}.\n\
Rules:\n\
- Keep only lasting things useful in future conversations: how the user likes answers (length, format, tools, language, tone) as \"preference\", and stable facts about them and their work (stack, projects, role, terms they use) as \"fact\".\n\
- Each entry is one short, plain sentence about the user, at most 160 characters, written like \"Prefers PowerShell over bash.\"\n\
- Merge duplicates and near-duplicates into one entry. If the conversation contradicts an entry, update or remove it.\n\
- Set \"confirmed\" to today for entries the conversation or notes support; keep the old date otherwise.\n\
- Never store secrets, passwords, API keys, or sensitive personal details (health, money, relationships, exact addresses). Never store one-off questions or temporary tasks.\n\
- At most 30 entries; if over, drop the least useful.\n\
- If nothing changes, return the current memory unchanged.\n\
Reply with the JSON only.";

fn parse_entries(reply: &str) -> Option<Vec<(String, String, String)>> {
    let start = reply.find('{')?;
    let end = reply.rfind('}')?;
    let value: Value = serde_json::from_str(&reply[start..=end]).ok()?;
    let items = value["entries"].as_array()?;
    Some(
        items
            .iter()
            .filter_map(|item| {
                let text: String = item["text"].as_str()?.trim().chars().take(MAX_ENTRY_CHARS).collect();
                if text.is_empty() {
                    return None;
                }
                let kind = match item["kind"].as_str() {
                    Some("preference") => "preference",
                    _ => "fact",
                };
                let confirmed = item["confirmed"].as_str().unwrap_or_default().to_string();
                Some((text, kind.to_string(), confirmed))
            })
            .collect(),
    )
}

/// Days from `a` to `b` (both YYYY-MM-DD), or None if either is malformed.
fn days_between(a: &str, b: &str) -> Option<i64> {
    Some(day_number(b)? - day_number(a)?)
}

fn day_number(date: &str) -> Option<i64> {
    let mut parts = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    // Days since an epoch, from the civil calendar (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe)
}

fn emit_changed(app: &AppHandle) {
    let _ = app.emit("memory-changed", ());
}

#[tauri::command]
pub fn get_memory(state: State<'_, MemoryState>) -> MemoryView {
    state.view()
}

#[tauri::command]
pub fn set_memory_enabled(app: AppHandle, state: State<'_, MemoryState>, enabled: bool) -> Result<(), String> {
    let snapshot = {
        let mut file = state.file.lock().unwrap();
        file.enabled = enabled;
        file.clone()
    };
    state.save(&snapshot)?;
    emit_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn update_memory_entry(app: AppHandle, state: State<'_, MemoryState>, id: u64, text: String) -> Result<(), String> {
    if contains_secret(&text) {
        return Err("Memory doesn't store API keys, tokens, or passwords.".into());
    }
    let text: String = scrub_secrets(&text).trim().chars().take(MAX_ENTRY_CHARS).collect();
    let snapshot = {
        let mut file = state.file.lock().unwrap();
        if text.is_empty() {
            file.entries.retain(|e| e.id != id);
        } else if let Some(entry) = file.entries.iter_mut().find(|e| e.id == id) {
            entry.text = text;
            entry.confirmed = ai::local_date();
        }
        file.clone()
    };
    state.save(&snapshot)?;
    emit_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn delete_memory_entry(app: AppHandle, state: State<'_, MemoryState>, id: u64) -> Result<(), String> {
    let snapshot = {
        let mut file = state.file.lock().unwrap();
        file.entries.retain(|e| e.id != id);
        file.clone()
    };
    state.save(&snapshot)?;
    emit_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn clear_memory(app: AppHandle, state: State<'_, MemoryState>) -> Result<(), String> {
    let snapshot = {
        let mut file = state.file.lock().unwrap();
        file.entries.clear();
        file.clone()
    };
    state.save(&snapshot)?;
    emit_changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn open_memory_file(app: AppHandle, state: State<'_, MemoryState>) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let path = state
        .path
        .clone()
        .ok_or("The memory file location could not be found.")?;
    if !path.exists() {
        let snapshot = state.file.lock().unwrap().clone();
        state.save(&snapshot)?;
    }
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|err| format!("Couldn't open memory file: {err}"))
}

#[tauri::command]
pub async fn export_memory_markdown(app: AppHandle, state: State<'_, MemoryState>) -> Result<String, String> {
    use tauri_plugin_opener::OpenerExt;
    let path = state
        .path
        .clone()
        .ok_or("The app data folder could not be found.")?;
    let md = {
        let file = state.file.lock().unwrap();
        render_markdown(&file.entries)
    };
    let out_path = path.with_file_name("aside-memory.md");
    if let Some(dir) = out_path.parent() {
        std::fs::create_dir_all(dir).map_err(|err| format!("Couldn't export memory: {err}"))?;
    }
    std::fs::write(&out_path, &md).map_err(|err| format!("Couldn't write Markdown file: {err}"))?;
    let _ = app.opener().open_path(out_path.to_string_lossy(), None::<&str>);
    Ok(md)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_days_across_months_and_years() {
        assert_eq!(days_between("2026-11-01", "2026-11-22"), Some(21));
        assert_eq!(days_between("2025-12-31", "2026-01-01"), Some(1));
        assert_eq!(days_between("2024-02-28", "2024-03-01"), Some(2));
        assert_eq!(days_between("bad", "2026-01-01"), None);
    }

    #[test]
    fn parses_curator_json_inside_extra_text() {
        let reply = "Here you go:\n{\"entries\": [{\"text\": \"Prefers PowerShell.\", \"kind\": \"preference\", \"confirmed\": \"2026-11-22\"}, {\"text\": \"\"}]}";
        let entries = parse_entries(reply).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, "Prefers PowerShell.");
        assert_eq!(entries[0].1, "preference");
    }

    #[test]
    fn scrubs_api_keys_jwts_and_passwords_without_touching_normal_text() {
        let normal = "Prefers short Rust answers and uses Windows PowerShell.";
        assert!(!contains_secret(normal));
        assert_eq!(scrub_secrets(normal), normal);

        let key = "My key is sk-proj-abcdefghijklmnopqrstuvwxyz123456";
        assert!(contains_secret(key));
        assert_eq!(scrub_secrets(key), "My key is [REDACTED]");

        let jwt = "Token eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcDEF1234567890";
        assert!(contains_secret(jwt));
        assert_eq!(scrub_secrets(jwt), "Token [REDACTED]");

        let db = "Connect via postgresql://admin:supersecret99@db.local/prod";
        assert!(contains_secret(db));
        assert!(scrub_secrets(db).contains("[REDACTED]"));

        let pwd = "password = my_secret_passphrase";
        assert!(contains_secret(pwd));
        assert_eq!(scrub_secrets(pwd), "[REDACTED]");
    }

    #[test]
    fn renders_grouped_markdown_export() {
        let entries = vec![
            Entry { id: 1, text: "Keep answers brief.".into(), kind: "preference".into(), confirmed: "2026-12-01".into() },
            Entry { id: 2, text: "Builds Tauri apps on Windows.".into(), kind: "fact".into(), confirmed: "2026-12-02".into() },
        ];
        let md = render_markdown(&entries);
        assert!(md.contains("## How I like answers"));
        assert!(md.contains("- Keep answers brief. (2026-12-01)"));
        assert!(md.contains("## About me and my work"));
        assert!(md.contains("- Builds Tauri apps on Windows. (2026-12-02)"));
    }
}
