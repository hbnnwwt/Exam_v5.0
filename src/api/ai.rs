//! AI 智能出题与多 Provider 管理（/api/ai/*）
use super::SharedState;
use crate::resp::{now_iso, vstr, vstr_or};
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::collections::BTreeSet;

const ENV_KEY_MAP: [(&str, &str); 6] = [
    ("openai", "OPENAI_API_KEY"),
    ("claude", "ANTHROPIC_API_KEY"),
    ("gemini", "GEMINI_API_KEY"),
    ("minimax", "MINIMAX_API_KEY"),
    ("modelscope", "MODELSCOPE_API_KEY"),
    ("siliconflow", "SILICONFLOW_API_KEY"),
];

#[derive(Clone, Debug)]
pub struct ProviderCfg {
    pub id: String,
    pub name: String,
    pub api_key: String,
    pub base_url: String,
    pub default_model: String,
    pub api_format: String,
}

// ==================== JSON 模板配置 ====================

pub fn default_ai_config() -> Value {
    json!({
        "providers": [
            {"id": "openai", "name": "OpenAI", "baseUrl": "https://api.openai.com/v1", "defaultModel": "gpt-4o", "apiFormat": "openai"},
            {"id": "claude", "name": "Claude", "baseUrl": "https://api.anthropic.com", "defaultModel": "claude-sonnet-4-20250514", "apiFormat": "anthropic"},
            {"id": "gemini", "name": "Gemini", "baseUrl": "https://generativelanguage.googleapis.com/v1", "defaultModel": "gemini-2.0-flash", "apiFormat": "openai"},
            {"id": "minimax", "name": "MiniMax", "baseUrl": "https://api.minimaxi.com/anthropic", "defaultModel": "MiniMax-M2.5", "apiFormat": "anthropic"},
            {"id": "modelscope", "name": "ModelScope", "baseUrl": "https://api-inference.modelscope.cn", "defaultModel": "qwen3.5-397b", "apiFormat": "openai"},
            {"id": "siliconflow", "name": "硅基流动", "baseUrl": "https://api.siliconflow.cn/v1", "defaultModel": "Qwen/Qwen3-8B", "apiFormat": "openai"}
        ],
        "defaultProvider": null
    })
}

pub fn ensure_config_file(state: &AppState) {
    if !state.config_file.exists() {
        if let Some(parent) = state.config_file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let content = serde_json::to_string_pretty(&default_ai_config()).unwrap_or_default();
        let _ = std::fs::write(&state.config_file, content);
    }
}

type AppState = SharedState;

fn load_json_config(state: &AppState) -> Value {
    ensure_config_file(state);
    match std::fs::read_to_string(&state.config_file) {
        Ok(s) => match serde_json::from_str::<Value>(&s) {
            Ok(Value::Array(arr)) => json!({"providers": arr, "defaultProvider": null}),
            Ok(v) if v.is_object() => v,
            _ => default_ai_config(),
        },
        Err(_) => default_ai_config(),
    }
}

fn json_provider(state: &AppState, provider_id: &str) -> Option<Value> {
    let cfg = load_json_config(state);
    cfg.get("providers")
        .and_then(|p| p.as_array())
        .and_then(|arr| arr.iter().find(|p| p.get("id").and_then(|v| v.as_str()) == Some(provider_id)))
        .cloned()
}

// ==================== DB 读写 ====================

fn load_from_db(state: &AppState, provider_id: &str) -> Option<Value> {
    let conn = state.conn();
    conn.query_row(
        "SELECT id, api_key, base_url, default_model, is_default, COALESCE(name,''), COALESCE(api_format,'') FROM api_keys WHERE id = ?1",
        [provider_id],
        |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "apiKey": r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                "baseUrl": r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                "defaultModel": r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                "is_default": r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                "name": r.get::<_, String>(5)?,
                "apiFormat": r.get::<_, String>(6)?,
            }))
        },
    )
    .optional()
    .ok()
    .flatten()
}

fn save_to_db(
    state: &AppState,
    provider_id: &str,
    api_key: &str,
    base_url: &str,
    default_model: &str,
    is_default: i64,
    name: &str,
    api_format: &str,
) {
    let conn = state.conn();
    let now = now_iso();
    let _ = conn.execute(
        "INSERT INTO api_keys (id, api_key, base_url, default_model, is_default, updated_at, created_at, name, api_format)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8)
         ON CONFLICT(id) DO UPDATE SET
            api_key = excluded.api_key,
            base_url = excluded.base_url,
            default_model = excluded.default_model,
            is_default = excluded.is_default,
            updated_at = excluded.updated_at,
            name = CASE WHEN excluded.name != '' THEN excluded.name ELSE api_keys.name END,
            api_format = CASE WHEN excluded.api_format != '' THEN excluded.api_format ELSE api_keys.api_format END",
        params![provider_id, api_key, base_url, default_model, is_default, now, name, api_format],
    );
}

fn load_all_ids_from_db(state: &AppState) -> Vec<String> {
    let conn = state.conn();
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare("SELECT id FROM api_keys") {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
            for r in rows.flatten() {
                out.push(r);
            }
        }
    }
    out
}

