//! Opt-in Model Context Protocol (MCP) client with inline "Ask first" approvals (PRODUCT.md v5).
//!
//! Supports both local `stdio` servers (spawned cleanly with `CREATE_NO_WINDOW`) and remote
//! Streamable HTTP / JSON-RPC servers, with optional bearer tokens in Windows Credential Manager.
//!
//! Three-tier permission model:
//! - Auto-read: server has `allow_read_only = true` AND tool has `readOnlyHint = true` and `destructiveHint != true`.
//! - Always allow: user explicitly clicked "Always allow" for that specific tool on that server.
//! - Ask first (default): pauses execution and asks the user inline inside the Island panel.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::popup::POPUP_LABEL;

const PROTOCOL_VERSION: &str = "2024-11-05";
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(120);
const HTTP_TIMEOUT: Duration = Duration::from_secs(25);
const MAX_TOOL_OUTPUT_CHARS: usize = 12_000;

fn default_true() -> bool {
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum McpTransport {
    Stdio,
    Http,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    pub transport: McpTransport,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default = "default_true")]
    pub allow_read_only: bool,
    #[serde(default)]
    pub always_allowed: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct McpServerView {
    #[serde(flatten)]
    pub config: McpServerConfig,
    pub has_token: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct McpToolSpec {
    /// Function name exposed to LLM providers (`mcp__{server}__{tool}`, max 64 chars).
    pub exposed_name: String,
    pub server_id: String,
    pub server_name: String,
    pub tool_name: String,
    pub description: String,
    pub input_schema: Value,
    pub read_only_hint: bool,
    pub destructive_hint: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApprovalDecision {
    Allow,
    Always,
    Deny,
}

#[derive(Clone, Serialize)]
struct ApprovalRequestPayload {
    id: String,
    server_name: String,
    tool_name: String,
    arguments: String,
    destructive: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct McpConfigFile {
    #[serde(default)]
    servers: Vec<McpServerConfig>,
}

struct StdioSession {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl StdioSession {
    fn spawn(command: &str, args: &[String]) -> Result<Self, String> {
        #[cfg(windows)]
        let mut cmd = {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let trimmed = command.trim();
            if trimmed.ends_with(".exe") || trimmed.contains('\\') || trimmed.contains('/') {
                let mut c = Command::new(trimmed);
                c.creation_flags(CREATE_NO_WINDOW);
                c.args(args);
                c
            } else {
                // Resolve `.cmd` shims like `npx`, `uvx`, `node` cleanly without flashing a console.
                let mut c = Command::new("cmd.exe");
                c.creation_flags(CREATE_NO_WINDOW);
                c.arg("/d").arg("/s").arg("/c").arg(trimmed).args(args);
                c
            }
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let mut c = Command::new(command.trim());
            c.args(args);
            c
        };

        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("Couldn't start MCP server `{command}`: {err}"))?;

        let stdin = child.stdin.take().ok_or("MCP server stdin unavailable.")?;
        let stdout = child.stdout.take().ok_or("MCP server stdout unavailable.")?;

        let mut session = Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
            next_id: 1,
        };
        session.initialize()?;
        Ok(session)
    }

    fn initialize(&mut self) -> Result<(), String> {
        let _ = self.rpc(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "Aside", "version": env!("CARGO_PKG_VERSION") }
            }),
        )?;
        self.notify("notifications/initialized", json!({}))?;
        Ok(())
    }

    fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let line = format!("{}\n", msg);
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.flush())
            .map_err(|err| format!("Couldn't send notification to MCP server: {err}"))
    }

    fn rpc(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let line = format!("{}\n", req);
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.flush())
            .map_err(|err| format!("Couldn't write to MCP server: {err}"))?;

        let mut buf = String::new();
        for _ in 0..200 {
            buf.clear();
            let n = self
                .stdout
                .read_line(&mut buf)
                .map_err(|err| format!("Couldn't read from MCP server: {err}"))?;
            if n == 0 {
                return Err("MCP server closed unexpectedly.".into());
            }
            let trimmed = buf.trim();
            if trimmed.is_empty() || !trimmed.starts_with('{') {
                continue;
            }
            let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            if val.get("id").and_then(|v| v.as_u64()) != Some(id) {
                continue;
            }
            if let Some(err) = val.get("error") {
                let msg = err["message"].as_str().unwrap_or("MCP server error");
                return Err(msg.to_string());
            }
            return Ok(val["result"].clone());
        }
        Err("MCP server did not reply to request.".into())
    }
}

