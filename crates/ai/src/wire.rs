//! HTTP requests and replies for the two formats: Anthropic Messages and OpenAI Chat
//! Completions. Nothing here sends anything; the host posts the [`HttpRequest`] and hands the
//! status and body back.

use serde_json::{Map, Value, json};

use crate::provider::{Provider, Wire};
use crate::tools::ToolDef;

/// The Anthropic API version this code was written against.
pub const ANTHROPIC_VERSION: &str = "2026-10-21";
/// Room for the answer. Non-streaming requests stay well inside HTTP timeouts at this size.
pub const MAX_TOKENS: u32 = 16000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

/// A request for the host to send. Headers may carry the API key: never log them.
#[derive(Clone, Debug, PartialEq)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

/// One message of the conversation, in neither format.
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    User(String),
    /// The model's turn. `raw` keeps Claude's content blocks exactly as they came back
    /// (thinking blocks must be passed back unchanged).
    Assistant {
        text: String,
        calls: Vec<ToolCall>,
        raw: Option<Value>,
    },
    Results(Vec<ToolResult>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub args: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolResult {
    pub id: String,
    pub name: String,
    pub content: String,
    pub error: bool,
}

/// What the model answered.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Reply {
    pub text: String,
    pub calls: Vec<ToolCall>,
    pub raw: Option<Value>,
    /// The service declined to answer (safety classifiers).
    pub refused: bool,
    /// The answer was cut at the length limit.
    pub truncated: bool,
}

/// Claude models that take `output_config.effort` and server-side fallbacks.
fn claude_current(model: &str) -> bool {
    ["claude-opus-5", "claude-sonnet-5-5", "claude-fable-5", "claude-mythos-5", "claude-haiku-5"].iter().any(|p| model.starts_with(p))
}

fn claude_fallbacks(model: &str) -> bool {
    ["claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-5", "claude-fable-5-1", "claude-fable-5-2"].contains(&model)
}

fn anthropic_headers(key: &str) -> Vec<(String, String)> {
    vec![
        ("content-type".into(), "application/json".into()),
        ("x-api-key".into(), key.to_string()),
        ("anthropic-version".into(), ANTHROPIC_VERSION.into()),
    ]
}

fn openai_headers(key: &str) -> Vec<(String, String)> {
    let mut h = vec![("content-type".to_string(), "application/json".to_string())];
    if !key.trim().is_empty() {
        h.push(("authorization".into(), format!("Bearer {}", key.trim())));
    }
    h
}

/// The request asking for the next answer.
pub fn chat_request(p: &Provider, key: &str, system: &str, tools: &[ToolDef], msgs: &[Msg]) -> HttpRequest {
    match p.wire {
        Wire::Anthropic => {
            let model = p.model.trim();
            let mut body = Map::new();
            body.insert("model".into(), json!(model));
            body.insert("max_tokens".into(), json!(MAX_TOKENS));
            body.insert("system".into(), json!(system));
            body.insert(
                "tools".into(),
                Value::Array(tools.iter().map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.schema})).collect()),
            );
            body.insert("messages".into(), Value::Array(anthropic_messages(msgs)));
            let mut headers = anthropic_headers(key);
            if claude_current(model) {
                body.insert("output_config".into(), json!({"effort": "medium"}));
            }
            if claude_fallbacks(model) {
                body.insert("fallbacks".into(), json!("default"));
                headers.push(("anthropic-beta".into(), "server-side-fallback-2026-07-01".into()));
            }
            HttpRequest { method: Method::Post, url: format!("{}/v1/messages", p.base()), headers, body: Some(Value::Object(body).to_string()) }
        }
        Wire::OpenAi => {
            let mut messages = vec![json!({"role": "system", "content": system})];
            messages.extend(openai_messages(msgs));
            let tools: Vec<Value> = tools
                .iter()
                .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.schema}}))
                .collect();
            let body = json!({"model": p.model.trim(), "messages": messages, "tools": tools});
            HttpRequest {
                method: Method::Post,
                url: format!("{}/chat/completions", p.base()),
                headers: openai_headers(key),
                body: Some(body.to_string()),
            }
        }
    }
}

/// The request listing the models a service offers.
pub fn models_request(p: &Provider, key: &str) -> HttpRequest {
    match p.wire {
        Wire::Anthropic => {
            HttpRequest { method: Method::Get, url: format!("{}/v1/models?limit=100", p.base()), headers: anthropic_headers(key), body: None }
        }
        Wire::OpenAi => HttpRequest { method: Method::Get, url: format!("{}/models", p.base()), headers: openai_headers(key), body: None },
    }
}