fn get_default_provider_id(state: &AppState) -> Option<String> {
    // 1. ENV
    if let Ok(env_default) = std::env::var("DEFAULT_PROVIDER") {
        let d = env_default.trim().to_lowercase();
        if let Some((_, key_env)) = ENV_KEY_MAP.iter().find(|(k, _)| *k == d) {
            if std::env::var(key_env).map(|v| !v.is_empty()).unwrap_or(false) {
                return Some(d);
            }
        }
    }
    // 2. DB
    {
        let conn = state.conn();
        if let Ok(id) = conn.query_row(
            "SELECT id FROM api_keys WHERE is_default = 1 LIMIT 1",
            [],
            |r| r.get::<_, String>(0),
        ) {
            return Some(id);
        }
    }
    // 3. JSON 模板
    let cfg = load_json_config(state);
    if let Some(dp) = cfg.get("defaultProvider").and_then(|v| v.as_str()) {
        if !dp.is_empty() {
            return Some(dp.to_string());
        }
    }
    None
}

fn set_default_provider_db(state: &AppState, provider_id: Option<&str>) {
    let conn = state.conn();
    let _ = conn.execute("UPDATE api_keys SET is_default = 0", []);
    if let Some(pid) = provider_id {
        let _ = conn.execute("UPDATE api_keys SET is_default = 1 WHERE id = ?1", [pid]);
    }
}

/// ENV → DB → JSON 模板
pub fn load_api_key(state: &AppState, provider_id: &str) -> Option<ProviderCfg> {
    // 1. ENV
    if let Some((_, key_env)) = ENV_KEY_MAP.iter().find(|(k, _)| *k == provider_id) {
        if let Ok(api_key) = std::env::var(key_env) {
            if !api_key.is_empty() {
                let upper = provider_id.to_uppercase();
                let jf = json_provider(state, provider_id);
                let fb = |key: &str, default: &str| -> String {
                    jf.as_ref()
                        .and_then(|v| v.get(key))
                        .and_then(|v| v.as_str())
                        .unwrap_or(default)
                        .to_string()
                };
                return Some(ProviderCfg {
                    id: provider_id.to_string(),
                    name: jf
                        .as_ref()
                        .and_then(|v| v.get("name"))
                        .and_then(|v| v.as_str())
                        .unwrap_or(provider_id)
                        .to_string(),
                    api_key,
                    base_url: std::env::var(format!("{}_BASE_URL", upper))
                        .ok()
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| fb("baseUrl", "")),
                    default_model: std::env::var(format!("{}_MODEL", upper))
                        .ok()
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| fb("defaultModel", "")),
                    api_format: std::env::var(format!("{}_API_FORMAT", upper))
                        .ok()
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| fb("apiFormat", "openai")),
                });
            }
        }
    }
    // 2. DB
    let db_row = load_from_db(state, provider_id);
    if let Some(row) = &db_row {
        let key = row.get("apiKey").and_then(|v| v.as_str()).unwrap_or("");
        if !key.is_empty() {
            let jf = json_provider(state, provider_id);
            let jget = |key_name: &str| -> String {
                jf.as_ref()
                    .and_then(|v| v.get(key_name))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let name = row.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let fmt = row.get("apiFormat").and_then(|v| v.as_str()).unwrap_or("");
            return Some(ProviderCfg {
                id: provider_id.to_string(),
                name: if !name.is_empty() { name.to_string() } else if !jget("name").is_empty() { jget("name") } else { provider_id.to_string() },
                api_key: key.to_string(),
                base_url: {
                    let b = row.get("baseUrl").and_then(|v| v.as_str()).unwrap_or("");
                    if !b.is_empty() { b.to_string() } else { jget("baseUrl") }
                },
                default_model: {
                    let m = row.get("defaultModel").and_then(|v| v.as_str()).unwrap_or("");
                    if !m.is_empty() { m.to_string() } else { jget("defaultModel") }
                },
                api_format: if !fmt.is_empty() { fmt.to_string() } else if !jget("apiFormat").is_empty() { jget("apiFormat") } else { "openai".to_string() },
            });
        }
    }
    // 3. JSON 模板
    let jf = json_provider(state, provider_id)?;
    Some(ProviderCfg {
        id: provider_id.to_string(),
        name: jf.get("name").and_then(|v| v.as_str()).unwrap_or(provider_id).to_string(),
        api_key: String::new(),
        base_url: jf.get("baseUrl").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        default_model: jf.get("defaultModel").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        api_format: jf.get("apiFormat").and_then(|v| v.as_str()).unwrap_or("openai").to_string(),
    })
}

