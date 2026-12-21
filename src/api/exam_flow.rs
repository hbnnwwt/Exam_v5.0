//! 考试流程控制（/exam-api/current-student /start /update-step /complete /reset /progress/*）
use super::SharedState;
use crate::resp::{bad_request, ok, ok_msg, parse_dt, server_error};
use crate::state::log_operation;
use axum::extract::{Query, State};
use axum::response::Response;
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashMap;

pub async fn test_route() -> Response {
    ok_msg(json!({"message": "Exam API is working"}), Some("考试 API 运行正常"))
}

pub async fn current_student(State(state): State<SharedState>) -> Response {
    let conn = state.conn();
    let row = conn
        .query_row(
            "SELECT student_number, current_step, exam_status, created_at FROM exam_records WHERE exam_status != 'completed' ORDER BY created_at DESC LIMIT 1",
            [],
            |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()
        .unwrap_or(None);
    match row {
        Some((num, step, status, created)) => ok(json!({
            "studentNumber": num, "currentStep": step, "examStatus": status, "startTime": created
        })),
        None => {
            let max: i64 = conn
                .query_row(
                    "SELECT MAX(CAST(student_number AS INTEGER)) FROM exam_records",
                    [],
                    |r| r.get::<_, Option<i64>>(0),
                )
                .unwrap_or(None)
                .unwrap_or(0);
            ok(json!({
                "studentNumber": (max + 1).to_string(), "currentStep": 1,
                "examStatus": "ready", "startTime": Value::Null
            }))
        }
    }
}

pub async fn start_exam(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    let student_number = match crate::resp::vstr(&data, "studentNumber") {
        Some(v) if !v.is_empty() => v,
        _ => return bad_request("缺少必需字段: studentNumber"),
    };
    let conn = state.conn();
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM exam_records WHERE student_number = ?1 AND exam_status != 'completed'",
            [&student_number],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    if existing.is_some() {
        return bad_request("该学生已有进行中的考试");
    }
    let now = crate::resp::now_iso();
    let res: Result<i64, rusqlite::Error> = (|| {
        conn.execute(
            "INSERT INTO exam_records (student_number, current_step, exam_status, created_at, updated_at) VALUES (?1, 1, 'in_progress', ?2, ?2)",
            params![student_number, now],
        )?;
        let exam_id = conn.last_insert_rowid();
        let exists_student: Option<i64> = conn
            .query_row(
                "SELECT id FROM students WHERE student_number = ?1",
                [&student_number],
                |r| r.get(0),
            )
            .optional()?;
        if exists_student.is_some() {
            conn.execute(
                "UPDATE students SET start_time = ?1, exam_status = 'in_progress', updated_at = ?1 WHERE student_number = ?2",
                params![now, student_number],
            )?;
        } else {
            conn.execute(
                "INSERT INTO students (student_number, start_time, exam_status, current_step, created_at, updated_at) VALUES (?1, ?2, 'in_progress', 1, ?2, ?2)",
                params![student_number, now],
            )?;
        }
        Ok(exam_id)
    })();
    match res {
        Ok(exam_id) => ok_msg(
            json!({"examId": exam_id, "studentNumber": student_number, "currentStep": 1, "examStatus": "in_progress"}),
            Some("考试开始成功"),
        ),
        Err(e) => server_error(format!("开始考试失败: {}", e)),
    }
}

pub async fn update_step(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    let student_number = match crate::resp::vstr(&data, "studentNumber") {
        Some(v) if !v.is_empty() => v,
        _ => return bad_request("缺少必需字段: studentNumber"),
    };
    let current_step = match crate::resp::vi64(&data, "currentStep") {
        Some(v) => v,
        None => return bad_request("缺少必需字段: currentStep"),
    };
    let step_data = data.get("stepData").cloned().unwrap_or(json!({}));
    let conn = state.conn();
    let now = crate::resp::now_iso();
    let mut sets: Vec<String> = vec!["current_step = ?".into(), "updated_at = ?".into()];
    let mut vals: Vec<rusqlite::types::Value> = vec![
        rusqlite::types::Value::Integer(current_step),
        rusqlite::types::Value::Text(now),
    ];
    if current_step == 3 {
        if let Some(v) = crate::resp::vstr(&step_data, "translationQuestion") {
            sets.push("translation_question = ?".into());
            vals.push(rusqlite::types::Value::Text(v));
        }
    } else if current_step == 4 {
        if let Some(v) = crate::resp::vstr(&step_data, "professionalQuestion") {
            sets.push("professional_question = ?".into());
            vals.push(rusqlite::types::Value::Text(v));
        }
    }
    vals.push(rusqlite::types::Value::Text(student_number.clone()));
    let sql = format!(
        "UPDATE exam_records SET {} WHERE student_number = ? AND exam_status != 'completed'",
        sets.join(", ")
    );
    let p: Vec<&dyn rusqlite::ToSql> = vals.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
    match conn.execute(&sql, p.as_slice()) {
        Ok(0) => crate::resp::fail(axum::http::StatusCode::NOT_FOUND, "考试记录不存在或已完成"),
        Ok(_) => ok_msg(
            json!({"studentNumber": student_number, "currentStep": current_step, "updated": true}),
            Some("考试步骤更新成功"),
        ),
        Err(e) => server_error(format!("更新考试步骤失败: {}", e)),
    }
}

pub async fn complete_exam(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    let student_number = match crate::resp::vstr(&data, "studentNumber") {
        Some(v) if !v.is_empty() => v,
        _ => return bad_request("缺少必需字段: studentNumber"),
    };
    let now = crate::resp::now_iso();
    let res: Result<(), rusqlite::Error> = {
        let conn = state.conn();
        (|| {
        let max_step: i64 = conn
            .query_row(
                "SELECT MAX(step_number) FROM exam_steps WHERE is_active = 1",
                [],
                |r| r.get::<_, Option<i64>>(0),
            )
            .unwrap_or(None)
            .unwrap_or(6);
        conn.execute(
            "UPDATE exam_records SET exam_status = 'completed', current_step = ?1, completed_at = ?2, updated_at = ?2
             WHERE student_number = ?3 AND exam_status != 'completed'",
            params![max_step, now, student_number],
        )?;

        // 计算考试时长
        let start_time: Option<String> = conn
            .query_row(
                "SELECT start_time FROM students WHERE student_number = ?1",
                [&student_number],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        let effective_start = match start_time {
            Some(s) if !s.trim().is_empty() => Some(s),
            _ => conn
                .query_row(
                    "SELECT created_at FROM exam_records WHERE student_number = ?1 ORDER BY created_at ASC LIMIT 1",
                    [&student_number],
                    |r| r.get::<_, Option<String>>(0),
                )
                .optional()?
                .flatten(),
        };
        let total_duration: i64 = effective_start
            .as_deref()
            .and_then(parse_dt)
            .map(|st| {
                let now_naive = chrono::Local::now().naive_local();
                (now_naive - st).num_seconds().max(0)
            })
            .unwrap_or(0);

        let exists: Option<i64> = conn
            .query_row(
                "SELECT id FROM students WHERE student_number = ?1",
                [&student_number],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_some() {
            conn.execute(
                "UPDATE students SET exam_status = 'completed', current_step = ?1, end_time = ?2, total_duration = ?3, updated_at = ?2
                 WHERE student_number = ?4",
                params![max_step, now, total_duration, student_number],
            )?;
        } else {
            conn.execute(
                "INSERT INTO students (student_number, exam_status, current_step, end_time, total_duration, created_at, updated_at)
                 VALUES (?1, 'completed', ?2, ?3, ?4, ?3, ?3)",
                params![student_number, max_step, now, total_duration],
            )?;
        }
        Ok(())
        })()
    };
    match res {
        Ok(_) => {
            let detail = format!("考生 {} 完成考试", student_number);
            log_operation(&state, Some(&student_number), "complete_exam", Some(&detail), Some(6), None);
            ok_msg(
                json!({"studentNumber": student_number, "examStatus": "completed", "completedAt": now}),
                Some("考试完成成功"),
            )
        }
        Err(e) => server_error(format!("完成考试失败: {}", e)),
    }
}

/// 重置系统：清空考生与考试记录、重置题目使用状态与自增序列
pub async fn reset_exam(State(state): State<SharedState>) -> Response {
    let res: Result<(i64, i64, i64, i64), rusqlite::Error> = {
        let conn = state.conn();
        (|| {
        let count = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0) };
        let rec_before = count("SELECT COUNT(*) FROM exam_records");
        let stu_before = count("SELECT COUNT(*) FROM students");
        let t_used = count("SELECT COUNT(*) FROM translation_questions WHERE is_used = 1");
        let p_used = count("SELECT COUNT(*) FROM professional_questions WHERE is_used = 1");
        conn.execute_batch(
            "DELETE FROM exam_records;
             DELETE FROM students;
             UPDATE translation_questions SET is_used = 0;
             UPDATE professional_questions SET is_used = 0;
             DELETE FROM sqlite_sequence WHERE name IN ('students', 'exam_records');",
        )?;
        Ok((rec_before, stu_before, t_used, p_used))
        })()
    };
    match res {
        Ok((rec, stu, t_used, p_used)) => {
            let cleared = rec + stu;
            let q_reset = t_used + p_used;
            let detail = format!("重置系统，清除了 {} 条记录，重置了 {} 个题目", cleared, q_reset);
            log_operation(&state, None, "reset_system", Some(&detail), None, None);
            let msg = format!(
                "系统重置成功！清除了 {} 条记录，重置了 {} 个题目的使用状态",
                cleared, q_reset
            );
            ok_msg(
                json!({
                    "resetAt": crate::resp::now_iso(),
                    "operation": "system_reset",
                    "statsBeforeReset": {"exam_records": rec, "students": stu, "translation_used": t_used, "professional_used": p_used},
                    "statsAfterReset": {"exam_records": 0, "students": 0, "translation_used": 0, "professional_used": 0},
                    "recordsCleared": cleared,
                    "questionsReset": q_reset,
                    "deletedExamRecords": rec,
                    "deletedStudents": stu
                }),
                Some(&msg),
            )
        }
        Err(e) => server_error(format!("系统重置失败: {}", e)),
    }
}

pub async fn clear_all_data(State(state): State<SharedState>) -> Response {
    let conn = state.conn();
    let stu: i64 = conn.query_row("SELECT COUNT(*) FROM students", [], |r| r.get(0)).unwrap_or(0);
    let rec: i64 = conn.query_row("SELECT COUNT(*) FROM exam_records", [], |r| r.get(0)).unwrap_or(0);
    let _ = conn.execute_batch(
        "DELETE FROM exam_records; DELETE FROM students; DELETE FROM sqlite_sequence WHERE name IN ('students','exam_records');",
    );
    ok_msg(
        json!({"studentsDeleted": stu, "recordsDeleted": rec, "resetAt": crate::resp::now_iso()}),
        Some(&format!("数据库清理成功！删除了 {} 个学生和 {} 条考试记录", stu, rec)),
    )
}

pub async fn save_progress(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    let student_number = match crate::resp::vstr(&data, "studentNumber") {
        Some(v) if !v.is_empty() => v,
        _ => return bad_request("缺少必需字段: studentNumber"),
    };
    let current_step = crate::resp::vi64(&data, "currentStep").unwrap_or(1);
    let remaining_time = crate::resp::vi64(&data, "remainingTime").unwrap_or(0);
    let translation_qid = crate::resp::vi64(&data, "translationQuestionId");
    let professional_qid = crate::resp::vi64(&data, "professionalQuestionId");
    let used_ids = data.get("usedQuestionIds").cloned().unwrap_or(json!([]));
    let used_json = serde_json::to_string(&used_ids).unwrap_or_else(|_| "[]".into());
    let exam_status = crate::resp::vstr_or(&data, "examStatus", "in_progress");
    let now = crate::resp::now_iso();
    let conn = state.conn();
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM exam_records WHERE student_number = ?1",
            [&student_number],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    let res: Result<(), rusqlite::Error> = if existing.is_some() {
        conn.execute(
            "UPDATE exam_records SET current_step = ?1, current_step_remaining_time = ?2,
                translation_question_id = ?3, professional_question_id = ?4,
                used_question_ids = ?5, exam_status = ?6, updated_at = ?7
             WHERE student_number = ?8",
            params![current_step, remaining_time, translation_qid, professional_qid, used_json, exam_status, now, student_number],
        )
        .map(|_| ())
    } else {
        // 如果是新记录，created_at 也写入一些兼容字段
        conn.execute(
            "INSERT INTO exam_records (student_number, current_step, current_step_remaining_time, translation_question_id, professional_question_id, used_question_ids, exam_status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![student_number, current_step, remaining_time, translation_qid, professional_qid, used_json, exam_status, now],
        )
        .map(|_| ())
    };
    match res {
        Ok(_) => ok_msg(
            json!({"studentNumber": student_number, "savedAt": now}),
            Some("考试进度保存成功"),
        ),
        Err(e) => server_error(format!("保存考试进度失败: {}", e)),
    }
}

pub async fn load_progress(State(state): State<SharedState>) -> Response {
    let conn = state.conn();
    let row = conn
        .query_row(
            "SELECT student_number, current_step, current_step_remaining_time, translation_question_id,
                    professional_question_id, used_question_ids, exam_status, created_at
             FROM exam_records WHERE exam_status != 'completed' ORDER BY updated_at DESC LIMIT 1",
            [],
            |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<i64>>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                ))
            },
        )
        .optional()
        .unwrap_or(None);

    if let Some((num, step, remaining, tqid, pqid, used, status, created)) = row {
        let used_val: Value = used
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or(json!([]));
        return ok(json!({
            "hasProgress": true,
            "studentNumber": num,
            "currentStep": step.unwrap_or(1),
            "remainingTime": remaining.unwrap_or(0),
            "translationQuestionId": tqid,
            "professionalQuestionId": pqid,
            "usedQuestionIds": used_val,
            "examStatus": status,
            "startTime": created
        }));
    }

    // 没有进行中的考试：收集已使用题目 ID，返回下一个考生编号
    let mut t_ids: Vec<i64> = Vec::new();
    let mut p_ids: Vec<i64> = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT translation_question_id, professional_question_id FROM exam_records WHERE translation_question_id IS NOT NULL OR professional_question_id IS NOT NULL",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?))) {
            for (t, p) in rows.flatten() {
                if let Some(t) = t {
                    if !t_ids.contains(&t) {
                        t_ids.push(t);
                    }
                }
                if let Some(p) = p {
                    if !p_ids.contains(&p) {
                        p_ids.push(p);
                    }
                }
            }
        }
    }
    // 兼容：如果 exam_records 里没有题目 id，从 students 表补充
    if let Ok(mut stmt) = conn.prepare(
        "SELECT translation_question_id, professional_question_id FROM students WHERE translation_question_id IS NOT NULL OR professional_question_id IS NOT NULL",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?))) {
            for (t, p) in rows.flatten() {
                if let Some(t) = t {
                    if !t_ids.contains(&t) {
                        t_ids.push(t);
                    }
                }
                if let Some(p) = p {
                    if !p_ids.contains(&p) {
                        p_ids.push(p);
                    }
                }
            }
        }
    }

    let max: i64 = conn
        .query_row(
            "SELECT MAX(CAST(student_number AS INTEGER)) FROM exam_records",
            [],
            |r| r.get::<_, Option<i64>>(0),
        )
        .unwrap_or(None)
        .unwrap_or(0);
    let next_number = (max + 1).to_string();

    let last_status: Option<String> = conn
        .query_row(
            "SELECT exam_status FROM students ORDER BY CAST(student_number AS INTEGER) DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    let result_status = if last_status.as_deref() == Some("completed") {
        "completed"
    } else {
        "ready"
    };
    let mut all = t_ids.clone();
    all.extend(p_ids.iter().cloned());
    ok(json!({
        "hasProgress": false,
        "studentNumber": next_number,
        "currentStep": 1,
        "remainingTime": 0,
        "examStatus": result_status,
        "startTime": Value::Null,
        "allUsedQuestionIds": all,
        "allUsedTranslationIds": t_ids,
        "allUsedProfessionalIds": p_ids
    }))
}

