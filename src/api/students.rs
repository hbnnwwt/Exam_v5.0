//! 考生管理接口（/exam-api/students/*）
use super::SharedState;
use crate::resp::{bad_request, fail, not_found, now_iso, ok, ok_msg, server_error};
use crate::state::log_operation;
use axum::extract::{Path, State};
use axum::response::Response;
use axum::Json;
use rusqlite::OptionalExtension;
use serde_json::{json, Value};

pub async fn max_number(State(state): State<SharedState>) -> Response {
    let conn = state.conn();
    let max: i64 = conn
        .query_row(
            "SELECT MAX(CAST(student_number AS INTEGER)) FROM students",
            [],
            |r| r.get::<_, Option<i64>>(0),
        )
        .unwrap_or(None)
        .unwrap_or(0);
    ok(json!({"maxNumber": max}))
}

pub async fn next_student(State(state): State<SharedState>) -> Response {
    let res: Result<(i64, String), rusqlite::Error> = {
        let conn = state.conn();
        (|| {
        let mut max: i64 = conn
            .query_row(
                "SELECT MAX(CAST(student_number AS INTEGER)) FROM students",
                [],
                |r| r.get::<_, Option<i64>>(0),
            )
            .unwrap_or(None)
            .unwrap_or(0);
        if max == 0 {
            max = conn
                .query_row(
                    "SELECT MAX(CAST(student_number AS INTEGER)) FROM exam_records",
                    [],
                    |r| r.get::<_, Option<i64>>(0),
                )
                .unwrap_or(None)
                .unwrap_or(0);
        }
        let next = max + 1;
        let number = format!("{:02}", next);
        conn.execute(
            "INSERT INTO students (student_number, name, current_step, exam_status, created_at) VALUES (?1, '', 1, 'ready', ?2)",
            rusqlite::params![number, now_iso()],
        )?;
        let id = conn.last_insert_rowid();
        Ok((id, number))
        })()
    };
    match res {
        Ok((id, number)) => {
            let detail = format!("创建考生 {}，开始考试", number);
            log_operation(&state, Some(&number), "start_exam", Some(&detail), Some(1), None);
            let msg = format!("新考生 {} 创建成功", number);
            ok_msg(
                json!({"id": id, "studentNumber": number, "message": msg}),
                Some(&msg),
            )
        }
        Err(e) => server_error(format!("创建下一个考生失败: {}", e)),
    }
}

pub async fn list_students(State(state): State<SharedState>) -> Response {
    let conn = state.conn();
    let res: Result<Vec<Value>, rusqlite::Error> = (|| {
        let mut stmt = conn.prepare(
            "SELECT student_number, name, current_step, exam_status, start_time, end_time, total_duration, created_at
             FROM students ORDER BY CAST(student_number AS INTEGER)",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(json!({
                "studentNumber": r.get::<_, Option<String>>(0)?,
                "name": r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                "currentStep": r.get::<_, Option<i64>>(2)?,
                "examStatus": r.get::<_, Option<String>>(3)?,
                "startTime": r.get::<_, Option<String>>(4)?,
                "endTime": r.get::<_, Option<String>>(5)?,
                "totalDuration": r.get::<_, Option<i64>>(6)?,
                "createdAt": r.get::<_, Option<String>>(7)?,
            }))
        })?;
        rows.collect()
    })();
    match res {
        Ok(list) => {
            let msg = format!("获取了 {} 个学生信息", list.len());
            ok_msg(json!(list), Some(&msg))
        }
        Err(e) => server_error(format!("获取学生列表失败: {}", e)),
    }
}

pub async fn create_student(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    let student_number = match crate::resp::vstr(&data, "studentNumber") {
        Some(v) if !v.is_empty() => v,
        _ => return bad_request("缺少必需字段: studentNumber"),
    };
    let conn = state.conn();
    let existing: Option<(i64, Option<String>, Option<i64>, Option<String>)> = conn
        .query_row(
            "SELECT id, name, current_step, exam_status FROM students WHERE student_number = ?1",
            [&student_number],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .unwrap_or(None);
    if let Some((id, name, step, status)) = existing {
        return ok_msg(
            json!({
                "id": id, "studentNumber": student_number,
                "name": name.unwrap_or_default(), "currentStep": step,
                "examStatus": status, "isExisting": true,
                "message": "考生已存在，继续考试"
            }),
            Some("考生已存在，继续考试"),
        );
    }
    let name = crate::resp::vstr_or(&data, "name", "");
    let current_step = crate::resp::vi64(&data, "currentStep").unwrap_or(1);
    let exam_status = crate::resp::vstr_or(&data, "examStatus", "ready");
    let translation_question = crate::resp::vstr(&data, "translationQuestion");
    let professional_question = crate::resp::vstr(&data, "professionalQuestion");
    let professional_subject = crate::resp::vstr_or(&data, "professionalSubject", "computer_science");
    let step_data = crate::resp::vstr_or(&data, "stepData", "{}");
    let start_time = crate::resp::vstr(&data, "startTime");
    let now = now_iso();
    let res = conn.execute(
        "INSERT INTO students (student_number, name, current_step, exam_status, translation_question, professional_question, professional_subject, step_data, start_time, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        rusqlite::params![
            student_number, name, current_step, exam_status,
            translation_question, professional_question, professional_subject,
            step_data, start_time, now, now
        ],
    );
    match res {
        Ok(_) => {
            let id = conn.last_insert_rowid();
            ok_msg(
                json!({"id": id, "studentNumber": student_number, "name": name, "isExisting": false, "message": "新考生创建成功"}),
                Some("新考生创建成功"),
            )
        }
        Err(e) => server_error(format!("创建学生失败: {}", e)),
    }
}

