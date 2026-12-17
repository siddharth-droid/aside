//! Shared tool registry unifying Tavily web search and opt-in MCP server tools across
//! OpenAI-compatible, DeepSeek, Anthropic Claude, and Google Gemini providers.

use serde_json::{Value, json};
use tauri::AppHandle;

use super::{env_key, tavily};
use crate::mcp::{self, McpToolSpec};

pub const MAX_TOOL_ROUNDS: usize = 4;

pub struct ToolRunner {
    app: AppHandle,
    tavily_key: Option<String>,
    mcp_tools: Vec<McpToolSpec>,
}

impl ToolRunner {
    pub async fn prepare(app: AppHandle, allow_web_search: bool) -> Self {
        let tavily_key = if allow_web_search {
            crate::credentials::read_tavily_key().or_else(|| env_key("TAVILY_API_KEY"))
        } else {
            None
        };
        let mcp_tools = mcp::list_enabled_tools(&app).await;
        Self {
            app,
            tavily_key,
            mcp_tools,
        }
    }

    pub fn has_web_search(&self) -> bool {
        self.tavily_key.is_some()
    }

    pub fn has_mcp_tools(&self) -> bool {
        !self.mcp_tools.is_empty()
    }

    pub fn has_any(&self) -> bool {
        self.tavily_key.is_some() || !self.mcp_tools.is_empty()
    }

    pub fn prompt_hint(&self) -> String {
        if self.mcp_tools.is_empty() {
            return String::new();
        }
        let mut names = Vec::new();
        for t in &self.mcp_tools {
            names.push(format!("{} ({})", t.exposed_name, t.server_name));
        }
        format!(
            "\n- You also have access to user-connected MCP tools: {}. Use them only when the user's question needs information or an action from those connected services.",
            names.join(", ")
        )
    }

    /// OpenAI / DeepSeek / OpenRouter / Ollama / LM Studio function-calling format.
    pub fn openai_tools(&self) -> Vec<Value> {
        let mut out = Vec::new();
        if self.tavily_key.is_some() {
            out.push(json!({
                "type": "function",
                "function": {
                    "name": "web_search",
                    "description": "Search the web for current information.",
                    "parameters": {
                        "type": "object",
                        "properties": {
                            "query": { "type": "string", "description": "The search query." }
                        },
                        "required": ["query"],
                    },
                },
            }));
        }
        for t in &self.mcp_tools {
            out.push(json!({
                "type": "function",
                "function": {
                    "name": t.exposed_name,
                    "description": if t.description.is_empty() {
                        format!("Run {} on {}.", t.tool_name, t.server_name)
                    } else {
                        t.description.clone()
                    },
                    "parameters": t.input_schema,
                },
            }));
        }
        out
    }

    /// Anthropic Claude Messages API `tools` format.
    pub fn anthropic_tools(&self) -> Vec<Value> {
        let mut out = Vec::new();
        if self.tavily_key.is_some() {
            out.push(json!({
                "name": "web_search",
                "description": "Search the web for current information.",
                "input_schema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "The search query." }
                    },
                    "required": ["query"],
                },
            }));
        }
        for t in &self.mcp_tools {
            out.push(json!({
                "name": t.exposed_name,
                "description": if t.description.is_empty() {
                    format!("Run {} on {}.", t.tool_name, t.server_name)
                } else {
                    t.description.clone()
                },
                "input_schema": t.input_schema,
            }));
        }
        out
    }

    /// Google Gemini GenerateContent `functionDeclarations` format (with schemas sanitized for Gemini).
    pub fn gemini_function_declarations(&self) -> Vec<Value> {
        let mut out = Vec::new();
        if self.tavily_key.is_some() {
            out.push(json!({
                "name": "web_search",
                "description": "Search the web for current information.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "The search query." }
                    },
                    "required": ["query"],
                },
            }));
        }
        for t in &self.mcp_tools {
            let mut decl = json!({
                "name": t.exposed_name,
                "description": if t.description.is_empty() {
                    format!("Run {} on {}.", t.tool_name, t.server_name)
                } else {
                    t.description.clone()
                },
            });
            let params = sanitize_gemini_schema(&t.input_schema);
            if params.as_object().is_some_and(|m| !m.is_empty()) {
                decl["parameters"] = params;
            }
            out.push(decl);
        }
        out
    }

    /// Executes either `web_search` or a registered MCP tool (pausing for inline user approval if required).
    pub async fn execute(
        &self,
        client: &reqwest::Client,
        name: &str,
        arguments_json: &str,
        on_status: &(dyn Fn(&str) + Send + Sync),
    ) -> String {
        if name == "web_search" {
            let Some(key) = self.tavily_key.as_deref() else {
                return "Web search is not configured.".into();
            };
            let query = serde_json::from_str::<Value>(arguments_json)
                .ok()
                .and_then(|args| args["query"].as_str().map(str::to_owned))
                .filter(|q| !q.trim().is_empty());
            let Some(query) = query else {
                return "Search failed: the tool call had no query.".into();
            };
            on_status(&format!("Searching for \"{query}\""));
            return match tavily::search(client, key, &query).await {
                Ok(results) => serde_json::to_string(&results).unwrap_or_default(),
                Err(err) => format!("Search failed: {err}"),
            };
        }

        if let Some(spec) = self.mcp_tools.iter().find(|t| t.exposed_name == name) {
            return mcp::call_tool(&self.app, spec, arguments_json, on_status).await;
        }

        format!("Unknown tool: {name}")
    }
}