pub async fn operation_logs(
    State(state): State<SharedState>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let student_number = q.get("studentNumber").cloned().unwrap_or_default();
    let limit: i64 = q.get("limit").and_then(|s| s.parse().ok()).unwrap_or(100);
    let offset: i64 = q.get("offset").and_then(|s| s.parse().ok()).unwrap_or(0);
    let conn = state.conn();
    let res: Result<(Vec<Value>, i64), rusqlite::Error> = (|| {
        let mut out = Vec::new();
        let total: i64;
        if student_number.is_empty() {
            total = conn.query_row("SELECT COUNT(*) FROM operation_logs", [], |r| r.get(0))?;
            let mut stmt = conn.prepare("SELECT id, student_number, operation_type, operation_detail, step_number, created_at, ip_address FROM operation_logs ORDER BY created_at DESC LIMIT ?1 OFFSET ?2")?;
            let rows = stmt.query_map(params![limit, offset], log_row)?;
            for v in rows {
                out.push(v?);
            }
        } else {
            total = conn.query_row(
                "SELECT COUNT(*) FROM operation_logs WHERE student_number = ?1",
                [&student_number],
                |r| r.get(0),
            )?;
            let mut stmt = conn.prepare("SELECT id, student_number, operation_type, operation_detail, step_number, created_at, ip_address FROM operation_logs WHERE student_number = ?1 ORDER BY created_at DESC LIMIT ?2 OFFSET ?3")?;
            let rows = stmt.query_map(params![student_number, limit, offset], log_row)?;
            for v in rows {
                out.push(v?);
            }
        }
        Ok((out, total))
    })();
    match res {
        Ok((logs, total)) => ok_msg(
            json!({"logs": logs, "total": total, "limit": limit, "offset": offset}),
            Some(&format!("获取了 {} 条操作日志", logs.len())),
        ),
        Err(e) => server_error(format!("获取操作日志失败: {}", e)),
    }
}

fn log_row(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": r.get::<_, i64>(0)?,
        "studentNumber": r.get::<_, Option<String>>(1)?,
        "operationType": r.get::<_, Option<String>>(2)?,
        "operationDetail": r.get::<_, Option<String>>(3)?,
        "stepNumber": r.get::<_, Option<i64>>(4)?,
        "createdAt": r.get::<_, Option<String>>(5)?,
        "ipAddress": r.get::<_, Option<String>>(6)?,
    }))
}