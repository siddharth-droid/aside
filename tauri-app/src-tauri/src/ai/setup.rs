//! Zero-key setup (PRODUCT.md v5):
//! 1. One-click OpenRouter OAuth PKCE sign-in via a temporary localhost callback listener.
//! 2. Live local runtime and model discovery for Ollama (:11434) and LM Studio (:1234).
//! 3. Detection of installed local AI CLIs (`claude`, `codex`, `gemini`).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use base64::Engine;
use serde::Serialize;
use serde_json::{Value, json};
use tauri::AppHandle;

const OPENROUTER_AUTH_URL: &str = "https://openrouter.ai/auth";
const OPENROUTER_KEYS_URL: &str = "https://openrouter.ai/api/v1/auth/keys";
const OLLAMA_TAGS_URL: &str = "http://127.0.0.1:11434/api/tags";
const LMSTUDIO_MODELS_URL: &str = "http://127.0.0.1:1234/v1/models";
const AUTH_TIMEOUT: Duration = Duration::from_secs(120);
const PROBE_TIMEOUT: Duration = Duration::from_millis(450);

static OAUTH_ATTEMPT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Default, Serialize)]
pub struct LocalAiStatus {
    pub ollama_running: bool,
    pub ollama_models: Vec<String>,
    pub lmstudio_running: bool,
    pub lmstudio_models: Vec<String>,
    /// Installed CLI provider IDs (`claude_cli`, `codex_cli`, `gemini_cli`).
    pub clis: Vec<String>,
}

/// Probes Ollama, LM Studio, and installed local AI CLIs concurrently.
#[tauri::command]
pub async fn detect_local_ai() -> LocalAiStatus {
    let client = reqwest::Client::builder()
        .connect_timeout(PROBE_TIMEOUT)
        .timeout(PROBE_TIMEOUT)
        .build()
        .unwrap_or_default();

    let ollama_client = client.clone();
    let lm_client = client;

    let ollama_task = tauri::async_runtime::spawn(async move { probe_ollama(&ollama_client).await });
    let lm_task = tauri::async_runtime::spawn(async move { probe_lmstudio(&lm_client).await });
    let cli_task = tauri::async_runtime::spawn_blocking(detect_clis);

    let (ollama_running, ollama_models) = ollama_task.await.unwrap_or((false, Vec::new()));
    let (lmstudio_running, lmstudio_models) = lm_task.await.unwrap_or((false, Vec::new()));
    let clis = cli_task.await.unwrap_or_default();

    LocalAiStatus {
        ollama_running,
        ollama_models,
        lmstudio_running,
        lmstudio_models,
        clis,
    }
}

/// Picks the first installed model on a local runtime when the user hasn't typed one.
pub fn first_local_model(ollama: bool) -> Option<String> {
    let url = if ollama { OLLAMA_TAGS_URL } else { LMSTUDIO_MODELS_URL };
    let parsed = url.strip_prefix("http://")?;
    let (addr, path) = parsed.split_once('/')?;
    let sock: std::net::SocketAddr = addr.parse().ok()?;
    let mut stream = TcpStream::connect_timeout(&sock, Duration::from_millis(300)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
    let req = format!("GET /{path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).ok()?;
    let mut buf = String::new();
    let _ = stream.read_to_string(&mut buf);
    let (_, body) = buf.split_once("\r\n\r\n")?;
    if ollama {
        parse_ollama_models(body).into_iter().next()
    } else {
        parse_lmstudio_models(body).into_iter().next()
    }
}

async fn probe_ollama(client: &reqwest::Client) -> (bool, Vec<String>) {
    let Ok(resp) = client.get(OLLAMA_TAGS_URL).send().await else {
        return (false, Vec::new());
    };
    if !resp.status().is_success() {
        return (false, Vec::new());
    }
    let body = resp.text().await.unwrap_or_default();
    (true, parse_ollama_models(&body))
}

async fn probe_lmstudio(client: &reqwest::Client) -> (bool, Vec<String>) {
    let Ok(resp) = client.get(LMSTUDIO_MODELS_URL).send().await else {
        return (false, Vec::new());
    };
    if !resp.status().is_success() {
        return (false, Vec::new());
    }
    let body = resp.text().await.unwrap_or_default();
    (true, parse_lmstudio_models(&body))
}

fn parse_ollama_models(body: &str) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    val["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["name"].as_str().map(str::trim))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse_lmstudio_models(body: &str) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    val["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str().map(str::trim))
        .filter(|s| !s.is_empty() && !s.contains("embed"))
        .map(str::to_owned)
        .collect()
}

fn detect_clis() -> Vec<String> {
    let mut found = Vec::new();
    for (id, bin) in [
        ("claude_cli", "claude"),
        ("codex_cli", "codex"),
        ("gemini_cli", "gemini"),
    ] {
        if cli_installed(bin) {
            found.push(id.to_string());
        }
    }
    found
}

pub fn cli_installed(binary: &str) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("where.exe")
            .arg(binary)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(not(windows))]
    {
        Command::new("which")
            .arg(binary)
            .output()
            .is_ok_and(|o| o.status.success())
    }
}

