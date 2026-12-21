//! 考试配置/统计接口（/exam-api/stats/overview、/exam-api/exam-steps、/exam-api/health 等）
use super::SharedState;
use crate::resp::{bad_request, now_iso, ok, ok_msg, server_error};
use axum::extract::{Path, State};
use axum::response::Response;
use axum::Json;
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::HashMap;

pub async fn health() -> Response {
    ok_msg(json!({"status": "ok", "system": "exam-system-rust"}), Some("服务运行正常"))
}

pub async fn info(State(state): State<SharedState>) -> Response {
    let conn = state.conn();
    let students: i64 = conn.query_row("SELECT COUNT(*) FROM students", [], |r| r.get(0)).unwrap_or(0);
    let records: i64 = conn.query_row("SELECT COUNT(*) FROM exam_records", [], |r| r.get(0)).unwrap_or(0);
    let tq: i64 = conn.query_row("SELECT COUNT(*) FROM translation_questions", [], |r| r.get(0)).unwrap_or(0);
    let pq: i64 = conn.query_row("SELECT COUNT(*) FROM professional_questions", [], |r| r.get(0)).unwrap_or(0);
    ok(json!({
        "name": "研究生复试系统 (Rust 版)",
        "version": env!("CARGO_PKG_VERSION"),
        "database": {"students": students, "exam_records": records, "translation_questions": tq, "professional_questions": pq},
        "timestamp": now_iso()
    }))
}

pub async fn stats_overview(State(state): State<SharedState>) -> Response {
    let conn = state.conn();
    let res: Result<Value, rusqlite::Error> = (|| {
        let total_students: i64 = conn.query_row("SELECT COUNT(*) FROM students", [], |r| r.get(0))?;
        let total_exams: i64 = conn.query_row("SELECT COUNT(*) FROM exam_records", [], |r| r.get(0))?;
        let completed: i64 = conn.query_row("SELECT COUNT(*) FROM exam_records WHERE exam_status = 'completed'", [], |r| r.get(0))?;
        let in_progress: i64 = conn.query_row("SELECT COUNT(*) FROM exam_records WHERE exam_status = 'in_progress'", [], |r| r.get(0))?;
        let ready: i64 = conn.query_row("SELECT COUNT(*) FROM exam_records WHERE exam_status = 'ready'", [], |r| r.get(0))?;
        let professional: i64 = conn.query_row("SELECT COUNT(*) FROM professional_questions", [], |r| r.get(0))?;
        let translation: i64 = conn.query_row("SELECT COUNT(*) FROM translation_questions", [], |r| r.get(0))?;
        Ok(json!({
            "students": {"total": total_students},
            "exams": {"total": total_exams, "completed": completed, "inProgress": in_progress, "ready": ready},
            "questions": {
                "professional": {"total": professional},
                "translation": {"total": translation}
            }
        }))
    })();
    match res {
        Ok(v) => ok_msg(v, Some("获取系统概览统计成功")),
        Err(e) => server_error(format!("获取系统统计失败: {}", e)),
    }
}

pub async fn statistics_questions(
    State(state): State<SharedState>,
    axum::extract::Query(q): axum::extract::Query<HashMap<String, String>>,
) -> Response {
    let qtype = q.get("type").cloned().unwrap_or_else(|| "all".into());
    let conn = state.conn();
    let res: Result<Value, rusqlite::Error> = (|| {
        if qtype == "professional" {
            let mut stmt = conn.prepare(
                "SELECT COALESCE(subject,''), COUNT(*),
                        COUNT(CASE WHEN difficulty = 'easy' THEN 1 END),
                        COUNT(CASE WHEN difficulty = 'medium' THEN 1 END),
                        COUNT(CASE WHEN difficulty = 'hard' THEN 1 END)
                 FROM professional_questions GROUP BY subject",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(json!({
                    "subject": r.get::<_, String>(0)?,
                    "total": r.get::<_, i64>(1)?,
                    "difficulty": {
                        "easy": r.get::<_, i64>(2)?,
                        "medium": r.get::<_, i64>(3)?,
                        "hard": r.get::<_, i64>(4)?
                    }
                }))
            })?;
            let list: Vec<Value> = rows.flatten().collect();
            Ok(json!(list))
        } else if qtype == "translation" {
            let total: i64 = conn.query_row("SELECT COUNT(*) FROM translation_questions", [], |r| r.get(0))?;
            Ok(json!({"total": total, "type": "translation"}))
        } else {
            let p: i64 = conn.query_row("SELECT COUNT(*) FROM professional_questions", [], |r| r.get(0))?;
            let t: i64 = conn.query_row("SELECT COUNT(*) FROM translation_questions", [], |r| r.get(0))?;
            Ok(json!({"professional": p, "translation": t, "total": p + t}))
        }
    })();
    match res {
        Ok(v) => ok_msg(v, Some(&format!("获取{}题目统计成功", qtype))),
        Err(e) => server_error(format!("获取题目统计失败: {}", e)),
    }
}