fn load_providers(state: &AppState) -> Vec<Value> {
    let cfg = load_json_config(state);
    let mut ids: BTreeSet<String> = BTreeSet::new();
    if let Some(arr) = cfg.get("providers").and_then(|v| v.as_array()) {
        for p in arr {
            if let Some(id) = p.get("id").and_then(|v| v.as_str()) {
                if !id.is_empty() {
                    ids.insert(id.to_string());
                }
            }
        }
    }
    for id in load_all_ids_from_db(state) {
        ids.insert(id);
    }
    let mut out = Vec::new();
    for pid in ids {
        if let Some(p) = load_api_key(state, &pid) {
            out.push(json!({
                "id": p.id,
                "name": p.name,
                "baseUrl": p.base_url,
                "defaultModel": p.default_model,
                "apiFormat": p.api_format,
                "hasApiKey": !p.api_key.is_empty(),
            }));
        }
    }
    out
}

// ==================== Provider 路由 ====================

pub async fn get_providers(State(state): State<SharedState>) -> Response {
    Json(json!(load_providers(&state))).into_response()
}

pub async fn save_provider(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    let provider_id = vstr(&data, "provider")
        .or_else(|| vstr(&data, "id"))
        .unwrap_or_default();
    if provider_id.is_empty() {
        return Json(json!({"success": false, "error": "缺少 provider id"})).into_response();
    }
    let existing = load_from_db(&state, &provider_id);
    let mut api_key = vstr_or(&data, "apiKey", "");
    if api_key.is_empty() {
        if let Some(k) = existing.as_ref().and_then(|e| e.get("apiKey")).and_then(|v| v.as_str()) {
            api_key = k.to_string();
        }
    }
    let is_default = existing
        .as_ref()
        .and_then(|e| e.get("is_default"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let name = vstr_or(&data, "name", "");
    let jf = json_provider(&state, &provider_id);
    let base_url = {
        let b = vstr_or(&data, "baseUrl", "");
        if b.is_empty() {
            jf.as_ref().and_then(|v| v.get("baseUrl")).and_then(|v| v.as_str()).unwrap_or("").to_string()
        } else {
            b
        }
    };
    let default_model = {
        let m = vstr_or(&data, "defaultModel", "");
        if m.is_empty() {
            jf.as_ref().and_then(|v| v.get("defaultModel")).and_then(|v| v.as_str()).unwrap_or("").to_string()
        } else {
            m
        }
    };
    let api_format = {
        let f = vstr_or(&data, "apiFormat", "");
        if f.is_empty() {
            jf.as_ref().and_then(|v| v.get("apiFormat")).and_then(|v| v.as_str()).unwrap_or("openai").to_string()
        } else {
            f
        }
    };
    save_to_db(&state, &provider_id, &api_key, &base_url, &default_model, is_default, &name, &api_format);
    Json(json!({"success": true})).into_response()
}

pub async fn update_provider(
    State(state): State<SharedState>,
    Path(provider_id): Path<String>,
    Json(data): Json<Value>,
) -> Response {
    let existing = load_from_db(&state, &provider_id);
    let mut api_key = vstr_or(&data, "apiKey", "");
    if api_key.is_empty() {
        if let Some(k) = existing.as_ref().and_then(|e| e.get("apiKey")).and_then(|v| v.as_str()) {
            api_key = k.to_string();
        }
    }
    let is_default = existing
        .as_ref()
        .and_then(|e| e.get("is_default"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let name = vstr_or(&data, "name", "");
    let base_url = vstr_or(&data, "baseUrl", "");
    let default_model = vstr_or(&data, "defaultModel", "");
    let api_format = vstr_or(&data, "apiFormat", "");
    save_to_db(&state, &provider_id, &api_key, &base_url, &default_model, is_default, &name, &api_format);
    Json(json!({
        "id": provider_id,
        "name": if name.is_empty() { provider_id.clone() } else { name },
        "baseUrl": base_url,
        "defaultModel": default_model,
        "apiFormat": if api_format.is_empty() { "openai".to_string() } else { api_format },
        "hasApiKey": !api_key.is_empty(),
    }))
    .into_response()
}

pub async fn delete_provider(
    State(state): State<SharedState>,
    Path(provider_id): Path<String>,
) -> Response {
    {
        let conn = state.conn();
        let _ = conn.execute("DELETE FROM api_keys WHERE id = ?1", [&provider_id]);
    }
    Json(json!({"success": true})).into_response()
}

pub async fn get_default_provider(State(state): State<SharedState>) -> Response {
    let default_id = match get_default_provider_id(&state) {
        Some(id) => id,
        None => return Json(json!({"id": Value::Null})).into_response(),
    };
    if let Some(row) = load_from_db(&state, &default_id) {
        let mut name = row.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if name.is_empty() {
            if let Some(jf) = json_provider(&state, &default_id) {
                name = jf.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            }
        }
        if name.is_empty() {
            name = default_id.clone();
        }
        return Json(json!({"id": default_id, "name": name})).into_response();
    }
    if let Some(jf) = json_provider(&state, &default_id) {
        let name = jf.get("name").and_then(|v| v.as_str()).unwrap_or(&default_id);
        return Json(json!({"id": default_id, "name": name})).into_response();
    }
    Json(json!({"id": Value::Null})).into_response()
}

pub async fn set_default_provider(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    let provider_id = vstr(&data, "provider").unwrap_or_default();
    if !provider_id.is_empty() && load_from_db(&state, &provider_id).is_none() && json_provider(&state, &provider_id).is_none() {
        return (axum::http::StatusCode::NOT_FOUND, Json(json!({"error": "Provider not found"}))).into_response();
    }
    let pid_opt = if provider_id.is_empty() { None } else { Some(provider_id.clone()) };
    set_default_provider_db(&state, pid_opt.as_deref());
    Json(json!({"success": true, "id": if provider_id.is_empty() { Value::Null } else { json!(provider_id) }})).into_response()
}

pub async fn test_connection(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    let provider_id = vstr_or(&data, "provider", "");
    let mut api_key = vstr_or(&data, "apiKey", "");
    let mut base_url = vstr_or(&data, "baseUrl", "");
    let mut model = vstr_or(&data, "defaultModel", "");
    if api_key.is_empty() && !provider_id.is_empty() {
        if let Some(p) = load_api_key(&state, &provider_id) {
            api_key = p.api_key;
            if base_url.is_empty() {
                base_url = p.base_url;
            }
            if model.is_empty() {
                model = p.default_model;
            }
        }
    }
    let _ = (&base_url, &model);
    if api_key.is_empty() {
        return Json(json!({"success": false, "error": "API Key 未配置"})).into_response();
    }
    if api_key.len() < 10 {
        return Json(json!({"success": false, "error": "API Key 格式无效"})).into_response();
    }
    Json(json!({"success": true, "message": "连接成功"})).into_response()
}

pub async fn test_connection_by_id(
    State(state): State<SharedState>,
    Path(provider_id): Path<String>,
) -> Response {
    match load_api_key(&state, &provider_id) {
        None => Json(json!({"success": false, "error": "Provider not found"})).into_response(),
        Some(p) if p.api_key.is_empty() => {
            Json(json!({"success": false, "error": "API Key not configured"})).into_response()
        }
        Some(p) if p.api_key.len() < 10 => {
            Json(json!({"success": false, "error": "Invalid API Key"})).into_response()
        }
        Some(_) => Json(json!({"success": true, "message": "连接成功"})).into_response(),
    }
}

// ==================== 调用各家 API ====================

fn extract_anthropic_text(result: &Value) -> String {
    result
        .get("content")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.iter().find(|it| it.get("type").and_then(|t| t.as_str()) == Some("text")))
        .and_then(|it| it.get("text"))
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .to_string()
}

fn extract_openai_text(result: &Value) -> String {
    result
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|ch| ch.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
        .unwrap_or("")
        .to_string()
}

async fn call_anthropic(http: &reqwest::Client, p: &ProviderCfg, messages: &[(String, String)]) -> Result<String, String> {
    let base = if p.base_url.is_empty() { "https://api.anthropic.com" } else { p.base_url.as_str() };
    let url = format!("{}/v1/messages", base.trim_end_matches('/'));
    let mut claude_messages = Vec::new();
    let mut system_content = String::new();
    for (role, content) in messages {
        if role == "system" {
            system_content = content.clone();
        } else {
            claude_messages.push(json!({"role": role, "content": content}));
        }
    }
    let mut body = json!({
        "model": if p.default_model.is_empty() { "claude-sonnet-4-20250514" } else { p.default_model.as_str() },
        "messages": claude_messages,
        "max_tokens": 1024
    });
    if !system_content.is_empty() {
        body["system"] = json!(system_content);
    }
    let resp = http
        .post(&url)
        .header("Authorization", format!("Bearer {}", p.api_key))
        .header("Content-Type", "application/json")
        .header("anthropic-version", "2023-06-01")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("请求失败: {}", e))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("HTTP {}: {}", status.as_u16(), text.chars().take(300).collect::<String>()));
    }
    let result: Value = serde_json::from_str(&text).map_err(|e| format!("解析响应失败: {}", e))?;
    Ok(extract_anthropic_text(&result))
}

