//! 考试端题目接口（/exam-api/questions/*）
use super::SharedState;
use crate::resp::{bad_request, fail, not_found, ok, ok_msg, server_error};
use axum::extract::{Path, Query, State};
use axum::response::Response;
use rand::seq::SliceRandom;
use rusqlite::{OptionalExtension, Row};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

pub fn parse_question_data(raw: Option<String>) -> Value {
    match raw {
        Some(s) if !s.trim().is_empty() => serde_json::from_str(&s).unwrap_or(Value::String(s)),
        _ => json!([]),
    }
}

fn row_to_question(row: &Row, qtype: &str) -> rusqlite::Result<Value> {
    let id: i64 = row.get("id")?;
    let index: Option<i64> = row.get("question_index")?;
    let data: Option<String> = row.get("question_data")?;
    let is_used: Option<i64> = row.get("is_used").unwrap_or(None);
    let mut m = Map::new();
    m.insert("id".into(), json!(id));
    m.insert("index".into(), json!(index));
    m.insert("type".into(), json!(qtype));
    m.insert("content".into(), parse_question_data(data));
    m.insert("isActive".into(), json!(true));
    m.insert("is_used".into(), json!(is_used.unwrap_or(0)));
    if qtype == "professional" {
        let difficulty: Option<String> = row.get("difficulty").unwrap_or(None);
        let subject: Option<String> = row.get("subject").unwrap_or(None);
        m.insert(
            "difficulty".into(),
            json!(difficulty.unwrap_or_else(|| "medium".into())),
        );
        m.insert(
            "subject".into(),
            json!(subject.unwrap_or_else(|| "computer_science".into())),
        );
    }
    Ok(Value::Object(m))
}

fn is_valid_type(t: &str) -> bool {
    t == "translation" || t == "professional"
}

pub async fn list_questions(
    State(state): State<SharedState>,
    Path(qtype): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if !is_valid_type(&qtype) {
        return bad_request("无效的题目类型");
    }
    let conn = state.conn();
    let result: Result<Vec<Value>, rusqlite::Error> = (|| {
        if qtype == "translation" {
            let mut stmt = conn.prepare(
                "SELECT id, question_index, question_data, is_used FROM translation_questions ORDER BY question_index",
            )?;
            let rows = stmt.query_map([], |r| row_to_question(r, "translation"))?;
            rows.collect()
        } else {
            let subject = q.get("subject").cloned().unwrap_or_default();
            if subject.is_empty() {
                let mut stmt = conn.prepare(
                    "SELECT id, question_index, question_data, difficulty, subject, is_used FROM professional_questions ORDER BY question_index",
                )?;
                let rows = stmt.query_map([], |r| row_to_question(r, "professional"))?;
                rows.collect()
            } else {
                let mut stmt = conn.prepare(
                    "SELECT id, question_index, question_data, difficulty, subject, is_used FROM professional_questions WHERE subject = ?1 ORDER BY question_index",
                )?;
                let rows = stmt.query_map([&subject], |r| row_to_question(r, "professional"))?;
                rows.collect()
            }
        }
    })();
    match result {
        Ok(list) => {
            let msg = format!("获取了 {} 道{}题目", list.len(), qtype);
            ok_msg(json!(list), Some(&msg))
        }
        Err(e) => server_error(format!("获取题目列表失败: {}", e)),
    }
}

pub async fn question_by_index(
    State(state): State<SharedState>,
    Path((qtype, qindex)): Path<(String, i64)>,
) -> Response {
    if !is_valid_type(&qtype) {
        return bad_request("无效的题目类型");
    }
    let conn = state.conn();
    let sql = if qtype == "translation" {
        "SELECT id, question_index, question_data, is_used FROM translation_questions WHERE question_index = ?1"
    } else {
        "SELECT id, question_index, question_data, difficulty, subject, is_used FROM professional_questions WHERE question_index = ?1"
    };
    match conn.query_row(sql, [qindex], |r| row_to_question(r, &qtype)) {
        Ok(v) => ok(v),
        Err(rusqlite::Error::QueryReturnedNoRows) => not_found("题目不存在"),
        Err(e) => server_error(format!("获取题目失败: {}", e)),
    }
}