pub async fn get_exam_steps(State(state): State<SharedState>) -> Response {
    let conn = state.conn();
    let res: Result<Vec<Value>, rusqlite::Error> = (|| {
        let mut stmt = conn.prepare(
            "SELECT step_number, title, description, duration, step_type, is_active FROM exam_steps WHERE is_active = 1 ORDER BY step_number",
        )?;
        let rows = stmt.query_map([], |r| {
            let n: i64 = r.get(0)?;
            let stype: String = r.get(4)?;
            Ok(json!({
                "id": n,
                "step_number": n,
                "title": r.get::<_, String>(1)?,
                "description": r.get::<_, String>(2)?,
                "duration": r.get::<_, i64>(3)?,
                "step_type": stype,
                "type": stype,
                "is_active": r.get::<_, Option<i64>>(5)?.unwrap_or(1)
            }))
        })?;
        rows.collect()
    })();
    match res {
        Ok(list) => {
            let msg = format!("获取了 {} 个考试步骤", list.len());
            ok_msg(json!(list), Some(&msg))
        }
        Err(e) => server_error(format!("获取考试步骤失败: {}", e)),
    }
}

pub async fn update_exam_step(
    State(state): State<SharedState>,
    Path(step_number): Path<i64>,
    Json(data): Json<Value>,
) -> Response {
    if !data.is_object() {
        return bad_request("请求数据不能为空");
    }
    let conn = state.conn();
    let mut sets: Vec<String> = Vec::new();
    let mut vals: Vec<rusqlite::types::Value> = Vec::new();
    for (field, is_int) in [
        ("title", false),
        ("description", false),
        ("duration", true),
        ("step_type", false),
        ("is_active", true),
    ] {
        if data.get(field).is_some() {
            sets.push(format!("{} = ?", field));
            if is_int {
                if field == "is_active" {
                    let b = crate::resp::vbool(&data, field).unwrap_or(true);
                    vals.push(rusqlite::types::Value::Integer(if b { 1 } else { 0 }));
                } else {
                    vals.push(rusqlite::types::Value::Integer(
                        crate::resp::vi64(&data, field).unwrap_or(0),
                    ));
                }
            } else {
                vals.push(rusqlite::types::Value::Text(
                    crate::resp::vstr(&data, field).unwrap_or_default(),
                ));
            }
        }
    }
    if sets.is_empty() {
        return bad_request("没有提供要更新的字段");
    }
    sets.push("updated_at = ?".into());
    vals.push(rusqlite::types::Value::Text(now_iso()));
    vals.push(rusqlite::types::Value::Integer(step_number));
    let sql = format!("UPDATE exam_steps SET {} WHERE step_number = ?", sets.join(", "));
    let p: Vec<&dyn rusqlite::ToSql> = vals.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
    match conn.execute(&sql, p.as_slice()) {
        Ok(0) => crate::resp::fail(axum::http::StatusCode::NOT_FOUND, "考试步骤不存在"),
        Ok(_) => ok_msg(Value::Null, Some(&format!("考试步骤 {} 更新成功", step_number))),
        Err(e) => server_error(format!("更新考试步骤失败: {}", e)),
    }
}

pub async fn get_settings(State(state): State<SharedState>) -> Response {
    let conn = state.conn();
    let res: Result<HashMap<String, String>, rusqlite::Error> = (|| {
        let mut stmt = conn.prepare("SELECT attribute, value FROM settings")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
            ))
        })?;
        Ok(rows.flatten().collect())
    })();
    match res {
        Ok(map) => ok(serde_json::to_value(map).unwrap_or(json!({}))),
        Err(e) => server_error(format!("获取设置失败: {}", e)),
    }
}

pub async fn update_settings(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    let obj = match data.as_object() {
        Some(o) => o,
        None => return bad_request("请求数据不能为空"),
    };
    let conn = state.conn();
    let now = now_iso();
    for (k, v) in obj {
        let val = match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let _ = conn.execute(
            "INSERT INTO settings (attribute, value, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)
             ON CONFLICT(attribute) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![k, val, now],
        );
    }
    ok_msg(Value::Null, Some("设置更新成功"))
}