/// Runs the OpenRouter OAuth PKCE flow in the system browser and saves the resulting key
/// directly into Windows Credential Manager.
#[tauri::command]
pub async fn sign_in_openrouter(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;

    let attempt = OAUTH_ATTEMPT.fetch_add(1, Ordering::SeqCst) + 1;
    let verifier = generate_verifier();
    let challenge = pkce_s256_challenge(&verifier);

    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|err| format!("Couldn't start local sign-in listener: {err}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|err| format!("Couldn't configure sign-in listener: {err}"))?;
    let port = listener
        .local_addr()
        .map_err(|err| format!("Couldn't read local port: {err}"))?
        .port();

    let callback = format!("http://127.0.0.1:{port}/callback");
    let auth_url = format!(
        "{OPENROUTER_AUTH_URL}?callback_url={}&code_challenge={challenge}&code_challenge_method=S256",
        percent_encode(&callback)
    );

    app.opener()
        .open_url(&auth_url, None::<&str>)
        .map_err(|err| format!("Couldn't open your browser: {err}"))?;

    let code = tauri::async_runtime::spawn_blocking(move || wait_for_oauth_code(listener, attempt))
        .await
        .map_err(|_| "Sign-in listener stopped unexpectedly.".to_string())??;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .unwrap_or_default();

    let resp = client
        .post(OPENROUTER_KEYS_URL)
        .header("Content-Type", "application/json")
        .body(
            json!({
                "code": code,
                "code_verifier": verifier,
                "code_challenge_method": "S256",
            })
            .to_string(),
        )
        .send()
        .await
        .map_err(|err| format!("Couldn't reach OpenRouter to finish sign-in: {err}"))?;

    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("OpenRouter sign-in failed ({status}). Try again or paste a key manually."));
    }
    let parsed: Value = serde_json::from_str(&body)
        .map_err(|_| "OpenRouter returned an unreadable sign-in response.".to_string())?;
    let key = parsed["key"]
        .as_str()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .ok_or_else(|| "OpenRouter did not return an API key.".to_string())?;

    crate::credentials::save_provider_key("openrouter".into(), key.to_owned())?;
    crate::diag::info("OpenRouter connected via OAuth PKCE");
    Ok(())
}