pub async fn question_by_id(
    State(state): State<SharedState>,
    Path((qtype, qid)): Path<(String, i64)>,
) -> Response {
    if !is_valid_type(&qtype) {
        return bad_request("无效的题目类型");
    }
    let conn = state.conn();
    let sql = if qtype == "translation" {
        "SELECT id, question_index, question_data, is_used FROM translation_questions WHERE id = ?1"
    } else {
        "SELECT id, question_index, question_data, difficulty, subject, is_used FROM professional_questions WHERE id = ?1"
    };
    match conn.query_row(sql, [qid], |r| row_to_question(r, &qtype)) {
        Ok(v) => ok(v),
        Err(rusqlite::Error::QueryReturnedNoRows) => not_found("题目不存在"),
        Err(e) => server_error(format!("获取题目失败: {}", e)),
    }
}

pub async fn random_question(
    State(state): State<SharedState>,
    Path(qtype): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if !is_valid_type(&qtype) {
        return bad_request("无效的题目类型");
    }
    let conn = state.conn();
    if qtype == "professional" {
        // 当前考生已抽取专业题目后，禁止重复抽题或切换科目
        let student_pq: Option<i64> = conn
            .query_row(
                "SELECT professional_question_id FROM students WHERE exam_status != 'completed' ORDER BY CAST(student_number AS INTEGER) DESC LIMIT 1",
                [],
                |r| r.get::<_, Option<i64>>(0),
            )
            .optional()
            .unwrap_or(None)
            .flatten();
        if student_pq.is_some() {
            return fail(
                axum::http::StatusCode::CONFLICT,
                "当前考生已抽取专业题目，不能重复抽取或更换科目",
            );
        }
        let record_pq: Option<i64> = conn
            .query_row(
                "SELECT professional_question_id FROM exam_records WHERE exam_status != 'completed' ORDER BY updated_at DESC LIMIT 1",
                [],
                |r| r.get::<_, Option<i64>>(0),
            )
            .optional()
            .unwrap_or(None)
            .flatten();
        if record_pq.is_some() {
            return fail(
                axum::http::StatusCode::CONFLICT,
                "当前考生已抽取专业题目，不能重复抽取或更换科目",
            );
        }
    }
    let result: Result<Vec<Value>, rusqlite::Error> = (|| {
        if qtype == "translation" {
            let mut stmt = conn.prepare(
                "SELECT id, question_index, question_data, is_used FROM translation_questions WHERE is_used = 0 ORDER BY question_index",
            )?;
            let rows = stmt.query_map([], |r| row_to_question(r, "translation"))?;
            rows.collect()
        } else {
            let subject = q.get("subject").cloned().unwrap_or_default();
            if subject.is_empty() {
                let mut stmt = conn.prepare(
                    "SELECT id, question_index, question_data, difficulty, subject, is_used FROM professional_questions WHERE is_used = 0 ORDER BY question_index",
                )?;
                let rows = stmt.query_map([], |r| row_to_question(r, "professional"))?;
                rows.collect()
            } else {
                let mut stmt = conn.prepare(
                    "SELECT id, question_index, question_data, difficulty, subject, is_used FROM professional_questions WHERE is_used = 0 AND subject = ?1 ORDER BY question_index",
                )?;
                let rows = stmt.query_map([&subject], |r| row_to_question(r, "professional"))?;
                rows.collect()
            }
        }
    })();
    let candidates = match result {
        Ok(v) => v,
        Err(e) => return server_error(format!("随机获取题目失败: {}", e)),
    };
    if candidates.is_empty() {
        return fail(
            axum::http::StatusCode::NOT_FOUND,
            "没有可用的题目（已全部使用）",
        );
    }
    let mut rng = rand::thread_rng();
    let selected = candidates.choose(&mut rng).cloned().unwrap_or(Value::Null);
    let id = selected.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
    let table = format!("{}_questions", qtype);
    let _ = conn.execute(&format!("UPDATE {} SET is_used = 1 WHERE id = ?1", table), [id]);
    let mut sel = selected;
    sel["isUsed"] = json!(true);
    let msg = format!("随机抽取了1道{}题目", qtype);
    ok_msg(sel, Some(&msg))
}