/// Model ids from a model list (both formats put them under `data[].id`; Ollama's native
/// list uses `models[].name`).
pub fn parse_models(status: u16, body: &str) -> Result<Vec<String>, String> {
    if !(200..300).contains(&status) {
        return Err(http_error(status, body));
    }
    let v: Value = serde_json::from_str(body).map_err(|_| "Máy chủ trả về danh sách không đọc được.".to_string())?;
    let list = v.get("data").or_else(|| v.get("models")).and_then(Value::as_array).cloned().unwrap_or_default();
    let mut ids: Vec<String> = list
        .iter()
        .filter_map(|m| m.get("id").or_else(|| m.get("name")).and_then(Value::as_str))
        .map(|s| s.trim_start_matches("models/").to_string())
        .filter(|s| !s.is_empty())
        .take(500)
        .collect();
    ids.sort();
    ids.dedup();
    if ids.is_empty() {
        return Err("Dịch vụ không có mô hình nào (với Ollama/LM Studio: hãy tải hoặc nạp một mô hình trước).".into());
    }
    Ok(ids)
}

fn anthropic_messages(msgs: &[Msg]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for m in msgs {
        let (role, content) = match m {
            Msg::User(t) => ("user", json!([{"type": "text", "text": t}])),
            Msg::Assistant { raw: Some(raw), .. } if raw.is_array() => ("assistant", raw.clone()),
            Msg::Assistant { text, calls, .. } => {
                let mut blocks = Vec::new();
                if !text.is_empty() {
                    blocks.push(json!({"type": "text", "text": text}));
                }
                for c in calls {
                    let input = if c.args.is_object() { c.args.clone() } else { json!({}) };
                    blocks.push(json!({"type": "tool_use", "id": c.id, "name": c.name, "input": input}));
                }
                if blocks.is_empty() {
                    blocks.push(json!({"type": "text", "text": "…"}));
                }
                ("assistant", Value::Array(blocks))
            }
            Msg::Results(rs) => (
                "user",
                Value::Array(
                    rs.iter().map(|r| json!({"type": "tool_result", "tool_use_id": r.id, "content": r.content, "is_error": r.error})).collect(),
                ),
            ),
        };
        // Two user turns in a row (tool results, then the next question) go in one message.
        if let Some(last) = out.last_mut()
            && last.get("role").and_then(Value::as_str) == Some(role)
            && role == "user"
            && let (Some(prev), Some(new)) = (last.get_mut("content").and_then(Value::as_array_mut), content.as_array())
        {
            prev.extend(new.iter().cloned());
            continue;
        }
        out.push(json!({"role": role, "content": content}));
    }
    out
}

fn openai_messages(msgs: &[Msg]) -> Vec<Value> {
    let mut out = Vec::new();
    for m in msgs {
        match m {
            Msg::User(t) => out.push(json!({"role": "user", "content": t})),
            Msg::Assistant { text, calls, .. } => {
                let mut a = json!({"role": "assistant", "content": text});
                if !calls.is_empty()
                    && let Some(o) = a.as_object_mut()
                {
                    let tc: Vec<Value> = calls
                        .iter()
                        .map(|c| json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": c.args.to_string()}}))
                        .collect();
                    o.insert("tool_calls".into(), Value::Array(tc));
                }
                out.push(a);
            }
            Msg::Results(rs) => {
                for r in rs {
                    out.push(json!({"role": "tool", "tool_call_id": r.id, "name": r.name, "content": r.content}));
                }
            }
        }
    }
    out
}

/// A failed HTTP status in the engineer's words, with the service's own message when it has one.
pub fn http_error(status: u16, body: &str) -> String {
    let detail = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| {
            let e = v.get("error")?;
            e.get("message").and_then(Value::as_str).map(str::to_string).or_else(|| e.as_str().map(str::to_string))
        })
        .unwrap_or_else(|| body.chars().take(300).collect());
    let detail: String = detail.chars().take(400).collect();
    let what = match status {
        401 | 403 => "Khóa API không đúng, hết hạn hoặc không có quyền.",
        402 => "Tài khoản hết tiền hoặc hết hạn mức.",
        404 => "Không tìm thấy mô hình hoặc địa chỉ. Kiểm tra tên mô hình và địa chỉ máy chủ.",
        408 | 504 => "Máy chủ AI trả lời quá lâu.",
        413 => "Câu hỏi quá dài so với mô hình này.",
        429 => "Đã vượt giới hạn số lần hỏi (gói miễn phí thường giới hạn theo phút và theo ngày). Đợi một lúc rồi hỏi lại.",
        500..=599 => "Máy chủ AI đang lỗi hoặc quá tải. Thử lại sau ít phút.",
        _ => "Máy chủ AI từ chối yêu cầu.",
    };
    if detail.trim().is_empty() { format!("{what} (mã {status})") } else { format!("{what} (mã {status}: {})", detail.trim()) }
}