impl Drop for StdioSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct McpState {
    path: Option<PathBuf>,
    servers: Mutex<Vec<McpServerConfig>>,
    sessions: Mutex<HashMap<String, Arc<Mutex<StdioSession>>>>,
    http_sessions: Mutex<HashMap<String, String>>,
    pending_approvals: Mutex<HashMap<String, mpsc::Sender<ApprovalDecision>>>,
    next_approval_id: AtomicU64,
}

impl McpState {
    pub fn load(app: &AppHandle) -> Self {
        let path = app
            .path()
            .app_config_dir()
            .ok()
            .map(|dir| dir.join("mcp_servers.json"));
        let servers = path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|text| serde_json::from_str::<McpConfigFile>(&text).ok())
            .map(|f| f.servers)
            .unwrap_or_default();
        Self {
            path,
            servers: Mutex::new(servers),
            sessions: Mutex::new(HashMap::new()),
            http_sessions: Mutex::new(HashMap::new()),
            pending_approvals: Mutex::new(HashMap::new()),
            next_approval_id: AtomicU64::new(1),
        }
    }

    fn save(&self, servers: &[McpServerConfig]) -> Result<(), String> {
        let path = self
            .path
            .as_ref()
            .ok_or("The app config folder could not be found.")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|err| format!("Couldn't save MCP servers: {err}"))?;
        }
        let text = serde_json::to_string_pretty(&McpConfigFile {
            servers: servers.to_vec(),
        })
        .map_err(|err| err.to_string())?;
        std::fs::write(path, text).map_err(|err| format!("Couldn't save MCP servers: {err}"))
    }

    pub fn shutdown(&self) {
        self.cancel_all_approvals();
        self.sessions.lock().unwrap().clear();
        self.http_sessions.lock().unwrap().clear();
    }

    pub fn cancel_all_approvals(&self) {
        let mut pending = self.pending_approvals.lock().unwrap();
        for (_, tx) in pending.drain() {
            let _ = tx.send(ApprovalDecision::Deny);
        }
    }

    fn drop_session(&self, id: &str) {
        self.sessions.lock().unwrap().remove(id);
        self.http_sessions.lock().unwrap().remove(id);
    }

    fn get_or_spawn_stdio(&self, server: &McpServerConfig) -> Result<Arc<Mutex<StdioSession>>, String> {
        if let Some(existing) = self.sessions.lock().unwrap().get(&server.id).cloned() {
            return Ok(existing);
        }
        let session = Arc::new(Mutex::new(StdioSession::spawn(&server.command, &server.args)?));
        self.sessions
            .lock()
            .unwrap()
            .insert(server.id.clone(), Arc::clone(&session));
        Ok(session)
    }

    fn views(&self) -> Vec<McpServerView> {
        self.servers
            .lock()
            .unwrap()
            .iter()
            .map(|config| McpServerView {
                has_token: crate::credentials::read_mcp_token(&config.id).is_some(),
                config: config.clone(),
            })
            .collect()
    }
}

/// Cancels any waiting MCP approval prompt and tells the popup to dismiss its approval bar.
pub fn cancel_pending_approvals(app: &AppHandle) {
    if let Some(state) = app.try_state::<McpState>() {
        state.cancel_all_approvals();
    }
    let _ = app.emit_to(POPUP_LABEL, "mcp-approval-cleared", ());
}

