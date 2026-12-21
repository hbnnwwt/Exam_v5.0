//! 题库编辑 / 系统设置接口（/api/*）
use super::exam_questions::parse_question_data;
use super::SharedState;
use crate::resp::{
    bad_request, not_found, now_iso, ok_msg, server_error, vi64, vstr, vstr_or,
};
use axum::extract::{Path, Query, State};
use axum::response::Response;
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashMap;

fn pagination(total: i64, page: i64, limit: i64) -> Value {
    let total_pages = if limit > 0 { (total + limit - 1) / limit } else { 0 };
    let offset = (page - 1) * limit;
    json!({
        "total": total, "page": page, "limit": limit,
        "totalPages": total_pages, "offset": offset,
        "hasNext": page < total_pages, "hasPrev": page > 1
    })
}

pub async fn health(State(state): State<SharedState>) -> Response {
    let conn = state.conn();
    let _ = conn.query_row("SELECT 1", [], |r| r.get::<_, i64>(0));
    ok_msg(
        json!({
            "status": "healthy", "database": "connected",
            "timestamp": now_iso(), "system": "editor_system", "version": env!("CARGO_PKG_VERSION")
        }),
        Some("题库编辑系统运行正常"),
    )
}

// ==================== 页头设置 ====================

pub async fn get_header_settings(State(state): State<SharedState>) -> Response {
    let conn = state.conn();
    let mut settings = serde_json::Map::new();
    settings.insert("title".into(), json!(""));
    settings.insert("instituteLogo".into(), json!("/backend-assets/logos/logo_institute.png"));
    settings.insert("collegeLogo".into(), json!("/backend-assets/logos/logo_college.png"));
    settings.insert("footerCopyright".into(), json!(""));
    if let Ok(mut stmt) = conn.prepare("SELECT attribute, value FROM settings") {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
            ))
        }) {
            for (attr, value) in rows.flatten() {
                match attr.as_str() {
                    "header_title" => {
                        settings.insert("title".into(), json!(value));
                    }
                    "institute_logo_path" => {
                        let v = if !value.is_empty() && !value.starts_with('/') {
                            format!("/{}", value)
                        } else {
                            value
                        };
                        settings.insert("instituteLogo".into(), json!(v));
                    }
                    "college_logo_path" => {
                        let v = if !value.is_empty() && !value.starts_with('/') {
                            format!("/{}", value)
                        } else {
                            value
                        };
                        settings.insert("collegeLogo".into(), json!(v));
                    }
                    "footer_copyright" => {
                        settings.insert("footerCopyright".into(), json!(value));
                    }
                    other => {
                        settings.insert(other.to_string(), json!(value));
                    }
                }
            }
        }
    }
    ok_msg(Value::Object(settings), Some("获取页头设置成功"))
}

pub async fn update_header_settings(
    State(state): State<SharedState>,
    Json(data): Json<Value>,
) -> Response {
    let obj = match data.as_object() {
        Some(o) if !o.is_empty() => o,
        _ => return bad_request("请求数据不能为空"),
    };
    let mapping = [
        ("title", "header_title"),
        ("instituteLogo", "institute_logo_path"),
        ("collegeLogo", "college_logo_path"),
        ("footerCopyright", "footer_copyright"),
    ];
    let allowed_prefixes = ["/backend-assets/", "/assets/", "/uploads/", "http://", "https://"];
    let conn = state.conn();
    let now = now_iso();
    for (api_key, value) in obj {
        let mut value = match value {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        };
        if (api_key == "instituteLogo" || api_key == "collegeLogo") && !value.is_empty() {
            if !value.starts_with('/') && !value.starts_with("http") {
                value = format!("/{}", value);
            }
            if !allowed_prefixes.iter().any(|p| value.starts_with(p)) {
                return bad_request(format!("无效的Logo URL格式: {}", api_key));
            }
        }
        let db_attr = mapping
            .iter()
            .find(|(k, _)| k == api_key)
            .map(|(_, v)| *v)
            .unwrap_or(api_key.as_str());
        let _ = conn.execute(
            "INSERT INTO settings (attribute, value, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)
             ON CONFLICT(attribute) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![db_attr, value, now],
        );
    }
    ok_msg(Value::Null, Some("页头设置更新成功"))
}

