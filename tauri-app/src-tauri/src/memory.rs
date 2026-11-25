//! Aside's memory: the one thing kept beyond a session (see PRODUCT.md, "Memory").
//!
//! - While answering, the model may leave hidden `[remember: …]` notes (stripped from the reply).
//! - A curator runs when a conversation ends (New chat, or 10 idle minutes). It is the only thing
//!   that writes memory: it reads the notes and the conversation, and rewrites the entries.
//! - Memory is a small local JSON file, capped at about a page. Entries carry the date they were last
//!   confirmed; ones not confirmed for six months are dropped.
//! - Settings shows every entry; the user can edit, delete, clear, or turn memory off.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::ai::{self, Message, Role};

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
        let text = serde_json::to_string_pretty(file).map_err(|err| err.to_string())?;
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
        text.push_str(&format!("{who}: {}\n\n", message.text));
    }
    if text.len() > MAX_TRANSCRIPT_CHARS {
        let cut = text.len() - MAX_TRANSCRIPT_CHARS;
        let cut = (cut..text.len()).find(|&i| text.is_char_boundary(i)).unwrap_or(0);
        text = text[cut..].to_string();
    }

    let input = serde_json::json!({
        "today": today,
        "current_memory": current.iter().map(|e| serde_json::json!({ "text": e.text, "kind": e.kind, "confirmed": e.confirmed })).collect::<Vec<_>>(),
        "notes_from_this_conversation": notes,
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
    for (text, kind, confirmed) in entries {
        if next.len() >= MAX_ENTRIES || total + text.len() > MAX_CHARS {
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
    let text: String = text.trim().chars().take(MAX_ENTRY_CHARS).collect();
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
}