pub fn shutdown(app: &AppHandle) {
    if let Some(state) = app.try_state::<McpState>() {
        state.shutdown();
    }
}

/// Discovers tools from all enabled MCP servers. Failures on one server are logged and skipped.
pub async fn list_enabled_tools(app: &AppHandle) -> Vec<McpToolSpec> {
    let servers: Vec<McpServerConfig> = {
        let state = app.state::<McpState>();
        state
            .servers
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.enabled)
            .cloned()
            .collect()
    };
    if servers.is_empty() {
        return Vec::new();
    }

    let mut all = Vec::new();
    for server in servers {
        match list_server_tools(app, &server).await {
            Ok(tools) => all.extend(tools),
            Err(err) => crate::diag::warn(format!("mcp {}: {err}", server.name)),
        }
    }
    all
}

async fn list_server_tools(app: &AppHandle, server: &McpServerConfig) -> Result<Vec<McpToolSpec>, String> {
    let result = match server.transport {
        McpTransport::Stdio => {
            let app = app.clone();
            let server = server.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let state = app.state::<McpState>();
                let session = state.get_or_spawn_stdio(&server)?;
                let res = session.lock().unwrap().rpc("tools/list", json!({}));
                if res.is_err() {
                    state.drop_session(&server.id);
                }
                res
            })
            .await
            .map_err(|_| "MCP stdio worker stopped.".to_string())??
        }
        McpTransport::Http => http_rpc(app, server, "tools/list", json!({})).await?,
    };

    Ok(parse_tools_list(server, &result))
}

fn parse_tools_list(server: &McpServerConfig, result: &Value) -> Vec<McpToolSpec> {
    result["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let tool_name = item["name"].as_str()?.trim().to_string();
            if tool_name.is_empty() {
                return None;
            }
            let description = item["description"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_string();
            let input_schema = if item.get("inputSchema").is_some_and(|v| v.is_object()) {
                item["inputSchema"].clone()
            } else {
                json!({ "type": "object", "properties": {} })
            };
            let ann = &item["annotations"];
            let read_only_hint = ann["readOnlyHint"].as_bool().unwrap_or(false);
            let destructive_hint = if read_only_hint {
                ann["destructiveHint"].as_bool().unwrap_or(false)
            } else {
                ann["destructiveHint"].as_bool().unwrap_or(true)
            };
            Some(McpToolSpec {
                exposed_name: make_exposed_name(&server.id, &tool_name),
                server_id: server.id.clone(),
                server_name: server.name.clone(),
                tool_name,
                description,
                input_schema,
                read_only_hint,
                destructive_hint,
            })
        })
        .collect()
}

fn make_exposed_name(server_id: &str, tool_name: &str) -> String {
    let sanitize = |s: &str, limit: usize| -> String {
        s.chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
            .take(limit)
            .collect()
    };
    let s = sanitize(server_id, 18);
    let t = sanitize(tool_name, 38);
    format!("mcp__{s}__{t}")
}