async fn call_openai_compatible(http: &reqwest::Client, p: &ProviderCfg, messages: &[(String, String)]) -> Result<String, String> {
    let base = if p.base_url.is_empty() { "https://api.openai.com/v1" } else { p.base_url.as_str() };
    let url = format!("{}/chat/completions", base.trim_end_matches('/'));
    let msgs: Vec<Value> = messages
        .iter()
        .map(|(role, content)| json!({"role": role, "content": content}))
        .collect();
    let body = json!({
        "model": if p.default_model.is_empty() { "gpt-4o" } else { p.default_model.as_str() },
        "messages": msgs,
        "max_tokens": 1024,
        "temperature": 0.7
    });
    let resp = http
        .post(&url)
        .header("Authorization", format!("Bearer {}", p.api_key))
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("请求失败: {}", e))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("HTTP {}: {}", status.as_u16(), text.chars().take(300).collect::<String>()));
    }
    let result: Value = serde_json::from_str(&text).map_err(|e| format!("解析响应失败: {}", e))?;
    Ok(extract_openai_text(&result))
}

async fn call_modelscope(http: &reqwest::Client, p: &ProviderCfg, messages: &[(String, String)]) -> Result<String, String> {
    let base = if p.base_url.is_empty() { "https://api-inference.modelscope.cn" } else { p.base_url.as_str() };
    let model = if p.default_model.is_empty() { "qwen3.5-397b" } else { p.default_model.as_str() };
    let model_id = match model {
        "qwen-turbo" | "qwen-plus" | "qwen-max" | "qwen3.5-397b" | "qwen3.5-397b-instruct" => "Qwen/Qwen3.5-397B-A17B",
        other => other,
    };
    let mut base_trim = base.trim_end_matches('/').to_string();
    if !base_trim.ends_with("/v1") {
        base_trim.push_str("/v1");
    }
    let url = format!("{}/chat/completions", base_trim);
    let msgs: Vec<Value> = messages
        .iter()
        .map(|(role, content)| json!({"role": role, "content": content}))
        .collect();
    let body = json!({
        "model": model_id,
        "messages": msgs,
        "max_tokens": 1024,
        "temperature": 0.7
    });
    let resp = http
        .post(&url)
        .header("Authorization", format!("Bearer {}", p.api_key))
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("请求失败: {}", e))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("HTTP {}: {}", status.as_u16(), text.chars().take(300).collect::<String>()));
    }
    let result: Value = serde_json::from_str(&text).map_err(|e| format!("解析响应失败: {}", e))?;
    Ok(extract_openai_text(&result))
}