// ==================== 科目管理 ====================

pub async fn get_subjects(
    State(state): State<SharedState>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let conn = state.conn();
    let has_pagination = q.contains_key("page") && q.contains_key("limit");
    if has_pagination {
        let page: i64 = q.get("page").and_then(|s| s.parse().ok()).unwrap_or(1).max(1);
        let limit: i64 = q.get("limit").and_then(|s| s.parse().ok()).unwrap_or(10).max(1);
        let search = q.get("search").cloned().unwrap_or_default();
        let like = format!("%{}%", search);
        let res: Result<(i64, Vec<Value>), rusqlite::Error> = (|| {
            let base = r#"
                WITH combined_subjects AS (
                    SELECT s.id, s.code, s.name, s.description, s.is_active, s.created_at
                    FROM subjects s
                    UNION ALL
                    SELECT NULL as id, pq.subject as code, pq.subject as name,
                           '' as description, 1 as is_active, '' as created_at
                    FROM (
                        SELECT DISTINCT subject
                        FROM professional_questions
                        WHERE subject IS NOT NULL AND TRIM(subject) != ''
                    ) pq
                    LEFT JOIN subjects s ON s.code = pq.subject
                    WHERE s.code IS NULL
                )
            "#;
            let total: i64 = if search.is_empty() {
                conn.query_row(
                    &format!("{} SELECT COUNT(*) FROM combined_subjects cs", base),
                    [],
                    |r| r.get(0),
                )?
            } else {
                conn.query_row(
                    &format!(
                        "{} SELECT COUNT(*) FROM combined_subjects cs WHERE (cs.code LIKE ?1 OR cs.name LIKE ?1)",
                        base
                    ),
                    [&like],
                    |r| r.get(0),
                )?
            };
            let offset = (page - 1) * limit;
            let data_sql = format!(
                "{} SELECT cs.id, cs.code, cs.name, cs.description, cs.is_active, cs.created_at,
                        COALESCE(pq.question_count, 0) as question_count
                 FROM combined_subjects cs
                 LEFT JOIN (SELECT subject, COUNT(*) as question_count FROM professional_questions GROUP BY subject) pq
                   ON cs.code = pq.subject
                 {} ORDER BY cs.created_at DESC, cs.code ASC LIMIT ? OFFSET ?",
                base,
                if search.is_empty() { "" } else { "WHERE (cs.code LIKE ?3 OR cs.name LIKE ?3)" }
            );
            let mut out = Vec::new();
            let mut stmt = conn.prepare(&data_sql)?;
            let map_row = |r: &rusqlite::Row| -> rusqlite::Result<Value> {
                let id: Option<i64> = r.get(0)?;
                let code: Option<String> = r.get(1)?;
                let id_val = match id {
                    Some(i) => json!(i),
                    None => json!(format!("virtual:{}", code.clone().unwrap_or_default())),
                };
                let created: Option<String> = r.get(5)?;
                Ok(json!({
                    "id": id_val,
                    "code": code,
                    "name": r.get::<_, Option<String>>(2)?,
                    "description": r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    "is_active": r.get::<_, Option<i64>>(4)?.unwrap_or(1) != 0,
                    "question_count": r.get::<_, i64>(6)?,
                    "created_at": created,
                    "updated_at": created
                }))
            };
            if search.is_empty() {
                let rows = stmt.query_map(params![limit, offset], map_row)?;
                for v in rows {
                    out.push(v?);
                }
            } else {
                let rows = stmt.query_map(rusqlite::params_from_iter(vec![
                    rusqlite::types::Value::Text(like.clone()),
                    rusqlite::types::Value::Integer(limit),
                    rusqlite::types::Value::Integer(offset),
                ]), map_row)?;
                for v in rows {
                    out.push(v?);
                }
            }
            Ok((total, out))
        })();
        match res {
            Ok((total, list)) => {
                let pages = if total > 0 { (total + limit - 1) / limit } else { 1 };
                let msg = format!("获取了 {} 个科目", list.len());
                ok_msg(
                    json!({"subjects": list, "total": total, "page": page, "limit": limit, "pages": pages}),
                    Some(&msg),
                )
            }
            Err(e) => server_error(format!("获取科目列表失败: {}", e)),
        }
    } else {
        let res: Result<Vec<Value>, rusqlite::Error> = (|| {
            let mut stmt = conn.prepare(
                "SELECT s.code, s.name, s.is_active, COALESCE(pq.question_count, 0)
                 FROM subjects s
                 LEFT JOIN (SELECT subject, COUNT(*) as question_count FROM professional_questions GROUP BY subject) pq
                   ON s.code = pq.subject
                 WHERE s.is_active = 1
                 ORDER BY s.name",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(json!({
                    "value": r.get::<_, String>(0)?,
                    "label": r.get::<_, String>(1)?,
                    "questionCount": r.get::<_, i64>(3)?
                }))
            })?;
            rows.collect()
        })();
        match res {
            Ok(list) => {
                let msg = format!("获取了 {} 个科目", list.len());
                ok_msg(json!(list), Some(&msg))
            }
            Err(e) => server_error(format!("获取科目列表失败: {}", e)),
        }
    }
}