/// Read a chat answer.
pub fn parse_chat(wire: Wire, status: u16, body: &str, tool_names: &[&str]) -> Result<Reply, String> {
    if !(200..300).contains(&status) {
        return Err(http_error(status, body));
    }
    let v: Value = serde_json::from_str(body).map_err(|_| "Máy chủ AI trả về nội dung không đọc được.".to_string())?;
    if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
        let m = e.get("message").and_then(Value::as_str).or_else(|| e.as_str()).unwrap_or("lỗi không rõ");
        return Err(format!("Máy chủ AI báo lỗi: {}", m.chars().take(400).collect::<String>()));
    }
    match wire {
        Wire::Anthropic => Ok(parse_anthropic(&v)),
        Wire::OpenAi => parse_openai(&v, tool_names),
    }
}

fn parse_anthropic(v: &Value) -> Reply {
    let blocks = v.get("content").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut r = Reply::default();
    let mut texts = Vec::new();
    for b in &blocks {
        match b.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(t) = b.get("text").and_then(Value::as_str) {
                    texts.push(t.to_string());
                }
            }
            Some("tool_use") => r.calls.push(ToolCall {
                id: b.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                name: b.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                args: b.get("input").cloned().unwrap_or_else(|| json!({})),
            }),
            _ => {}
        }
    }
    r.text = texts.join("\n").trim().to_string();
    let stop = v.get("stop_reason").and_then(Value::as_str).unwrap_or("");
    r.refused = stop == "refusal";
    r.truncated = stop == "max_tokens";
    r.raw = Some(Value::Array(blocks));
    r
}

fn parse_openai(v: &Value, tool_names: &[&str]) -> Result<Reply, String> {
    let choice = v.get("choices").and_then(Value::as_array).and_then(|c| c.first()).ok_or("Máy chủ AI không trả lời câu nào.")?;
    let msg = choice.get("message").cloned().unwrap_or_else(|| json!({}));
    let mut r = Reply { text: msg.get("content").and_then(Value::as_str).unwrap_or("").trim().to_string(), ..Reply::default() };
    for (i, c) in msg.get("tool_calls").and_then(Value::as_array).into_iter().flatten().enumerate().take(16) {
        let f = c.get("function").cloned().unwrap_or_else(|| json!({}));
        let name = f.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        let args = match f.get("arguments") {
            Some(Value::String(s)) if s.trim().is_empty() => json!({}),
            Some(Value::String(s)) => serde_json::from_str(s).unwrap_or_else(|_| Value::String(s.chars().take(2000).collect())),
            Some(o @ Value::Object(_)) => o.clone(),
            _ => json!({}),
        };
        let id = c.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()).map_or_else(|| format!("call_{i}"), str::to_string);
        r.calls.push(ToolCall { id, name, args });
    }
    let finish = choice.get("finish_reason").and_then(Value::as_str).unwrap_or("");
    r.truncated = finish == "length";
    r.refused = finish == "content_filter";
    if r.calls.is_empty()
        && let Some(call) = call_in_text(&r.text, tool_names)
    {
        // Small local models sometimes write the call as JSON instead of using the tool field.
        r.text.clear();
        r.calls.push(call);
    }
    Ok(r)
}

/// A tool call written as JSON text (`{"name": "mcndh", "arguments": {...}}`, possibly in a
/// code fence) by a model that does not use the tool-call field.
pub fn call_in_text(text: &str, tool_names: &[&str]) -> Option<ToolCall> {
    let t = text.trim();
    let t = t.strip_prefix("```json").or_else(|| t.strip_prefix("```")).unwrap_or(t);
    let t = t.strip_suffix("```").unwrap_or(t).trim();
    if !t.starts_with('{') || t.len() > 20_000 {
        return None;
    }
    let v: Value = serde_json::from_str(t).ok()?;
    let name = v.get("name").and_then(Value::as_str)?;
    if !tool_names.contains(&name) {
        return None;
    }
    let args = v.get("arguments").or_else(|| v.get("parameters")).cloned().unwrap_or_else(|| json!({}));
    let args = match args {
        Value::String(s) => serde_json::from_str(&s).unwrap_or_else(|_| json!({})),
        a => a,
    };
    Some(ToolCall { id: "call_text_0".into(), name: name.to_string(), args })
}