pub async fn get_student(
    State(state): State<SharedState>,
    Path(student_number): Path<String>,
) -> Response {
    let conn = state.conn();
    let row = conn
        .query_row(
            "SELECT student_number, name, current_step, exam_status, translation_question, professional_question,
                    professional_subject, step_data, start_time, end_time, total_duration, created_at, updated_at
             FROM students WHERE student_number = ?1",
            [&student_number],
            |r| {
                Ok(json!({
                    "studentNumber": r.get::<_, Option<String>>(0)?,
                    "name": r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    "currentStep": r.get::<_, Option<i64>>(2)?,
                    "examStatus": r.get::<_, Option<String>>(3)?,
                    "translationQuestion": r.get::<_, Option<String>>(4)?,
                    "professionalQuestion": r.get::<_, Option<String>>(5)?,
                    "professionalSubject": r.get::<_, Option<String>>(6)?,
                    "stepData": r.get::<_, Option<String>>(7)?,
                    "startTime": r.get::<_, Option<String>>(8)?,
                    "endTime": r.get::<_, Option<String>>(9)?,
                    "totalDuration": r.get::<_, Option<i64>>(10)?,
                    "createdAt": r.get::<_, Option<String>>(11)?,
                    "updatedAt": r.get::<_, Option<String>>(12)?,
                }))
            },
        )
        .optional();
    match row {
        Ok(Some(v)) => ok(v),
        Ok(None) => fail(axum::http::StatusCode::OK, "学生不存在"),
        Err(e) => server_error(format!("获取学生信息失败: {}", e)),
    }
}

pub async fn update_student(
    State(state): State<SharedState>,
    Path(student_number): Path<String>,
    Json(data): Json<Value>,
) -> Response {
    if !data.is_object() || data.as_object().map(|o| o.is_empty()).unwrap_or(true) {
        return bad_request("请求数据不能为空");
    }
    let conn = state.conn();
    let exists: Option<i64> = conn
        .query_row(
            "SELECT id FROM students WHERE student_number = ?1",
            [&student_number],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    if exists.is_none() {
        return not_found("学生不存在");
    }

    let mut sets: Vec<String> = Vec::new();
    let mut vals: Vec<rusqlite::types::Value> = Vec::new();
    let str_fields = [
        ("name", "name"),
        ("examStatus", "exam_status"),
        ("translationQuestion", "translation_question"),
        ("professionalQuestion", "professional_question"),
        ("professionalSubject", "professional_subject"),
        ("stepData", "step_data"),
        ("startTime", "start_time"),
        ("endTime", "end_time"),
    ];
    for (key, col) in str_fields {
        if let Some(v) = data.get(key) {
            if !v.is_null() {
                sets.push(format!("{} = ?", col));
                vals.push(rusqlite::types::Value::Text(
                    match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    },
                ));
            }
        }
    }
    for (key, col) in [
        ("currentStep", "current_step"),
        ("translationQuestionId", "translation_question_id"),
        ("professionalQuestionId", "professional_question_id"),
        ("totalDuration", "total_duration"),
    ] {
        if let Some(v) = data.get(key) {
            if !v.is_null() {
                if let Some(n) = crate::resp::vi64(&data, key) {
                    sets.push(format!("{} = ?", col));
                    vals.push(rusqlite::types::Value::Integer(n));
                } else if v.is_null() {
                    sets.push(format!("{} = ?", col));
                    vals.push(rusqlite::types::Value::Null);
                }
            }
        }
    }
    sets.push("updated_at = ?".into());
    vals.push(rusqlite::types::Value::Text(now_iso()));
    vals.push(rusqlite::types::Value::Text(student_number.clone()));

    let sql = format!(
        "UPDATE students SET {} WHERE student_number = ?",
        sets.join(", ")
    );
    let params: Vec<&dyn rusqlite::ToSql> = vals.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
    match conn.execute(&sql, params.as_slice()) {
        Ok(_) => ok_msg(
            json!({"studentNumber": student_number, "name": data.get("name").cloned().unwrap_or(Value::Null)}),
            Some("学生信息更新成功"),
        ),
        Err(e) => server_error(format!("更新学生信息失败: {}", e)),
    }
}

pub async fn delete_student(
    State(state): State<SharedState>,
    Path(student_number): Path<String>,
) -> Response {
    let conn = state.conn();
    let exists: Option<i64> = conn
        .query_row(
            "SELECT id FROM students WHERE student_number = ?1",
            [&student_number],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    if exists.is_none() {
        return not_found("学生不存在");
    }
    match conn.execute("DELETE FROM students WHERE student_number = ?1", [&student_number]) {
        Ok(_) => ok_msg(Value::Null, Some("学生删除成功")),
        Err(e) => server_error(format!("删除学生失败: {}", e)),
    }
}