/// Strips JSON Schema fields that Gemini's GenerateContent API rejects (such as `$schema`,
/// `additionalProperties`, `$defs`, `default`, `title`, and non-standard validation keywords).
fn sanitize_gemini_schema(schema: &Value) -> Value {
    let Some(obj) = schema.as_object() else {
        return json!({ "type": "object", "properties": {} });
    };
    let mut out = serde_json::Map::new();
    if let Some(ty) = obj.get("type") {
        match ty {
            Value::String(s) => {
                out.insert("type".into(), Value::String(s.clone()));
            }
            Value::Array(arr) => {
                if let Some(first) = arr.iter().filter_map(Value::as_str).find(|s| *s != "null") {
                    out.insert("type".into(), Value::String(first.to_string()));
                    if arr.iter().any(|v| v.as_str() == Some("null")) {
                        out.insert("nullable".into(), Value::Bool(true));
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(desc) = obj.get("description").and_then(Value::as_str) {
        out.insert("description".into(), Value::String(desc.to_string()));
    }
    if let Some(enum_vals) = obj.get("enum").and_then(Value::as_array) {
        let strings: Vec<Value> = enum_vals
            .iter()
            .filter_map(|v| v.as_str().map(|s| Value::String(s.to_string())))
            .collect();
        if !strings.is_empty() {
            out.insert("enum".into(), Value::Array(strings));
        }
    }
    if let Some(props) = obj.get("properties").and_then(Value::as_object) {
        let mut clean_props = serde_json::Map::new();
        for (k, v) in props {
            clean_props.insert(k.clone(), sanitize_gemini_schema(v));
        }
        out.insert("properties".into(), Value::Object(clean_props));
    }
    if let Some(items) = obj.get("items") {
        out.insert("items".into(), sanitize_gemini_schema(items));
    }
    if let Some(req) = obj.get("required").and_then(Value::as_array) {
        let keys: Vec<Value> = req
            .iter()
            .filter_map(|v| v.as_str().map(|s| Value::String(s.to_string())))
            .collect();
        if !keys.is_empty() {
            out.insert("required".into(), Value::Array(keys));
        }
    }
    if !out.contains_key("type") && out.contains_key("properties") {
        out.insert("type".into(), Value::String("object".into()));
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::sanitize_gemini_schema;
    use serde_json::json;

    #[test]
    fn strips_unsupported_json_schema_keywords_for_gemini() {
        let raw = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "path": { "type": ["string", "null"], "description": "File path", "default": "." },
                "tags": { "type": "array", "items": { "type": "string", "minLength": 1 } }
            },
            "required": ["path"]
        });
        let clean = sanitize_gemini_schema(&raw);
        assert!(clean.get("$schema").is_none());
        assert!(clean.get("additionalProperties").is_none());
        assert_eq!(clean["properties"]["path"]["type"], "string");
        assert_eq!(clean["properties"]["path"]["nullable"], true);
        assert!(clean["properties"]["path"].get("default").is_none());
        assert_eq!(clean["properties"]["tags"]["items"]["type"], "string");
        assert!(clean["properties"]["tags"]["items"].get("minLength").is_none());
        assert_eq!(clean["required"], json!(["path"]));
    }
}