pub async fn create_subject(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    let code = match vstr(&data, "code") {
        Some(v) if !v.trim().is_empty() => v,
        _ => return bad_request("缺少必需字段: code"),
    };
    let name = match vstr(&data, "name") {
        Some(v) if !v.trim().is_empty() => v,
        _ => return bad_request("缺少必需字段: name"),
    };
    let description = vstr_or(&data, "description", "");
    let is_active = crate::resp::vbool(&data, "is_active").unwrap_or(true);
    let conn = state.conn();
    let exists: Option<i64> = conn
        .query_row("SELECT id FROM subjects WHERE code = ?1", [&code], |r| r.get(0))
        .optional()
        .unwrap_or(None);
    if exists.is_some() {
        return bad_request("科目代码已存在");
    }
    match conn.execute(
        "INSERT INTO subjects (code, name, description, is_active, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![code, name, description, if is_active { 1 } else { 0 }, now_iso()],
    ) {
        Ok(_) => {
            let id = conn.last_insert_rowid();
            ok_msg(json!({"id": id, "code": code, "name": name}), Some("科目创建成功"))
        }
        Err(e) => server_error(format!("创建科目失败: {}", e)),
    }
}

pub async fn update_subject(
    State(state): State<SharedState>,
    Path(subject_id): Path<i64>,
    Json(data): Json<Value>,
) -> Response {
    if !data.is_object() {
        return bad_request("请求数据不能为空");
    }
    let conn = state.conn();
    let existing: Option<(String, String, String, i64)> = conn
        .query_row(
            "SELECT code, name, COALESCE(description,''), COALESCE(is_active,1) FROM subjects WHERE id = ?1",
            [subject_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .unwrap_or(None);
    let (old_code, old_name, old_desc, old_active) = match existing {
        Some(v) => v,
        None => return not_found("科目不存在"),
    };
    let code = vstr(&data, "code").filter(|s| !s.trim().is_empty()).unwrap_or(old_code);
    let name = vstr(&data, "name").filter(|s| !s.trim().is_empty()).unwrap_or(old_name);
    let description = vstr(&data, "description").unwrap_or(old_desc);
    let is_active = crate::resp::vbool(&data, "is_active").unwrap_or(old_active != 0);
    if code != vstr(&data, "code").unwrap_or_default() || data.get("code").is_some() {
        let conflict: Option<i64> = conn
            .query_row(
                "SELECT id FROM subjects WHERE code = ?1 AND id != ?2",
                params![code, subject_id],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None);
        if conflict.is_some() {
            return bad_request("科目代码已存在");
        }
    }
    match conn.execute(
        "UPDATE subjects SET code = ?1, name = ?2, description = ?3, is_active = ?4 WHERE id = ?5",
        params![code, name, description, if is_active { 1 } else { 0 }, subject_id],
    ) {
        Ok(_) => ok_msg(json!({"id": subject_id}), Some("科目更新成功")),
        Err(e) => server_error(format!("更新科目失败: {}", e)),
    }
}

pub async fn get_subject_detail(
    State(state): State<SharedState>,
    Path(subject_code): Path<String>,
) -> Response {
    let conn = state.conn();
    let row: Option<(i64, String, String, String, i64)> = conn
        .query_row(
            "SELECT id, code, name, COALESCE(description,''), COALESCE(is_active,1) FROM subjects WHERE code = ?1",
            [&subject_code],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .unwrap_or(None);
    let question_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM professional_questions WHERE subject = ?1",
            [&subject_code],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if let Some((id, code, name, desc, active)) = row {
        ok_msg(
            json!({"id": id, "code": code, "name": name, "description": desc, "is_active": active != 0, "questionCount": question_count}),
            Some("获取科目详情成功"),
        )
    } else {
        let mapping = [
            ("computer_science", "计算机科学"),
            ("data_structure", "数据结构"),
            ("ai_introduction", "人工智能导论"),
            ("accouting", "会计学"),
            ("accounting", "会计学"),
            ("marketing", "市场营销"),
        ];
        let name = mapping
            .iter()
            .find(|(k, _)| *k == subject_code)
            .map(|(_, v)| *v)
            .unwrap_or(subject_code.as_str());
        ok_msg(
            json!({
                "id": Value::Null, "code": subject_code, "name": name,
                "description": format!("{}相关题目", name), "is_active": true,
                "questionCount": question_count
            }),
            Some("获取科目详情成功"),
        )
    }
}

pub async fn delete_subject(
    State(state): State<SharedState>,
    Path(subject_id): Path<i64>,
) -> Response {
    let conn = state.conn();
    let code: Option<String> = conn
        .query_row("SELECT code FROM subjects WHERE id = ?1", [subject_id], |r| r.get(0))
        .optional()
        .unwrap_or(None);
    let code = match code {
        Some(c) => c,
        None => return not_found("科目不存在"),
    };
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM professional_questions WHERE subject = ?1",
            [&code],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if count > 0 {
        return bad_request(format!("无法删除科目，还有 {} 道题目使用该科目", count));
    }
    match conn.execute("DELETE FROM subjects WHERE id = ?1", [subject_id]) {
        Ok(_) => ok_msg(json!({"id": subject_id}), Some("科目删除成功")),
        Err(e) => server_error(format!("删除科目失败: {}", e)),
    }
}

pub async fn toggle_subject(
    State(state): State<SharedState>,
    Path(subject_id): Path<i64>,
) -> Response {
    let conn = state.conn();
    let active: Option<i64> = conn
        .query_row(
            "SELECT COALESCE(is_active,1) FROM subjects WHERE id = ?1",
            [subject_id],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    let active = match active {
        Some(v) => v,
        None => return not_found("科目不存在"),
    };
    let new_status = active == 0;
    match conn.execute(
        "UPDATE subjects SET is_active = ?1 WHERE id = ?2",
        params![if new_status { 1 } else { 0 }, subject_id],
    ) {
        Ok(_) => ok_msg(
            Value::Null,
            Some(&format!("科目状态已{}", if new_status { "启用" } else { "禁用" })),
        ),
        Err(e) => server_error(format!("切换科目状态失败: {}", e)),
    }
}

// ==================== 题目 CRUD ====================

pub async fn list_questions(
    State(state): State<SharedState>,
    Path(qtype): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if qtype != "translation" && qtype != "professional" {
        return bad_request("无效的题目类型");
    }
    let page: i64 = q.get("page").and_then(|s| s.parse().ok()).unwrap_or(1).max(1);
    let limit: i64 = q.get("limit").and_then(|s| s.parse().ok()).unwrap_or(10).max(1);
    let search = q.get("search").cloned().unwrap_or_default();
    let subject_filter = q.get("subject").cloned().unwrap_or_default();

    let mut conds: Vec<String> = Vec::new();
    let mut vals: Vec<rusqlite::types::Value> = Vec::new();
    if !search.is_empty() {
        conds.push("question_data LIKE ?".into());
        vals.push(rusqlite::types::Value::Text(format!("%{}%", search)));
    }
    if qtype == "professional" && !subject_filter.is_empty() {
        conds.push("subject = ?".into());
        vals.push(rusqlite::types::Value::Text(subject_filter));
    }
    let where_clause = if conds.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", conds.join(" AND "))
    };
    let table = format!("{}_questions", qtype);
    let conn = state.conn();
    let res: Result<(i64, Vec<Value>), rusqlite::Error> = (|| {
        let total: i64 = conn.query_row(
            &format!("SELECT COUNT(*) FROM {}{}", table, where_clause),
            rusqlite::params_from_iter(vals.iter()),
            |r| r.get(0),
        )?;
        let offset = (page - 1) * limit;
        let mut pv = vals.clone();
        pv.push(rusqlite::types::Value::Integer(limit));
        pv.push(rusqlite::types::Value::Integer(offset));
        let sql = if qtype == "translation" {
            format!(
                "SELECT id, question_index, question_data, created_at FROM translation_questions{} ORDER BY question_index LIMIT ? OFFSET ?",
                where_clause
            )
        } else {
            format!(
                "SELECT id, question_index, question_data, difficulty, subject, created_at FROM professional_questions{} ORDER BY question_index LIMIT ? OFFSET ?",
                where_clause
            )
        };
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(pv.iter()), |r| {
            let mut item = json!({
                "id": r.get::<_, i64>(0)?,
                "index": r.get::<_, Option<i64>>(1)?,
                "question_index": r.get::<_, Option<i64>>(1)?,
                "content": parse_question_data(r.get::<_, Option<String>>(2)?),
            });
            if qtype == "professional" {
                item["difficulty"] = json!(r.get::<_, Option<String>>(3)?);
                item["subject"] = json!(r.get::<_, Option<String>>(4)?);
                item["createdAt"] = json!(r.get::<_, Option<String>>(5)?);
            } else {
                item["createdAt"] = json!(r.get::<_, Option<String>>(3)?);
            }
            Ok(item)
        })?;
        let list: Vec<Value> = rows.filter_map(|x| x.ok()).collect();
        Ok((total, list))
    })();
    match res {
        Ok((total, list)) => {
            let msg = format!("获取了 {} 道{}题目", list.len(), qtype);
            ok_msg(
                json!({"questions": list, "pagination": pagination(total, page, limit)}),
                Some(&msg),
            )
        }
        Err(e) => server_error(format!("获取题目列表失败: {}", e)),
    }
}

pub async fn max_index(
    State(state): State<SharedState>,
    Path(qtype): Path<String>,
) -> Response {
    if qtype != "translation" && qtype != "professional" {
        return bad_request("无效的题目类型");
    }
    let conn = state.conn();
    let max: i64 = conn
        .query_row(
            &format!("SELECT MAX(question_index) FROM {}_questions", qtype),
            [],
            |r| r.get::<_, Option<i64>>(0),
        )
        .unwrap_or(None)
        .unwrap_or(0);
    ok_msg(
        json!({"maxIndex": max}),
        Some(&format!("当前{}题最大编号: {}", qtype, max)),
    )
}

pub async fn create_question(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    let qtype = match vstr(&data, "type") {
        Some(t) if t == "translation" || t == "professional" => t,
        Some(_) => return bad_request("无效的题目类型"),
        None => return bad_request("缺少必需字段: type"),
    };
    let content = match data.get("content") {
        Some(v) if !v.is_null() => v.clone(),
        _ => return bad_request("缺少必需字段: content"),
    };
    let content_json = serde_json::to_string(&content).unwrap_or_else(|_| "[]".into());
    let conn = state.conn();
    let now = now_iso();
    let res: Result<(i64, i64), rusqlite::Error> = (|| {
        let index = match vi64(&data, "index") {
            Some(i) => i,
            None => {
                let max: i64 = conn
                    .query_row(
                        &format!("SELECT MAX(question_index) FROM {}_questions", qtype),
                        [],
                        |r| r.get::<_, Option<i64>>(0),
                    )
                    .unwrap_or(None)
                    .unwrap_or(0);
                max + 1
            }
        };
        if qtype == "translation" {
            conn.execute(
                "INSERT INTO translation_questions (question_index, question_data, created_at) VALUES (?1, ?2, ?3)",
                params![index, content_json, now],
            )?;
        } else {
            let difficulty = vstr_or(&data, "difficulty", "medium");
            let subject = vstr_or(&data, "subject", "computer_science");
            conn.execute(
                "INSERT INTO professional_questions (question_index, question_data, difficulty, subject, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![index, content_json, difficulty, subject, now],
            )?;
        }
        Ok((conn.last_insert_rowid(), index))
    })();
    match res {
        Ok((id, index)) => ok_msg(
            json!({"id": id, "index": index, "type": qtype}),
            Some(&format!("{}题目创建成功", qtype)),
        ),
        Err(e) => server_error(format!("创建题目失败: {}", e)),
    }
}

pub async fn update_question(
    State(state): State<SharedState>,
    Path(question_id): Path<i64>,
    Json(data): Json<Value>,
) -> Response {
    if !data.is_object() {
        return bad_request("请求数据不能为空");
    }
    let qtype = vstr(&data, "type").unwrap_or_default();
    if qtype != "translation" && qtype != "professional" {
        return bad_request("无效的题目类型");
    }
    let table = format!("{}_questions", qtype);
    let conn = state.conn();
    let exists: Option<i64> = conn
        .query_row(
            &format!("SELECT id FROM {} WHERE id = ?1", table),
            [question_id],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    if exists.is_none() {
        return not_found("题目不存在");
    }
    let content = data.get("content").cloned().unwrap_or(json!([]));
    let content_json = serde_json::to_string(&content).unwrap_or_else(|_| "[]".into());
    let index = vi64(&data, "index");
    let res: Result<(), rusqlite::Error> = if qtype == "translation" {
        match index {
            Some(i) => conn.execute(
                "UPDATE translation_questions SET question_data = ?1, question_index = ?2 WHERE id = ?3",
                params![content_json, i, question_id],
            ),
            None => conn.execute(
                "UPDATE translation_questions SET question_data = ?1 WHERE id = ?2",
                params![content_json, question_id],
            ),
        }
        .map(|_| ())
    } else {
        let difficulty = vstr_or(&data, "difficulty", "medium");
        let subject = vstr_or(&data, "subject", "computer_science");
        match index {
            Some(i) => conn.execute(
                "UPDATE professional_questions SET question_data = ?1, difficulty = ?2, subject = ?3, question_index = ?4 WHERE id = ?5",
                params![content_json, difficulty, subject, i, question_id],
            ),
            None => conn.execute(
                "UPDATE professional_questions SET question_data = ?1, difficulty = ?2, subject = ?3 WHERE id = ?4",
                params![content_json, difficulty, subject, question_id],
            ),
        }
        .map(|_| ())
    };
    match res {
        Ok(_) => ok_msg(json!({"id": question_id}), Some(&format!("{}题目更新成功", qtype))),
        Err(e) => server_error(format!("更新题目失败: {}", e)),
    }
}

pub async fn delete_question(
    State(state): State<SharedState>,
    Path(question_id): Path<i64>,
) -> Response {
    let conn = state.conn();
    let in_t: Option<i64> = conn
        .query_row(
            "SELECT id FROM translation_questions WHERE id = ?1",
            [question_id],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    let in_p: Option<i64> = conn
        .query_row(
            "SELECT id FROM professional_questions WHERE id = ?1",
            [question_id],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    let qtype = if in_t.is_some() {
        let _ = conn.execute("DELETE FROM translation_questions WHERE id = ?1", [question_id]);
        "translation"
    } else if in_p.is_some() {
        let _ = conn.execute("DELETE FROM professional_questions WHERE id = ?1", [question_id]);
        "professional"
    } else {
        return not_found("题目不存在");
    };
    ok_msg(Value::Null, Some(&format!("{}题目删除成功", qtype)))
}

// ==================== 批量导入 / 导出 ====================

pub async fn batch_import(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    if !data.is_object() {
        return bad_request("请求数据不能为空");
    }
    let qtype = vstr(&data, "type").unwrap_or_default();
    if qtype != "translation" && qtype != "professional" {
        return bad_request("无效的题目类型");
    }
    let content = vstr(&data, "content").unwrap_or_default();
    if content.trim().is_empty() {
        return bad_request("导入内容不能为空");
    }
    let mut question_sets: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for line in content.replace("\r\n", "\n").split('\n') {
        if line.trim().is_empty() {
            if !current.is_empty() {
                question_sets.push(std::mem::take(&mut current));
            }
        } else {
            current.push(line.to_string());
        }
    }
    if !current.is_empty() {
        question_sets.push(current);
    }
    if question_sets.is_empty() {
        return bad_request("未能解析出有效题目");
    }
    let subject = vstr_or(&data, "subject", "computer_science");
    let difficulty = vstr_or(&data, "difficulty", "medium");
    let conn = state.conn();
    let table = format!("{}_questions", qtype);
    let res: Result<(usize, usize), rusqlite::Error> = (|| {
        let max: i64 = conn
            .query_row(
                &format!("SELECT MAX(question_index) FROM {}", table),
                [],
                |r| r.get::<_, Option<i64>>(0),
            )
            .unwrap_or(None)
            .unwrap_or(0);
        let mut max_index = max;
        let mut imported = 0usize;
        let now = now_iso();
        for subs in &question_sets {
            if subs.is_empty() {
                continue;
            }
            max_index += 1;
            let qd = if subs.len() == 1 {
                json!([["txt", subs[0]]])
            } else {
                Value::Array(subs.iter().map(|s| json!({"content": [["txt", s]]})).collect())
            };
            let qd_json = serde_json::to_string(&qd).unwrap_or_else(|_| "[]".into());
            if qtype == "translation" {
                conn.execute(
                    "INSERT INTO translation_questions (question_index, question_data, created_at) VALUES (?1, ?2, ?3)",
                    params![max_index, qd_json, now],
                )?;
            } else {
                conn.execute(
                    "INSERT INTO professional_questions (question_index, question_data, difficulty, subject, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![max_index, qd_json, difficulty, subject, now],
                )?;
            }
            imported += 1;
        }
        Ok((imported, question_sets.len()))
    })();
    match res {
        Ok((imported, total)) => ok_msg(
            json!({"imported": imported, "failed": [], "total": total}),
            Some(&format!("成功导入 {} 道题目", imported)),
        ),
        Err(e) => server_error(format!("批量导入失败: {}", e)),
    }
}

pub async fn batch_delete(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    if !data.is_object() {
        return bad_request("请求数据不能为空");
    }
    let ids: Vec<i64> = data
        .get("question_ids")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default();
    if ids.is_empty() {
        return bad_request("请选择要删除的题目");
    }
    let qtype = vstr_or(&data, "question_type", "translation");
    if qtype != "translation" && qtype != "professional" {
        return bad_request("无效的题目类型");
    }
    let table = format!("{}_questions", qtype);
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let conn = state.conn();
    let vals: Vec<rusqlite::types::Value> = ids.iter().map(|i| rusqlite::types::Value::Integer(*i)).collect();
    match conn.execute(
        &format!("DELETE FROM {} WHERE id IN ({})", table, placeholders),
        rusqlite::params_from_iter(vals.iter()),
    ) {
        Ok(deleted) => ok_msg(
            json!({"deleted_count": deleted}),
            Some(&format!("成功删除 {} 道题目", deleted)),
        ),
        Err(e) => server_error(format!("批量删除失败: {}", e)),
    }
}

pub async fn batch_update_subject(
    State(state): State<SharedState>,
    Json(data): Json<Value>,
) -> Response {
    if !data.is_object() {
        return bad_request("请求数据不能为空");
    }
    let ids: Vec<i64> = data
        .get("question_ids")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default();
    if ids.is_empty() {
        return bad_request("请选择要修改的题目");
    }
    let subject = vstr(&data, "subject").unwrap_or_default();
    if subject.is_empty() {
        return bad_request("请选择科目");
    }
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let mut vals: Vec<rusqlite::types::Value> = vec![rusqlite::types::Value::Text(subject)];
    vals.extend(ids.iter().map(|i| rusqlite::types::Value::Integer(*i)));
    let conn = state.conn();
    match conn.execute(
        &format!("UPDATE professional_questions SET subject = ? WHERE id IN ({})", placeholders),
        rusqlite::params_from_iter(vals.iter()),
    ) {
        Ok(n) => ok_msg(
            json!({"updated_count": n}),
            Some(&format!("成功修改 {} 道题目的科目", n)),
        ),
        Err(e) => server_error(format!("批量修改失败: {}", e)),
    }
}

pub async fn batch_export(
    State(state): State<SharedState>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let qtype = q.get("type").cloned().unwrap_or_default();
    if qtype != "translation" && qtype != "professional" {
        return bad_request("无效的题目类型");
    }
    let subject = q.get("subject").cloned().unwrap_or_default();
    let conn = state.conn();
    let table = format!("{}_questions", qtype);
    let res: Result<Vec<Option<String>>, rusqlite::Error> = (|| {
        let mut out = Vec::new();
        if qtype == "translation" || subject.is_empty() {
            let mut stmt = conn.prepare(&format!(
                "SELECT question_data FROM {} ORDER BY question_index",
                table
            ))?;
            let rows = stmt.query_map([], |r| r.get::<_, Option<String>>(0))?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let mut stmt = conn.prepare(&format!(
                "SELECT question_data FROM {} WHERE subject = ?1 ORDER BY question_index",
                table
            ))?;
            let rows = stmt.query_map([&subject], |r| r.get::<_, Option<String>>(0))?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    })();
    match res {
        Ok(raw_list) => {
            let mut lines: Vec<String> = Vec::new();
            for raw in raw_list {
                let data = parse_question_data(raw);
                let mut text = String::new();
                if let Some(arr) = data.as_array() {
                    let is_set = arr
                        .first()
                        .map(|f| f.is_object() && f.get("content").is_some())
                        .unwrap_or(false);
                    if is_set {
                        for sub in arr {
                            if let Some(content) = sub.get("content").and_then(|v| v.as_array()) {
                                for item in content {
                                    if let Some(a) = item.as_array() {
                                        if a.len() >= 2 && a[0] == "txt" {
                                            if let Some(s) = a[1].as_str() {
                                                if !s.is_empty() {
                                                    text.push_str(s);
                                                    text.push('\n');
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        for item in arr {
                            if let Some(a) = item.as_array() {
                                if a.len() >= 2 && a[0] == "txt" {
                                    if let Some(s) = a[1].as_str() {
                                        if !s.is_empty() {
                                            text.push_str(s);
                                            text.push('\n');
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let t = text.trim().to_string();
                if !t.is_empty() {
                    lines.push(t);
                }
            }
            if lines.is_empty() {
                return ok_msg(
                    json!({"type": qtype, "subject": subject, "count": 0, "content": ""}),
                    Some("没有可导出的题目"),
                );
            }
            let count = lines.len();
            let content = lines.join("\n\n");
            ok_msg(
                json!({"type": qtype, "subject": subject, "count": count, "content": content}),
                Some(&format!("成功导出 {} 道题目", count)),
            )
        }
        Err(e) => server_error(format!("批量导出失败: {}", e)),
    }
}