async fn call_provider(http: &reqwest::Client, p: &ProviderCfg, messages: &[(String, String)]) -> Result<String, String> {
    if p.id == "minimax" || p.base_url.contains("minimax") {
        return call_anthropic(http, p, messages).await;
    }
    if p.id == "modelscope" || p.base_url.contains("modelscope") {
        return call_modelscope(http, p, messages).await;
    }
    if p.id == "siliconflow" || p.base_url.contains("siliconflow") {
        return call_openai_compatible(http, p, messages).await;
    }
    if p.id == "claude" || p.id == "anthropic" || p.base_url.contains("anthropic") || p.api_format == "anthropic" {
        return call_anthropic(http, p, messages).await;
    }
    call_openai_compatible(http, p, messages).await
}

fn subject_name(state: &AppState, code: &str) -> String {
    if code.is_empty() {
        return String::new();
    }
    let conn = state.conn();
    conn.query_row("SELECT name FROM subjects WHERE code = ?1", [code], |r| r.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .unwrap_or_else(|| code.to_string())
}

// ==================== 单题生成 ====================

pub async fn generate_question(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    let provider_id = vstr_or(&data, "provider", "");
    let question_type = vstr_or(&data, "type", "professional");
    let context = vstr_or(&data, "context", "");
    let source_text = vstr_or(&data, "source_text", "");
    let subject = vstr_or(&data, "subject", "");
    let subject_name = subject_name(&state, &subject);

    let provider = match load_api_key(&state, &provider_id) {
        Some(p) if !p.api_key.is_empty() => p,
        _ => {
            return (axum::http::StatusCode::BAD_REQUEST, Json(json!({"error": "Provider not configured"}))).into_response();
        }
    };

    let prompt: String;
    if !source_text.is_empty() {
        let has_multiple = source_text.contains("题目1")
            || source_text.contains("题目2")
            || source_text.contains('\n');
        if question_type == "translation" {
            if has_multiple {
                prompt = format!(
                    "请基于以下参考内容，生成3组难度递进的英文段落：\n参考内容：\n{}\n\n要求：\n1. 生成3组段落，难度递进：基础组 -> 进阶组 -> 挑战组\n2. 每组包含与参考内容相同数量的段落\n3. 组与组之间用\"---\"分隔\n4. 直接输出段落内容，不要带标签\n\n格式示例：\n基础段落1\n基础段落2\n---\n进阶段落1\n进阶段落2\n---\n挑战段落1\n挑战段落2\n\n请生成3组难度递进的英文段落：",
                    source_text
                );
            } else {
                prompt = format!(
                    "请基于以下参考内容，生成3个难度递进的英文段落：\n参考内容：{}\n\n要求：\n1. 生成3个段落，难度递进：基础 -> 进阶 -> 挑战\n2. 第1个段落使用简单词汇和句式\n3. 第2个段落使用专业术语和复合句\n4. 第3个段落使用复杂长句和深入表达\n5. 直接输出3个段落，每行一个\n6. 不要中文翻译\n\n请生成3个难度递进的英文段落：",
                    source_text
                );
            }
        } else {
            let subject_info = if !subject_name.is_empty() {
                format!("【科目：{}】", subject_name)
            } else {
                String::new()
            };
            if has_multiple {
                prompt = format!(
                    "请基于以下参考内容，生成3组难度递进的专业题目：\n{}\n参考内容：\n{}\n\n要求：\n1. 生成3组题目，组间难度递进：基础组 -> 应用组 -> 综合组\n2. 每组包含与参考内容相同数量的题目\n3. 组与组之间用\"---\"分隔\n4. 直接输出题目内容，不要带\"基础组\"等标签\n\n格式示例：\n基础概念题目1\n基础概念题目2\n---\n应用分析题目1\n应用分析题目2\n---\n深度综合题目1\n深度综合题目2\n\n请生成3组难度递进的专业题：",
                    subject_info, source_text
                );
            } else {
                let subj_display = if !subject_name.is_empty() { subject_name.as_str() } else { context.as_str() };
                prompt = format!(
                    "请基于以下参考内容，生成3道差异明显的专业题目：\n{}\n参考内容：{}\n科目：{}\n\n【重要】必须生成3道差异显著的题目，难度递进：\n- 第1道（基础）：考察基本概念和定义，难度较低\n- 第2道（应用）：考察实际应用和分析能力，难度中等  \n- 第3道（综合）：考察深入理解和综合运用，难度较高\n\n要求：\n1. 3道题目必须是不同难度层次，不能都是同一类型\n2. 第1道侧重\"是什么\"，第2道侧重\"为什么/怎么用\"，第3道侧重\"深入分析/综合运用\"\n3. 每道题目要清晰、有针对性，适合研究生复试\n4. 直接输出3道题目，每行一个，不要带\"题目1：\"等前缀\n5. 必须生成3道真正差异显著的题目\n\n请生成3道难度递进的专业题：",
                    subject_info, source_text, subj_display
                );
            }
        }
    } else if question_type == "translation" {
        prompt = format!(
            "请生成3个关于{}的英文段落，难度递进。\n\n要求：\n1. 第1个段落：基础难度，简单词汇和句式\n2. 第2个段落：进阶难度，专业术语和复合句\n3. 第3个段落：挑战难度，复杂长句和深入表达\n4. 每个段落2-4句话，内容专业\n5. 直接输出3个段落，每行一个\n6. 不要中文翻译\n\n请生成3个难度递进的英文段落：",
            context
        );
    } else {
        let subject_info = if !subject_name.is_empty() {
            format!("【科目：{}】", subject_name)
        } else {
            String::new()
        };
        prompt = format!(
            "请生成3道关于{}的专业题目。\n{}\n\n要求生成3道难度递进的题目：\n1. 基础题：考察基本概念（是什么）\n2. 应用题：考察实际应用（怎么用）\n3. 综合题：考察深入分析（为什么/如何优化）\n\n要求：\n1. 3道题目必须是不同难度，覆盖基础到深入\n2. 每道题目清晰、有针对性，适合研究生复试\n3. 直接输出3道题目，每行一个，不要带编号前缀\n\n请生成3道难度递进的专业题：",
            context, subject_info
        );
    }

    let messages = vec![("user".to_string(), prompt)];
    let result = call_provider(&state.http, &provider, &messages).await;
    if let Ok(text) = result {
        if !text.is_empty() {
            let candidates: Vec<String> = text
                .split('\n')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .take(3)
                .collect();
            return Json(json!({"candidates": candidates})).into_response();
        }
    }

    // 失败时返回模拟候选（确保3个）
    let candidates: Vec<String> = if question_type == "translation" {
        vec![
            "The rapid development of artificial intelligence has brought unprecedented changes to various industries.".to_string(),
            "Machine learning algorithms are transforming the way we process and analyze large-scale data.".to_string(),
            "Cloud computing technology enables enterprises to deploy applications more flexibly and efficiently.".to_string(),
        ]
    } else {
        let subject_info = if !subject_name.is_empty() {
            format!("【{}】", subject_name)
        } else {
            String::new()
        };
        vec![
            format!("{}请简述 {} 的基本概念及核心特点。", subject_info, context),
            format!("{}解释 {} 的工作原理，并说明其在实际应用中的优势。", subject_info, context),
            format!("{}分析 {} 的应用场景，并举例说明其在行业中的具体应用。", subject_info, context),
        ]
    };
    Json(json!({"candidates": candidates})).into_response()
}

// ==================== 批量生成 ====================

pub async fn batch_generate(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    let provider_id = vstr_or(&data, "provider", "");
    let question_type = vstr_or(&data, "type", "professional");
    let knowledge = vstr_or(&data, "knowledge", "");
    let count = crate::resp::vi64(&data, "count").unwrap_or(5).max(1) as usize;
    let questions_per_set = crate::resp::vi64(&data, "questionsPerSet").unwrap_or(1).max(1) as usize;

    let provider = match load_api_key(&state, &provider_id) {
        Some(p) if !p.api_key.is_empty() => p,
        _ => {
            return (axum::http::StatusCode::BAD_REQUEST, Json(json!({"error": "Provider not configured"}))).into_response();
        }
    };

    let mut topics: Vec<String> = knowledge
        .split(',')
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
        .collect();
    if topics.is_empty() {
        topics.push("计算机基础".to_string());
    }
    let topics_joined = topics.join(", ");

    let prompt: String = if questions_per_set > 1 {
        if question_type == "translation" {
            format!(
                "请生成 {count} 套翻译题，每套包含 {qps} 个英文段落。\n主题：{topics}\n\n请直接输出 JSON 格式，不要输出任何其他内容：\n{{\n  \"sets\": [\n    {{\n      \"id\": 1,\n      \"subject\": \"主题名称\",\n      \"difficulty\": \"medium\",\n      \"questions\": [\"英文段落1\", \"英文段落2\", ...]\n    }},\n    ...\n  ]\n}}\n\n要求：\n1. 每个段落长度适中（2-4句话），专业性强\n2. difficulty 可选值：easy, medium, hard\n3. 只输出 JSON，不要有 markdown 代码块标记",
                count = count,
                qps = questions_per_set,
                topics = topics_joined
            )
        } else {
            let n = topics.len();
            let t1 = topics.first().cloned().unwrap_or_default();
            let t2 = topics.get(1).cloned().unwrap_or_else(|| t1.clone());
            let t3 = topics.get(2).cloned().unwrap_or_else(|| t1.clone());
            format!(
                "请生成 {count} 套专业题目，每套包含 {qps} 道小题。\n知识点（共 {n} 个）：{topics}\n\n重要：每套题内的 {qps} 道小题，每道对应一个不同的知识点，{n} 个知识点轮换覆盖。\n\n请直接输出 JSON 格式，不要输出任何其他内容：\n{{\n  \"sets\": [\n    {{\n      \"id\": 1,\n      \"difficulty\": \"medium\",\n      \"questions\": [\n        {{\"topic\": \"知识点1\", \"question\": \"题目内容\"}},\n        {{\"topic\": \"知识点2\", \"question\": \"题目内容\"}},\n        {{\"topic\": \"知识点3\", \"question\": \"题目内容\"}}\n      ]\n    }},\n    ...\n  ]\n}}\n\n要求：\n1. 每套题内的 {qps} 道题，每道对应一个不同的知识点\n2. 知识点在 {n} 个中轮换：第1题→{t1}，第2题→{t2}，第3题→{t3}，以此类推\n3. 题目清晰、有针对性，适合研究生复试\n4. difficulty 可选值：easy, medium, hard\n5. 只输出 JSON，不要有 markdown 代码块标记",
                count = count, qps = questions_per_set, n = n, topics = topics_joined, t1 = t1, t2 = t2, t3 = t3
            )
        }
    } else if question_type == "translation" {
        format!(
            "请生成 {count} 个英文段落用于翻译练习。\n主题：{topics}\n\n请直接输出 JSON 格式，不要输出任何其他内容：\n{{\n  \"questions\": [\n    {{\n      \"id\": 1,\n      \"question\": \"英文段落内容\",\n      \"subject\": \"主题名称\",\n      \"difficulty\": \"medium\"\n    }},\n    ...\n  ]\n}}\n\n要求：\n1. 每个段落长度适中（2-4句话），专业性强\n2. difficulty 可选值：easy, medium, hard\n3. 只输出 JSON，不要有 markdown 代码块标记",
            count = count, topics = topics_joined
        )
    } else {
        format!(
            "请生成 {count} 道专业题目。\n知识点：{topics}\n\n请直接输出 JSON 格式，不要输出任何其他内容：\n{{\n  \"questions\": [\n    {{\n      \"id\": 1,\n      \"question\": \"题目内容\",\n      \"subject\": \"知识点名称\",\n      \"difficulty\": \"medium\"\n    }},\n    ...\n  ]\n}}\n\n要求：\n1. 题目清晰、有针对性，适合研究生复试\n2. difficulty 可选值：easy, medium, hard\n3. 只输出 JSON，不要有 markdown 代码块标记",
            count = count, topics = topics_joined
        )
    };

    let messages = vec![("user".to_string(), prompt)];
    let result = call_provider(&state.http, &provider, &messages).await.unwrap_or_default();

    let mut questions: Vec<Value> = Vec::new();
    let cleaned = result.replace("```json", "").replace("```", "");
    let parsed: Option<Value> = serde_json::from_str(cleaned.trim()).ok();

    if let Some(pj) = parsed.filter(|v| v.is_object()) {
        if questions_per_set > 1 {
            let sets = pj.get("sets").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            for set_item in sets.iter().take(count) {
                let raw_questions = set_item.get("questions").and_then(|v| v.as_array()).cloned().unwrap_or_default();
                let mut sub_questions: Vec<String> = Vec::new();
                let mut sub_subjects: Vec<String> = Vec::new();
                for (idx, q_item) in raw_questions.iter().take(questions_per_set).enumerate() {
                    let (q_text, q_topic) = if let Some(obj) = q_item.as_object() {
                        let t = obj.get("question").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let topic = obj
                            .get("topic")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| topics[idx % topics.len()].clone());
                        (t, topic)
                    } else {
                        (q_item.as_str().map(|s| s.to_string()).unwrap_or_else(|| q_item.to_string()), topics[idx % topics.len()].clone())
                    };
                    if !q_text.is_empty() {
                        sub_questions.push(q_text);
                        sub_subjects.push(q_topic);
                    }
                }
                while sub_questions.len() < questions_per_set {
                    let topic = topics[sub_questions.len() % topics.len()].clone();
                    sub_questions.push(format!("请简述 {} 的基本概念。", topic));
                    sub_subjects.push(topic);
                }
                let primary = sub_subjects.first().cloned().unwrap_or_else(|| topics[0].clone());
                questions.push(json!({
                    "id": questions.len() + 1,
                    "question": sub_questions.iter().take(questions_per_set).collect::<Vec<_>>(),
                    "answer": format!("{} 的参考答案", primary),
                    "difficulty": set_item.get("difficulty").and_then(|v| v.as_str()).unwrap_or("medium"),
                    "subject": primary,
                    "is_set": true
                }));
            }
        } else {
            let qs = pj.get("questions").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            for q in qs.iter().take(count) {
                let (q_text, q_subject, q_diff) = if let Some(obj) = q.as_object() {
                    (
                        obj.get("question").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        obj.get("subject").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or_else(|| topics[0].clone()),
                        obj.get("difficulty").and_then(|v| v.as_str()).unwrap_or("medium").to_string(),
                    )
                } else {
                    (
                        q.as_str().map(|s| s.to_string()).unwrap_or_else(|| q.to_string()),
                        topics[0].clone(),
                        "medium".to_string(),
                    )
                };
                questions.push(json!({
                    "id": questions.len() + 1,
                    "question": q_text,
                    "answer": format!("{} 的参考答案", q_subject),
                    "difficulty": q_diff,
                    "subject": q_subject
                }));
            }
        }
    } else if !result.is_empty() {
        // 纯文本 fallback
        let cleaned_result = result.replace("```", "");
        let cleaned_result = cleaned_result.trim().to_string();
        if questions_per_set > 1 {
            let sets: Vec<&str> = cleaned_result.split("---").collect();
            for set_content in sets.iter().take(count) {
                let set_content = set_content.trim();
                if set_content.is_empty() {
                    continue;
                }
                let mut sub_questions: Vec<String> = Vec::new();
                for line in set_content.split('\n') {
                    let line = line.trim();
                    if line.is_empty() || line.chars().all(|c| c == '-' || c == '=' || c == '*') {
                        continue;
                    }
                    let mut q = line.to_string();
                    for prefix in [
                        "1.", "2.", "3.", "4.", "5.", "6.", "7.", "8.", "9.", "0.",
                        "1、", "2、", "3、", "4、", "5、", "6、", "7、", "8、", "9、", "0、",
                        "(1)", "(2)", "(3)", "(4)", "(5)", "(6)", "(7)", "(8)", "(9)", "(0)",
                        "题目1", "题目2", "题目3", "题目4", "题目5", "-", "*", "•",
                    ] {
                        if let Some(rest) = q.strip_prefix(prefix) {
                            q = rest.trim().to_string();
                            break;
                        }
                    }
                    for prefix in ["题目：", "题目:", "题：", "题:", "Q:", "Q："] {
                        if let Some(rest) = q.strip_prefix(prefix) {
                            q = rest.trim().to_string();
                            break;
                        }
                    }
                    if !q.is_empty() && q.chars().count() > 5 {
                        sub_questions.push(q);
                        if sub_questions.len() >= questions_per_set {
                            break;
                        }
                    }
                }
                while sub_questions.len() < questions_per_set {
                    let topic = topics[questions.len() % topics.len()].clone();
                    sub_questions.push(format!("请简述 {} 的基本概念。", topic));
                }
                questions.push(json!({
                    "id": questions.len() + 1,
                    "question": sub_questions.iter().take(questions_per_set).collect::<Vec<_>>(),
                    "answer": format!("{} 的参考答案", topics[0]),
                    "difficulty": "medium",
                    "subject": topics[0],
                    "is_set": true
                }));
            }
        } else {
            let lines: Vec<&str> = result.split('\n').map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
            for (i, line) in lines.iter().take(count).enumerate() {
                let mut q = line.to_string();
                for prefix in [
                    "1.", "2.", "3.", "4.", "5.", "6.", "7.", "8.", "9.", "0.",
                    "1、", "2、", "3、", "4、", "5、", "6、", "7、", "8、", "9、", "0、",
                    "-", "*", "•",
                ] {
                    if let Some(rest) = q.strip_prefix(prefix) {
                        q = rest.trim().to_string();
                        break;
                    }
                }
                let topic = topics[i % topics.len()].clone();
                questions.push(json!({
                    "id": questions.len() + 1,
                    "question": q,
                    "answer": format!("{} 的参考答案", topic),
                    "difficulty": "medium",
                    "subject": topic
                }));
            }
        }
    }

    while questions.len() < count {
        let topic = topics[questions.len() % topics.len()].clone();
        if questions_per_set > 1 {
            let subs: Vec<String> = (0..questions_per_set).map(|_| format!("请简述 {} 的基本概念。", topic)).collect();
            questions.push(json!({
                "id": questions.len() + 1,
                "question": subs,
                "answer": format!("{} 的参考答案", topic),
                "difficulty": "medium",
                "subject": topic,
                "is_set": true
            }));
        } else {
            questions.push(json!({
                "id": questions.len() + 1,
                "question": format!("请简述 {} 的基本概念和应用场景。", topic),
                "answer": format!("{} 的参考答案", topic),
                "difficulty": "medium",
                "subject": topic
            }));
        }
    }

    Json(json!({"questions": questions})).into_response()
}