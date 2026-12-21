//! 统一响应封装（对齐原 Flask format_response）

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

/// 类似 Python datetime.now().isoformat()
pub fn now_iso() -> String {
    chrono::Local::now()
        .format("%Y-%m-%dT%H:%M:%S%.6f")
        .to_string()
}

pub fn ok(data: Value) -> Response {
    ok_msg(data, None)
}

pub fn ok_msg(data: Value, message: Option<&str>) -> Response {
    let mut obj = json!({ "success": true, "timestamp": now_iso() });
    if !data.is_null() {
        obj["data"] = data;
    }
    if let Some(m) = message {
        if !m.is_empty() {
            obj["message"] = json!(m);
        }
    }
    Json(obj).into_response()
}

pub fn fail(status: StatusCode, msg: impl Into<String>) -> Response {
    let body = json!({
        "success": false,
        "timestamp": now_iso(),
        "error": msg.into(),
    });
    (status, Json(body)).into_response()
}

pub fn bad_request(msg: impl Into<String>) -> Response {
    fail(StatusCode::BAD_REQUEST, msg)
}

pub fn not_found(msg: impl Into<String>) -> Response {
    fail(StatusCode::NOT_FOUND, msg)
}

pub fn server_error(msg: impl Into<String>) -> Response {
    fail(StatusCode::INTERNAL_SERVER_ERROR, msg)
}

/// 原 Flask 代码中不少接口直接返回不带 success 包裹的 JSON（如 AI 配置接口）
#[allow(dead_code)]
pub fn raw_json(status: StatusCode, value: Value) -> Response {
    (status, Json(value)).into_response()
}

/// 从 Value 中读取可选字符串字段
pub fn vstr(v: &Value, key: &str) -> Option<String> {
    match v.get(key) {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::Bool(b)) => Some(b.to_string()),
        _ => None,
    }
}

pub fn vstr_or(v: &Value, key: &str, default: &str) -> String {
    vstr(v, key).unwrap_or_else(|| default.to_string())
}

pub fn vbool(v: &Value, key: &str) -> Option<bool> {
    match v.get(key) {
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::Number(n)) => Some(n.as_i64().unwrap_or(0) != 0),
        Some(Value::String(s)) => Some(s == "true" || s == "1"),
        _ => None,
    }
}

pub fn vi64(v: &Value, key: &str) -> Option<i64> {
    match v.get(key) {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// 解析 Python 侧 isoformat 时间，兼容 "YYYY-MM-DD HH:MM:SS" 与带 T 的形式
pub fn parse_dt(s: &str) -> Option<chrono::NaiveDateTime> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S%.f") {
        return Some(dt);
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S%.f") {
        return Some(dt);
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S") {
        return Some(dt);
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S") {
        return Some(dt);
    }
    None
}