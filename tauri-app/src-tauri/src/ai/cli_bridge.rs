//! Bridges to locally installed AI developer CLIs (`claude`, `codex`, `gemini`) in pure read-only
//! completion mode so users with existing CLI logins can use Aside without pasting API keys.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;

use base64::Engine;
use serde_json::Value;

use super::vision::PROMPT_VISION;
use super::{BoxFuture, Message, Provider, Role, deepseek, local_date};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CliKind {
    Claude,
    Codex,
    Gemini,
}

impl CliKind {
    pub fn label(self) -> &'static str {
        match self {
            CliKind::Claude => "Claude CLI",
            CliKind::Codex => "Codex CLI",
            CliKind::Gemini => "Gemini CLI",
        }
    }

    fn binary(self) -> &'static str {
        match self {
            CliKind::Claude => "claude",
            CliKind::Codex => "codex",
            CliKind::Gemini => "gemini",
        }
    }
}

pub struct CliBridge {
    kind: CliKind,
    model: String,
}

impl CliBridge {
    pub fn new(kind: CliKind, model: String) -> Self {
        Self { kind, model }
    }

    fn build_prompt(kind: CliKind, system: &str, history: &[Message], temp_image: Option<&PathBuf>) -> String {
        let mut out = String::new();
        out.push_str("<system_instructions>\n");
        out.push_str(system.trim());
        out.push_str("\n</system_instructions>\n\n");
        if history.len() > 1 {
            out.push_str("<conversation_history>\n");
            for msg in &history[..history.len() - 1] {
                let who = match msg.role {
                    Role::User => "User",
                    Role::Assistant => "Assistant",
                };
                out.push_str(who);
                out.push_str(": ");
                out.push_str(msg.text.trim());
                out.push('\n');
            }
            out.push_str("</conversation_history>\n\n");
        }
        if let Some(path) = temp_image {
            if kind != CliKind::Codex {
                out.push_str(&format!(
                    "[Attached screen capture saved at: {}]\n\n",
                    path.display()
                ));
            }
        }
        if let Some(last) = history.last() {
            out.push_str(last.text.trim());
        }
        out
    }

    async fn run_cli(
        &self,
        system: &str,
        history: &[Message],
        on_chunk: &mut (dyn FnMut(&str) + Send),
    ) -> Result<String, String> {
        let kind = self.kind;
        let model = self.model.trim().to_string();

        // Save the latest image to a short-lived temp file if present.
        let latest_png = history.iter().rev().find_map(|m| m.image.as_ref()).cloned();
        let temp_path = latest_png.and_then(|b64| write_temp_png(&b64));
        let prompt = Self::build_prompt(kind, system, history, temp_path.as_ref());

        let (tx, rx) = mpsc::channel::<Result<String, String>>();
        let temp_for_thread = temp_path.clone();

        std::thread::spawn(move || {
            let result = execute_blocking(kind, &model, &prompt, temp_for_thread.as_ref(), &tx);
            if let Some(path) = temp_for_thread {
                let _ = std::fs::remove_file(path);
            }
            if let Err(err) = result {
                let _ = tx.send(Err(err));
            }
        });

        let mut full = String::new();
        loop {
            match rx.try_recv() {
                Ok(Ok(piece)) => {
                    if !piece.is_empty() {
                        full.push_str(&piece);
                        on_chunk(&piece);
                    }
                }
                Ok(Err(err)) => return Err(err),
                Err(mpsc::TryRecvError::Empty) => {
                    tauri::async_runtime::spawn_blocking(|| std::thread::sleep(std::time::Duration::from_millis(16)))
                        .await
                        .ok();
                }
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        }

        if full.trim().is_empty() {
            Err(format!("{} returned an empty reply. Make sure you are signed in (`{} --help`).", kind.label(), kind.binary()))
        } else {
            Ok(full)
        }
    }
}

fn write_temp_png(b64: &str) -> Option<PathBuf> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!("aside-capture-{nanos}.png"));
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

