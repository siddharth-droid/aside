//! Minimal Server-Sent Events reader shared by the HTTP providers.

use serde_json::Value;

pub struct SseReader {
    response: reqwest::Response,
    buffer: Vec<u8>,
    ended: bool,
}

impl SseReader {
    pub fn new(response: reqwest::Response) -> Self {
        Self {
            response,
            buffer: Vec::new(),
            ended: false,
        }
    }

    /// Returns the `data` of the next event, or `None` when the stream has closed.
    /// Events without data (comments, keep-alives) are skipped.
    pub async fn next_data(&mut self) -> Result<Option<String>, String> {
        loop {
            if let Some((end, separator_len)) = find_event_end(&self.buffer) {
                let block = String::from_utf8_lossy(&self.buffer[..end]).into_owned();
                self.buffer.drain(..end + separator_len);
                if let Some(data) = event_data(&block) {
                    return Ok(Some(data));
                }
                continue;
            }

            if self.ended {
                // Flush a final event that wasn't followed by a blank line.
                let block = String::from_utf8_lossy(&self.buffer).into_owned();
                self.buffer.clear();
                return Ok(event_data(&block));
            }

            match self.response.chunk().await {
                Ok(Some(chunk)) => self.buffer.extend_from_slice(&chunk),
                Ok(None) => self.ended = true,
                Err(err) => return Err(format!("The connection was interrupted: {err}")),
            }
        }
    }
}

/// Finds the blank line that ends an SSE event; returns its start and length.
fn find_event_end(buffer: &[u8]) -> Option<(usize, usize)> {
    let lf = buffer.windows(2).position(|w| w == b"\n\n").map(|i| (i, 2));
    let crlf = buffer.windows(4).position(|w| w == b"\r\n\r\n").map(|i| (i, 4));
    match (lf, crlf) {
        (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
        (a, b) => a.or(b),
    }
}

/// Joins the `data:` lines of one event block.
fn event_data(block: &str) -> Option<String> {
    let lines: Vec<&str> = block
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(|rest| rest.strip_prefix(' ').unwrap_or(rest))
        .collect();
    if lines.is_empty() { None } else { Some(lines.join("\n")) }
}

/// Pulls `error.message` out of an error body, falling back to the raw text.
pub fn error_message(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| value["error"]["message"].as_str().map(str::to_owned))
        .unwrap_or_else(|| {
            let trimmed = body.trim();
            if trimmed.is_empty() {
                "no details".into()
            } else {
                trimmed.chars().take(300).collect()
            }
        })
}