/// Checks permission tier, prompts inline inside the Island panel if needed, and runs the MCP tool.
pub async fn call_tool(
    app: &AppHandle,
    spec: &McpToolSpec,
    arguments_json: &str,
    on_status: &(dyn Fn(&str) + Send + Sync),
) -> String {
    let server = {
        let state = app.state::<McpState>();
        state
            .servers
            .lock()
            .unwrap()
            .iter()
            .find(|s| s.id == spec.server_id && s.enabled)
            .cloned()
    };
    let Some(server) = server else {
        return format!("MCP server {} is disabled or removed.", spec.server_name);
    };

    let auto_read = server.allow_read_only && spec.read_only_hint && !spec.destructive_hint;
    let always_allowed = server.always_allowed.iter().any(|t| t == &spec.tool_name);

    if !auto_read && !always_allowed {
        let decision = request_user_approval(app, spec, arguments_json).await;
        match decision {
            ApprovalDecision::Deny => {
                return format!(
                    "The user denied running {}.{}. Briefly acknowledge this and do not retry it.",
                    spec.server_name, spec.tool_name
                );
            }
            ApprovalDecision::Always => {
                if !spec.destructive_hint {
                    remember_always_allow(app, &spec.server_id, &spec.tool_name);
                }
            }
            ApprovalDecision::Allow => {}
        }
    }

    let verb = if spec.read_only_hint { "Checking" } else { "Running" };
    on_status(&format!("{verb} {} · {}", spec.server_name, spec.tool_name));

    let args_val: Value = serde_json::from_str::<Value>(arguments_json)
        .ok()
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}));

    let call_params = json!({
        "name": spec.tool_name,
        "arguments": args_val,
    });

    let result = match server.transport {
        McpTransport::Stdio => {
            let app = app.clone();
            let server_clone = server.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let state = app.state::<McpState>();
                let session = state.get_or_spawn_stdio(&server_clone)?;
                let res = session.lock().unwrap().rpc("tools/call", call_params);
                if res.is_err() {
                    state.drop_session(&server_clone.id);
                }
                res
            })
            .await
            .map_err(|_| "MCP stdio worker stopped.".to_string())
            .and_then(|r| r)
        }
        McpTransport::Http => http_rpc(app, &server, "tools/call", call_params).await,
    };

    match result {
        Ok(val) => format_tool_result(&val),
        Err(err) => format!("Tool error from {}: {err}", spec.server_name),
    }
}

async fn request_user_approval(app: &AppHandle, spec: &McpToolSpec, arguments_json: &str) -> ApprovalDecision {
    let state = app.state::<McpState>();
    let id = format!("mcp-{}", state.next_approval_id.fetch_add(1, Ordering::SeqCst));
    let (tx, rx) = mpsc::channel::<ApprovalDecision>();
    state.pending_approvals.lock().unwrap().insert(id.clone(), tx);

    let pretty_args = serde_json::from_str::<Value>(arguments_json)
        .ok()
        .and_then(|v| serde_json::to_string_pretty(&v).ok())
        .unwrap_or_else(|| arguments_json.trim().to_string());

    let _ = app.emit_to(
        POPUP_LABEL,
        "mcp-approval-request",
        ApprovalRequestPayload {
            id: id.clone(),
            server_name: spec.server_name.clone(),
            tool_name: spec.tool_name.clone(),
            arguments: pretty_args,
            destructive: spec.destructive_hint,
        },
    );

    let decision = tauri::async_runtime::spawn_blocking(move || {
        rx.recv_timeout(APPROVAL_TIMEOUT).unwrap_or(ApprovalDecision::Deny)
    })
    .await
    .unwrap_or(ApprovalDecision::Deny);

    state.pending_approvals.lock().unwrap().remove(&id);
    let _ = app.emit_to(POPUP_LABEL, "mcp-approval-cleared", ());
    decision
}

fn remember_always_allow(app: &AppHandle, server_id: &str, tool_name: &str) {
    let state = app.state::<McpState>();
    let mut servers = state.servers.lock().unwrap();
    if let Some(s) = servers.iter_mut().find(|s| s.id == server_id) {
        if !s.always_allowed.iter().any(|t| t == tool_name) {
            s.always_allowed.push(tool_name.to_string());
            let _ = state.save(&servers);
            let _ = app.emit("mcp-servers-changed", ());
        }
    }
}

fn format_tool_result(val: &Value) -> String {
    let mut text = String::new();
    if let Some(items) = val["content"].as_array() {
        for item in items {
            if let Some(t) = item["text"].as_str() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(t);
            }
        }
    }
    if text.is_empty() {
        text = val.to_string();
    }
    if text.chars().count() > MAX_TOOL_OUTPUT_CHARS {
        let mut clipped: String = text.chars().take(MAX_TOOL_OUTPUT_CHARS).collect();
        clipped.push_str("\n[Tool output truncated]");
        clipped
    } else {
        text
    }
}

