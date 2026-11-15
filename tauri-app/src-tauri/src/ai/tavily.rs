//! Tavily web search, used as DeepSeek's `web_search` tool.
//! Request and response shapes follow https://docs.tavily.com/documentation/api-reference/endpoint/search.

use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};

const ENDPOINT: &str = "https://api.tavily.com/search";
const MAX_RESULTS: u32 = 5;

#[derive(Serialize)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub content: String,
}

/// Runs a basic-depth search. Errors are readable and never include the API key.
pub async fn search(client: &reqwest::Client, api_key: &str, query: &str) -> Result<Vec<SearchResult>, String> {
    let body = json!({
        "query": query,
        "search_depth": "basic",
        "max_results": MAX_RESULTS,
    });

    let response = client
        .post(ENDPOINT)
        .bearer_auth(api_key)
        .header("Content-Type", "application/json")
        .timeout(Duration::from_secs(20))
        .body(body.to_string())
        .send()
        .await
        .map_err(|err| format!("Could not reach Tavily: {}", err.without_url()))?;

    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|err| format!("Could not read the Tavily response: {}", err.without_url()))?;
    if !status.is_success() {
        return Err(format!("Tavily search error ({status}): {}", error_detail(&text)));
    }

    let value: Value = serde_json::from_str(&text).map_err(|_| "Tavily sent an unreadable response.".to_string())?;
    let results = value["results"]
        .as_array()
        .map(|results| {
            results
                .iter()
                .map(|result| SearchResult {
                    title: result["title"].as_str().unwrap_or_default().to_owned(),
                    url: result["url"].as_str().unwrap_or_default().to_owned(),
                    content: result["content"].as_str().unwrap_or_default().to_owned(),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(results)
}

/// Tavily errors carry `detail.error`, or a `detail` array of `{ msg }` for validation errors.
fn error_detail(body: &str) -> String {
    let value: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let detail = &value["detail"];
    detail["error"]
        .as_str()
        .or_else(|| detail[0]["msg"].as_str())
        .or_else(|| detail.as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| "no details".into())
}