fn spawn_cli_command(kind: CliKind, model: &str, temp_image: Option<&PathBuf>) -> Command {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // On Windows, npm-installed CLIs (`claude.cmd`, `codex.cmd`, `gemini.cmd`) resolve reliably via cmd /c.
        let mut c = Command::new("cmd.exe");
        c.creation_flags(CREATE_NO_WINDOW);
        c.arg("/d").arg("/s").arg("/c").arg(kind.binary());
        c
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new(kind.binary());

    match kind {
        CliKind::Claude => {
            cmd.args([
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--max-turns",
                "1",
                "--tools",
                "",
            ]);
            if !model.is_empty() {
                cmd.args(["--model", model]);
            }
        }
        CliKind::Codex => {
            cmd.args([
                "exec",
                "--json",
                "--skip-git-repo-check",
                "--sandbox",
                "read-only",
            ]);
            if !model.is_empty() {
                cmd.args(["-m", model]);
            }
            if let Some(img) = temp_image {
                cmd.arg("-i").arg(img);
            }
            cmd.arg("-");
        }
        CliKind::Gemini => {
            cmd.args(["-p", "", "--output-format", "stream-json"]);
            if !model.is_empty() {
                cmd.args(["-m", model]);
            }
        }
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

fn execute_blocking(
    kind: CliKind,
    model: &str,
    prompt: &str,
    temp_image: Option<&PathBuf>,
    tx: &mpsc::Sender<Result<String, String>>,
) -> Result<(), String> {
    let mut child = spawn_cli_command(kind, model, temp_image)
        .spawn()
        .map_err(|err| format!("Couldn't start {}: {err}. Install `{}` or switch providers in Settings.", kind.label(), kind.binary()))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(prompt.as_bytes());
    }

    let stdout = child.stdout.take().ok_or("Couldn't read CLI output.")?;
    let reader = BufReader::new(stdout);
    let mut streamed_any = false;

    for line in reader.lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(piece) = parse_cli_stream_line(kind, trimmed, &mut streamed_any) {
            if !piece.is_empty() {
                let _ = tx.send(Ok(piece));
            }
        }
    }

    let output = child
        .wait_with_output()
        .map_err(|err| format!("{} exited with an error: {err}", kind.label()))?;

    if !output.status.success() && !streamed_any {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.lines().find(|l| !l.trim().is_empty()).unwrap_or("check that you are signed in");
        return Err(format!("{} failed: {}", kind.label(), detail.trim()));
    }
    Ok(())
}

fn parse_cli_stream_line(kind: CliKind, line: &str, streamed_any: &mut bool) -> Option<String> {
    let Ok(val) = serde_json::from_str::<Value>(line) else {
        // Plain-text fallback if a CLI version outputs raw text lines.
        *streamed_any = true;
        return Some(format!("{line}\n"));
    };

    match kind {
        CliKind::Claude => {
            if val["type"].as_str() == Some("stream_event") {
                if let Some(delta) = val["event"]["delta"]["text"].as_str().filter(|s| !s.is_empty()) {
                    *streamed_any = true;
                    return Some(delta.to_owned());
                }
            }
            if !*streamed_any && val["type"].as_str() == Some("result") {
                if let Some(res) = val["result"].as_str().filter(|s| !s.is_empty()) {
                    *streamed_any = true;
                    return Some(res.to_owned());
                }
            }
            None
        }
        CliKind::Codex => {
            if val["type"].as_str() == Some("item.completed")
                && val["item"]["type"].as_str() == Some("agent_message")
            {
                if let Some(text) = val["item"]["text"].as_str().filter(|s| !s.is_empty()) {
                    *streamed_any = true;
                    return Some(text.to_owned());
                }
            }
            None
        }
        CliKind::Gemini => {
            if val["type"].as_str() == Some("message") && val["role"].as_str() == Some("assistant") {
                if let Some(text) = val["content"].as_str().filter(|s| !s.is_empty()) {
                    *streamed_any = true;
                    return Some(text.to_owned());
                }
            }
            None
        }
    }
}

impl Provider for CliBridge {
    fn stream_reply<'a>(
        &'a self,
        history: &'a [Message],
        extra_system: &'a str,
        on_chunk: &'a mut (dyn FnMut(&str) + Send),
    ) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let mut system = deepseek::system_prompt(&local_date(), false);
            if history.iter().any(|m| m.image.is_some()) {
                system.push_str(PROMPT_VISION);
            }
            system.push_str(extra_system);
            self.run_cli(&system, history, on_chunk).await
        })
    }

    fn complete<'a>(&'a self, system: &'a str, user: &'a str) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let history = [Message {
                role: Role::User,
                text: user.to_string(),
                image: None,
            }];
            self.run_cli(system, &history, &mut |_| {}).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_claude_codex_and_gemini_json_lines() {
        let mut seen = false;
        let claude_delta = r#"{"type":"stream_event","event":{"delta":{"text":"Hello "}}}"#;
        assert_eq!(parse_cli_stream_line(CliKind::Claude, claude_delta, &mut seen).as_deref(), Some("Hello "));
        assert!(seen);

        let mut seen_codex = false;
        let codex_msg = r#"{"type":"item.completed","item":{"type":"agent_message","text":"Done."}}"#;
        assert_eq!(parse_cli_stream_line(CliKind::Codex, codex_msg, &mut seen_codex).as_deref(), Some("Done."));

        let mut seen_gemini = false;
        let gemini_msg = r#"{"type":"message","role":"assistant","content":"Hi there."}"#;
        assert_eq!(parse_cli_stream_line(CliKind::Gemini, gemini_msg, &mut seen_gemini).as_deref(), Some("Hi there."));
    }
}