async fn http_rpc(
    app: &AppHandle,
    server: &McpServerConfig,
    method: &str,
    params: Value,
) -> Result<Value, String> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(HTTP_TIMEOUT)
        .build()
        .unwrap_or_default();

    let state = app.state::<McpState>();
    let existing_session = state.http_sessions.lock().unwrap().get(&server.id).cloned();
    if existing_session.is_none() && method != "initialize" {
        let init_resp = send_http_jsonrpc(
            &client,
            server,
            None,
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": { "name": "Aside", "version": env!("CARGO_PKG_VERSION") }
                }
            }),
        )
        .await;
        if let Ok((_, Some(sid))) = init_resp {
            state
                .http_sessions
                .lock()
                .unwrap()
                .insert(server.id.clone(), sid);
        }
    }

    let session_id = state.http_sessions.lock().unwrap().get(&server.id).cloned();
    let (val, new_sid) = send_http_jsonrpc(
        &client,
        server,
        session_id.as_deref(),
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": method,
            "params": params,
        }),
    )
    .await?;

    if let Some(sid) = new_sid {
        state
            .http_sessions
            .lock()
            .unwrap()
            .insert(server.id.clone(), sid);
    }

    if let Some(err) = val.get("error") {
        let msg = err["message"].as_str().unwrap_or("MCP HTTP server error");
        return Err(msg.to_string());
    }
    Ok(val["result"].clone())
}

async fn send_http_jsonrpc(
    client: &reqwest::Client,
    server: &McpServerConfig,
    session_id: Option<&str>,
    body: Value,
) -> Result<(Value, Option<String>), String> {
    let url = server.url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("MCP server URL must start with http:// or https://.".into());
    }
    let mut req = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream");
    if let Some(token) = crate::credentials::read_mcp_token(&server.id) {
        req = req.bearer_auth(token);
    }
    if let Some(sid) = session_id {
        req = req.header("Mcp-Session-Id", sid);
    }

    let resp = req
        .body(body.to_string())
        .send()
        .await
        .map_err(|err| format!("Couldn't reach MCP server {}: {err}", server.name))?;

    let status = resp.status();
    let new_sid = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("MCP server {} returned {status}.", server.name));
    }

    let parsed = parse_jsonrpc_http_body(&text)
        .ok_or_else(|| format!("MCP server {} sent an unreadable response.", server.name))?;
    Ok((parsed, new_sid))
}

fn parse_jsonrpc_http_body(body: &str) -> Option<Value> {
    let trimmed = body.trim();
    if trimmed.starts_with('{') {
        return serde_json::from_str::<Value>(trimmed).ok();
    }
    // Streamable HTTP SSE format (`data: {...}`).
    let mut last = None;
    for line in trimmed.lines() {
        if let Some(data) = line.strip_prefix("data:").map(str::trim) {
            if let Ok(val) = serde_json::from_str::<Value>(data) {
                last = Some(val);
            }
        }
    }
    last
}

/* ---------- Tauri commands ---------- */

#[tauri::command]
pub fn get_mcp_servers(state: State<'_, McpState>) -> Vec<McpServerView> {
    state.views()
}