pub async fn used_questions(
    State(state): State<SharedState>,
    Path(qtype): Path<String>,
) -> Response {
    if !is_valid_type(&qtype) {
        return bad_request("无效的题目类型");
    }
    let conn = state.conn();
    // 原实现从 exam_records 读取文本并解析，这里保持兼容：直接返回已使用题目编号
    let res: Result<Vec<i64>, rusqlite::Error> = (|| {
        let sql = if qtype == "translation" {
            "SELECT question_index FROM translation_questions WHERE is_used = 1 ORDER BY question_index"
        } else {
            "SELECT question_index FROM professional_questions WHERE is_used = 1 ORDER BY question_index"
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map([], |r| r.get::<_, Option<i64>>(0))?;
        Ok(rows.flatten().flatten().collect())
    })();
    match res {
        Ok(list) => {
            let msg = format!("获取了 {} 道已使用的{}题目", list.len(), qtype);
            ok_msg(json!(list), Some(&msg))
        }
        Err(e) => server_error(format!("获取已使用题目失败: {}", e)),
    }
}

pub async fn available_questions(
    State(state): State<SharedState>,
    Path(qtype): Path<String>,
) -> Response {
    if !is_valid_type(&qtype) {
        return bad_request("无效的题目类型");
    }
    let conn = state.conn();
    let res: Result<Vec<Value>, rusqlite::Error> = (|| {
        let mut out = Vec::new();
        if qtype == "translation" {
            let mut used_stmt = conn.prepare(
                "SELECT translation_question_id FROM students WHERE translation_question_id IS NOT NULL",
            )?;
            let used: std::collections::HashSet<i64> = used_stmt
                .query_map([], |r| r.get::<_, Option<i64>>(0))?
                .flatten()
                .flatten()
                .collect();
            let mut stmt = conn.prepare(
                "SELECT id, question_index, question_data FROM translation_questions ORDER BY question_index",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?;
            for row in rows {
                let (id, idx, data) = row?;
                if !used.contains(&id) {
                    out.push(json!({"id": id, "questionIndex": idx, "questionData": data}));
                }
            }
        } else {
            let mut used_stmt = conn.prepare(
                "SELECT professional_question_id FROM students WHERE professional_question_id IS NOT NULL",
            )?;
            let used: std::collections::HashSet<i64> = used_stmt
                .query_map([], |r| r.get::<_, Option<i64>>(0))?
                .flatten()
                .flatten()
                .collect();
            let mut stmt = conn.prepare(
                "SELECT id, question_index, question_data, difficulty, subject FROM professional_questions ORDER BY question_index",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            })?;
            for row in rows {
                let (id, idx, data, diff, subj) = row?;
                if !used.contains(&id) {
                    out.push(json!({
                        "id": id, "questionIndex": idx, "questionData": data,
                        "difficulty": diff, "subject": subj
                    }));
                }
            }
        }
        Ok(out)
    })();
    match res {
        Ok(list) => {
            let msg = format!("获取了 {} 道可用题目", list.len());
            ok_msg(json!(list), Some(&msg))
        }
        Err(e) => server_error(format!("获取可用题目失败: {}", e)),
    }
}

pub async fn question_subjects(State(state): State<SharedState>) -> Response {
    let conn = state.conn();
    let mapping = [
        ("computer_science", "计算机科学"),
        ("data_structure", "数据结构"),
        ("ai_introduction", "人工智能导论"),
        ("accounting", "会计学"),
    ];
    let res: Result<Vec<Value>, rusqlite::Error> = (|| {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT subject FROM professional_questions WHERE subject IS NOT NULL ORDER BY subject",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for s in rows.flatten() {
            let label = mapping
                .iter()
                .find(|(k, _)| *k == s)
                .map(|(_, v)| *v)
                .unwrap_or(s.as_str());
            out.push(json!({"value": s, "label": label, "count": 0}));
        }
        Ok(out)
    })();
    match res {
        Ok(list) => {
            let msg = format!("获取了 {} 个科目", list.len());
            ok_msg(json!(list), Some(&msg))
        }
        Err(e) => server_error(format!("获取科目列表失败: {}", e)),
    }
}