fn wait_for_oauth_code(listener: TcpListener, attempt: u64) -> Result<String, String> {
    let deadline = Instant::now() + AUTH_TIMEOUT;
    loop {
        if OAUTH_ATTEMPT.load(Ordering::SeqCst) != attempt {
            return Err("Sign-in was superseded by a newer attempt.".into());
        }
        if Instant::now() >= deadline {
            return Err("Sign-in timed out after 2 minutes. Click Connect OpenRouter to try again.".into());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    continue;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or_default();
                let path = first_line.split_whitespace().nth(1).unwrap_or_default();
                if path.starts_with("/favicon") {
                    let _ = write_http_response(&mut stream, "404 Not Found", "text/plain", "");
                    continue;
                }
                if let Some(code) = extract_query_param(path, "code") {
                    let html = "<!doctype html><html><head><meta charset=\"utf-8\"><title>Aside</title>\
                        <style>body{margin:0;height:100vh;display:grid;place-items:center;background:#111;color:#f4f4f2;font:15px/1.5 system-ui,sans-serif;text-align:center}\
                        @media(prefers-color-scheme:light){body{background:#f7f6f3;color:#111}}p{color:#858582;margin-top:6px;font-size:13px}</style></head>\
                        <body><div><strong>Connected to Aside</strong><p>You can close this tab and return to Aside.</p></div></body></html>";
                    let _ = write_http_response(&mut stream, "200 OK", "text/html; charset=utf-8", html);
                    return Ok(code);
                }
                let err_html = "<!doctype html><html><head><meta charset=\"utf-8\"><title>Aside</title>\
                    <style>body{margin:0;height:100vh;display:grid;place-items:center;background:#111;color:#f4f4f2;font:15px/1.5 system-ui,sans-serif}</style></head>\
                    <body><div>Sign-in cancelled. Return to Aside to try again.</div></body></html>";
                let _ = write_http_response(&mut stream, "400 Bad Request", "text/html; charset=utf-8", err_html);
                return Err("OpenRouter sign-in was cancelled.".into());
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(err) => return Err(format!("Sign-in listener error: {err}")),
        }
    }
}

fn write_http_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) -> std::io::Result<()> {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(resp.as_bytes())?;
    stream.flush()
}

fn extract_query_param(path: &str, key: &str) -> Option<String> {
    let (_, query) = path.split_once('?')?;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == key {
            let decoded = percent_decode(v);
            if !decoded.trim().is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn generate_verifier() -> String {
    let mut entropy = [0u8; 32];
    fill_random_bytes(&mut entropy);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(entropy)
}

fn fill_random_bytes(out: &mut [u8]) {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};

    // Mix OS-seeded RandomState SipHash instances with high-resolution clock ticks and stack addresses.
    for (idx, chunk) in out.chunks_mut(8).enumerate() {
        let s1 = RandomState::new();
        let s2 = RandomState::new();
        let mut h = s1.build_hasher();
        h.write_usize(idx);
        h.write_usize(&s2 as *const _ as usize);
        if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            h.write_u128(d.as_nanos());
        }
        let mut h2 = s2.build_hasher();
        h2.write_u64(h.finish());
        let val = h.finish() ^ h2.finish().rotate_left(17);
        let bytes = val.to_le_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
}

/// RFC 7636 S256 code challenge: BASE64URL-ENCODE(SHA256(ASCII(code_verifier))).
fn pkce_s256_challenge(verifier: &str) -> String {
    let digest = sha256(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

/// Compact FIPS 180-4 SHA-256 implementation (zero extra crate dependencies).
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];

    let bit_len = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for block in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *s = s.wrapping_add(v);
        }
    }

    let mut out = [0u8; 32];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_rfc7636_pkce_s256_vector() {
        // Official RFC 7636 Appendix B test vector:
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            pkce_s256_challenge(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn parses_local_runtime_model_lists() {
        let ollama = r#"{"models":[{"name":"qwen2.5vl:7b"},{"name":"llama3.2:latest"}]}"#;
        assert_eq!(parse_ollama_models(ollama), vec!["qwen2.5vl:7b", "llama3.2:latest"]);

        let lm = r#"{"data":[{"id":"qwen2.5-7b-instruct"},{"id":"text-embedding-nomic"}]}"#;
        assert_eq!(parse_lmstudio_models(lm), vec!["qwen2.5-7b-instruct"]);
    }

    #[test]
    fn extracts_and_decodes_oauth_callback_code() {
        assert_eq!(
            extract_query_param("/callback?state=1&code=or_code%2B123", "code").as_deref(),
            Some("or_code+123")
        );
        assert_eq!(extract_query_param("/callback?error=access_denied", "code"), None);
    }
}