#[tauri::command]
pub fn save_mcp_server(
    app: AppHandle,
    state: State<'_, McpState>,
    server: McpServerConfig,
    token: Option<String>,
) -> Result<Vec<McpServerView>, String> {
    let name: String = server.name.trim().chars().take(40).collect();
    if name.is_empty() {
        return Err("Enter a name for the MCP server.".into());
    }
    let command = server.command.trim().to_string();
    let url = server.url.trim().to_string();
    match server.transport {
        McpTransport::Stdio if command.is_empty() => {
            return Err("Enter the command to start the local MCP server (e.g. npx or uvx).".into());
        }
        McpTransport::Http if !(url.starts_with("http://") || url.starts_with("https://")) => {
            return Err("Enter an MCP URL starting with http:// or https://.".into());
        }
        _ => {}
    }

    let id = if server.id.trim().is_empty() {
        let slug: String = name
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .take(24)
            .collect();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() % 10_000)
            .unwrap_or(0);
        format!("{slug}-{stamp}")
    } else {
        server.id.trim().to_string()
    };

    if let Some(tok) = token.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        crate::credentials::save_mcp_token(&id, tok)?;
    }

    let clean = McpServerConfig {
        id: id.clone(),
        name,
        transport: server.transport,
        enabled: server.enabled,
        command,
        args: server
            .args
            .into_iter()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty())
            .collect(),
        url,
        allow_read_only: server.allow_read_only,
        always_allowed: server.always_allowed,
    };

    state.drop_session(&id);
    {
        let mut servers = state.servers.lock().unwrap();
        if let Some(slot) = servers.iter_mut().find(|s| s.id == id) {
            *slot = clean;
        } else {
            servers.push(clean);
        }
        state.save(&servers)?;
    }
    let _ = app.emit("mcp-servers-changed", ());
    Ok(state.views())
}

#[tauri::command]
pub fn remove_mcp_server(
    app: AppHandle,
    state: State<'_, McpState>,
    id: String,
) -> Result<Vec<McpServerView>, String> {
    state.drop_session(&id);
    let _ = crate::credentials::remove_mcp_token(&id);
    {
        let mut servers = state.servers.lock().unwrap();
        servers.retain(|s| s.id != id);
        state.save(&servers)?;
    }
    let _ = app.emit("mcp-servers-changed", ());
    Ok(state.views())
}

#[tauri::command]
pub async fn test_mcp_server(app: AppHandle, id: String) -> Result<Vec<String>, String> {
    let server = {
        let state = app.state::<McpState>();
        state
            .servers
            .lock()
            .unwrap()
            .iter()
            .find(|s| s.id == id)
            .cloned()
    }
    .ok_or("MCP server not found.")?;

    let tools = list_server_tools(&app, &server).await?;
    Ok(tools.into_iter().map(|t| t.tool_name).collect())
}

#[tauri::command]
pub fn respond_mcp_approval(
    state: State<'_, McpState>,
    id: String,
    decision: ApprovalDecision,
) {
    if let Some(tx) = state.pending_approvals.lock().unwrap().remove(&id) {
        let _ = tx.send(decision);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tool_annotations_with_safe_defaults() {
        let server = McpServerConfig {
            id: "github".into(),
            name: "GitHub".into(),
            transport: McpTransport::Http,
            enabled: true,
            command: String::new(),
            args: Vec::new(),
            url: "https://example.com/mcp".into(),
            allow_read_only: true,
            always_allowed: Vec::new(),
        };
        let payload = json!({
            "tools": [
                {
                    "name": "list_issues",
                    "description": "Lists open issues",
                    "inputSchema": { "type": "object", "properties": {} },
                    "annotations": { "readOnlyHint": true }
                },
                {
                    "name": "delete_repo",
                    "description": "Deletes a repo",
                    "inputSchema": { "type": "object", "properties": {} }
                }
            ]
        });
        let tools = parse_tools_list(&server, &payload);
        assert_eq!(tools.len(), 2);
        assert!(tools[0].read_only_hint);
        assert!(!tools[0].destructive_hint);
        assert_eq!(tools[0].exposed_name, "mcp__github__list_issues");

        assert!(!tools[1].read_only_hint);
        assert!(tools[1].destructive_hint);
    }

    #[test]
    fn parses_both_json_and_sse_http_bodies() {
        let direct = r#"{"jsonrpc":"2.0","id":2,"result":{"tools":[]}}"#;
        assert!(parse_jsonrpc_http_body(direct).is_some());

        let sse = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"ok\":true}}\n\n";
        let val = parse_jsonrpc_http_body(sse).unwrap();
        assert_eq!(val["result"]["ok"], true);
    }
}
