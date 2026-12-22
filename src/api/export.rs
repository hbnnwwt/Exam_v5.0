//! 导出接口（/export-api/*）：预览、学生数据、CSV、统计、完整数据包、HTML、PDF
use super::SharedState;
use crate::resp::{now_iso, ok_msg, server_error};
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use serde_json::{json, Value};
use std::collections::HashMap;

#[allow(dead_code)]
pub struct StudentExport {
    pub raw: Value,
}

fn subject_map(state: &SharedState) -> HashMap<String, String> {
    let conn = state.conn();
    let mut map = HashMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT code, name FROM subjects") {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            for (k, v) in rows.flatten() {
                map.insert(k, v);
            }
        }
    }
    map
}

fn step_name(step: Option<i64>) -> String {
    match step.unwrap_or(0) {
        1 => "中文自我介绍".into(),
        2 => "英文自我介绍".into(),
        3 => "英文翻译".into(),
        4 => "专业问题".into(),
        5 => "综合问答".into(),
        6 => "考试结束".into(),
        n => format!("步骤{}", n),
    }
}

fn status_name(s: &str) -> String {
    match s {
        "ready" => "准备中".into(),
        "in_progress" => "进行中".into(),
        "completed" => "已完成".into(),
        "paused" => "暂停".into(),
        other => other.to_string(),
    }
}

fn format_time(s: Option<&str>) -> Option<String> {
    let s = s?;
    if s.trim().is_empty() {
        return None;
    }
    match crate::resp::parse_dt(s) {
        Some(dt) => Some(dt.format("%Y-%m-%d %H:%M:%S").to_string()),
        None => Some(s.to_string()),
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

struct RawStudent {
    student_number: Option<String>,
    name: Option<String>,
    current_step: Option<i64>,
    exam_status: Option<String>,
    translation_question: Option<String>,
    translation_question_id: Option<i64>,
    professional_question: Option<String>,
    professional_question_id: Option<i64>,
    professional_subject: Option<String>,
    start_time: Option<String>,
    end_time: Option<String>,
    total_duration: Option<i64>,
    created_at: Option<String>,
    record_status: Option<String>,
    record_created_at: Option<String>,
}

fn fetch_students(state: &SharedState) -> Result<Vec<RawStudent>, rusqlite::Error> {
    let conn = state.conn();
    let mut stmt = conn.prepare(
        r#"
        SELECT
            s.student_number, s.name, s.current_step, s.exam_status,
            s.translation_question, s.translation_question_id,
            s.professional_question, s.professional_question_id,
            s.professional_subject, s.start_time, s.end_time, s.total_duration, s.created_at,
            (SELECT exam_status FROM exam_records WHERE student_number = s.student_number ORDER BY created_at DESC LIMIT 1) as record_status,
            (SELECT created_at FROM exam_records WHERE student_number = s.student_number ORDER BY created_at ASC LIMIT 1) as record_created_at
        FROM students s
        ORDER BY CAST(s.student_number AS INTEGER)
        "#,
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(RawStudent {
            student_number: r.get(0)?,
            name: r.get(1)?,
            current_step: r.get(2)?,
            exam_status: r.get(3)?,
            translation_question: r.get(4)?,
            translation_question_id: r.get(5)?,
            professional_question: r.get(6)?,
            professional_question_id: r.get(7)?,
            professional_subject: r.get(8)?,
            start_time: r.get(9)?,
            end_time: r.get(10)?,
            total_duration: r.get(11)?,
            created_at: r.get(12)?,
            record_status: r.get(13)?,
            record_created_at: r.get(14)?,
        })
    })?;
    rows.collect()
}

fn fetch_question_maps(
    state: &SharedState,
) -> (HashMap<i64, (Option<i64>, Option<String>)>, HashMap<i64, (Option<i64>, Option<String>, Option<String>)>) {
    let conn = state.conn();
    let mut tq = HashMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT id, question_index, question_data FROM translation_questions") {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, (r.get::<_, Option<i64>>(1)?, r.get::<_, Option<String>>(2)?)))
        }) {
            for (id, v) in rows.flatten() {
                tq.insert(id, v);
            }
        }
    }
    let mut pq = HashMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT id, question_index, question_data, subject FROM professional_questions") {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                (r.get::<_, Option<i64>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?),
            ))
        }) {
            for (id, v) in rows.flatten() {
                pq.insert(id, v);
            }
        }
    }
    (tq, pq)
}

/// 构建预览用的学生列表（/preview 与 html / pdf 共用）
pub fn build_preview_data(state: &SharedState) -> Result<Vec<Value>, String> {
    let raw_list = fetch_students(state).map_err(|e| e.to_string())?;
    let (tq, pq) = fetch_question_maps(state);
    let smap = subject_map(state);
    let mut out = Vec::new();
    for s in raw_list {
        let mut translation_info = Value::Null;
        if let Some(tid) = s.translation_question_id {
            if let Some((idx, data)) = tq.get(&tid) {
                let content = match &s.translation_question {
                    Some(v) if !v.is_empty() => json!(v),
                    _ => json!(data.clone().unwrap_or_default()),
                };
                translation_info = json!({"questionNumber": idx, "questionContent": content});
            }
        }
        let mut professional_info = Value::Null;
        if let Some(pid) = s.professional_question_id {
            if let Some((idx, data, subj)) = pq.get(&pid) {
                let content = match &s.professional_question {
                    Some(v) if !v.is_empty() => json!(v),
                    _ => json!(data.clone().unwrap_or_default()),
                };
                let subject = match subj {
                    Some(code) => json!(smap.get(code).cloned().unwrap_or_else(|| code.clone())),
                    None => Value::Null,
                };
                professional_info = json!({"questionNumber": idx, "questionContent": content, "subject": subject});
            }
        }
        let duration_minutes = s.total_duration.filter(|d| *d != 0).map(|d| round1(d as f64 / 60.0));
        let effective_start = s.start_time.clone().filter(|v| !v.is_empty()).or(s.record_created_at.clone());
        let start_fmt = format_time(effective_start.as_deref());
        let end_fmt = format_time(s.end_time.as_deref());
        let prof_subject = s.professional_subject.as_ref().map(|code| {
            smap.get(code).cloned().unwrap_or_else(|| code.clone())
        });
        out.push(json!({
            "studentNumber": s.student_number,
            "name": s.name.unwrap_or_default(),
            "currentStep": step_name(s.current_step),
            "examStatus": s.exam_status.clone().unwrap_or_default(),
            "translationInfo": translation_info,
            "professionalInfo": professional_info,
            "professionalSubject": prof_subject,
            "startTime": start_fmt,
            "endTime": end_fmt,
            "durationMinutes": duration_minutes,
            "createdAt": s.created_at,
            "isCompleted": s.record_status.as_deref() == Some("completed"),
        }));
    }
    Ok(out)
}

// ==================== 题目内容解析 ====================

#[allow(dead_code)]
pub enum QPart {
    Txt(String),
    Img { src: String, thumb: Option<String> },
}

/// 返回 (是否套题, 题目组列表)；非套题时只有一组
pub fn parse_question_content(content: &Value) -> (bool, Vec<Vec<QPart>>) {
    let data: Value = match content {
        Value::Null => return (false, vec![]),
        Value::String(s) => {
            let s = s.trim();
            if s.is_empty() {
                return (false, vec![]);
            }
            if s.contains(',') && !s.starts_with('[') {
                let parts: Vec<&str> = s.split(',').collect();
                let mut arr = Vec::new();
                let mut i = 0;
                while i + 1 < parts.len() {
                    arr.push(json!([parts[i].trim(), parts[i + 1].trim()]));
                    i += 2;
                }
                json!(arr)
            } else {
                match serde_json::from_str::<Value>(s) {
                    Ok(v) if v.is_array() => v,
                    _ => json!([["txt", s]]),
                }
            }
        }
        Value::Array(arr) => json!(arr),
        other => other.clone(),
    };

    let to_parts = |arr: &[Value]| -> Vec<QPart> {
        let mut parts = Vec::new();
        for item in arr {
            if let Some(a) = item.as_array() {
                if a.len() >= 2 {
                    let t = a[0].as_str().unwrap_or("");
                    match t {
                        "txt" => parts.push(QPart::Txt(a[1].as_str().map(|s| s.to_string()).unwrap_or_default())),
                        "img" => {
                            let (src, thumb) = match &a[1] {
                                Value::String(s) => (s.clone(), None),
                                Value::Object(o) => {
                                    let src = o.get("src").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                    let thumb = o.get("thumb").and_then(|v| v.as_str()).map(|s| s.to_string());
                                    (src, thumb)
                                }
                                _ => (String::new(), None),
                            };
                            parts.push(QPart::Img { src, thumb });
                        }
                        _ => {}
                    }
                }
            } else if let Some(s) = item.as_str() {
                parts.push(QPart::Txt(s.to_string()));
            }
        }
        parts
    };

    let arr = data.as_array().cloned().unwrap_or_default();
    if let Some(first) = arr.first() {
        if first.is_object() && first.get("content").is_some() {
            let mut sets = Vec::new();
            for item in &arr {
                if let Some(c) = item.get("content").and_then(|v| v.as_array()) {
                    sets.push(to_parts(c));
                }
            }
            return (true, sets);
        }
    }
    (false, vec![to_parts(&arr)])
}

fn resolve_image_path(state: &SharedState, path: &str) -> Option<std::path::PathBuf> {
    if path.starts_with("http://") || path.starts_with("https://") || path.starts_with("data:") {
        return None;
    }
    let rel = if let Some(p) = path.strip_prefix("/uploads/") {
        p.to_string()
    } else if let Some(p) = path.strip_prefix("static/uploads/") {
        p.to_string()
    } else if let Some(p) = path.strip_prefix("uploads/") {
        p.to_string()
    } else if let Some(p) = path.strip_prefix("assets/") {
        p.to_string()
    } else {
        path.trim_start_matches("./").trim_start_matches('/').to_string()
    };
    let full = state.uploads_dir.join(&rel);
    if full.exists() {
        Some(full)
    } else {
        None
    }
}

fn image_to_data_uri(state: &SharedState, path: &str) -> Option<String> {
    if path.starts_with("data:image/") {
        return Some(path.to_string());
    }
    let full = resolve_image_path(state, path)?;
    let bytes = std::fs::read(&full).ok()?;
    let ext = full.extension().and_then(|e| e.to_str()).unwrap_or("png").to_lowercase();
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        _ => "image/png",
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Some(format!("data:{};base64,{}", mime, b64))
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn format_img_html(state: &SharedState, inner: &str, idx: usize) -> String {
    if let Some(uri) = image_to_data_uri(state, inner) {
        format!(
            r#"<div class="question-image-part"><img src="{}" alt="题目图片 {}" style="max-width: 100%; height: auto; border-radius: 4px;"></div>"#,
            uri, idx + 1
        )
    } else if inner.starts_with("http") {
        format!(
            r#"<div class="question-image-part"><img src="{}" alt="题目图片 {}" style="max-width: 100%; height: auto; border-radius: 4px;"></div>"#,
            inner, idx + 1
        )
    } else {
        format!(
            r#"<div class="question-image-part"><div style="padding: 20px; background: #f8d9da; border: 1px solid #f5c6cb; text-align: center; color: #721c24;">图片文件不存在: {}</div></div>"#,
            html_escape(inner)
        )
    }
}

pub fn format_question_content_for_html(state: &SharedState, content: &Value) -> String {
    if content.is_null() || content.as_str().map(|s| s.is_empty()).unwrap_or(false) {
        return "暂无内容".into();
    }
    let (is_set, sets) = parse_question_content(content);
    let mut html = String::new();
    if is_set {
        for (qi, parts) in sets.iter().enumerate() {
            html.push_str(&format!(r#"<div class="question-item"><div class="question-item-title">第{}题</div>"#, qi + 1));
            for (idx, p) in parts.iter().enumerate() {
                match p {
                    QPart::Txt(t) => html.push_str(&format!(r#"<div class="question-text-part">{}</div>"#, t)),
                    QPart::Img { src, .. } => html.push_str(&format_img_html(state, src, idx)),
                }
            }
            html.push_str("</div>");
        }
    } else if let Some(parts) = sets.first() {
        for (idx, p) in parts.iter().enumerate() {
            match p {
                QPart::Txt(t) => html.push_str(&format!(r#"<div class="question-text-part">{}</div>"#, t)),
                QPart::Img { src, .. } => html.push_str(&format_img_html(state, src, idx)),
            }
        }
    }
    if html.is_empty() {
        "暂无内容".into()
    } else {
        html
    }
}

// ==================== 接口实现 ====================

pub async fn preview(State(state): State<SharedState>) -> Response {
    match build_preview_data(&state) {
        Ok(data) => {
            let msg = format!("成功获取{}条学生记录预览", data.len());
            ok_msg(json!(data), Some(&msg))
        }
        Err(e) => server_error(format!("获取预览数据失败: {}", e)),
    }
}

pub async fn students_json(State(state): State<SharedState>) -> Response {
    let raw_list = match fetch_students(&state) {
        Ok(v) => v,
        Err(e) => return server_error(format!("导出学生数据失败: {}", e)),
    };
    let (tq, pq) = fetch_question_maps(&state);
    let smap = subject_map(&state);
    let mut data = Vec::new();
    for s in raw_list {
        let tq_num = s.translation_question_id.and_then(|id| tq.get(&id).and_then(|(idx, _)| *idx));
        let (pq_num, pq_subject) = match s.professional_question_id.and_then(|id| pq.get(&id).cloned()) {
            Some((idx, _, subj)) => (idx, subj),
            None => (None, None),
        };
        let duration_minutes = s.total_duration.filter(|d| *d != 0).map(|d| round1(d as f64 / 60.0));
        let start_fmt = format_time(s.start_time.as_deref());
        let end_fmt = format_time(s.end_time.as_deref());
        let prof_subject = pq_subject
            .as_ref()
            .map(|code| smap.get(code).cloned().unwrap_or_else(|| code.clone()));
        let record_status = match s.record_status.as_deref() {
            Some("completed") => "已完成",
            Some(_) => "未完成",
            None => "无记录",
        };
        data.push(json!({
            "studentNumber": s.student_number,
            "name": s.name.unwrap_or_default(),
            "currentStep": step_name(s.current_step),
            "examStatus": status_name(s.exam_status.as_deref().unwrap_or("")),
            "translationQuestionNumber": tq_num,
            "professionalQuestionNumber": pq_num,
            "professionalSubject": prof_subject,
            "startTime": start_fmt,
            "endTime": end_fmt,
            "durationMinutes": duration_minutes,
            "createdAt": s.created_at,
            "recordStatus": record_status,
        }));
    }
    let msg = format!("成功导出{}条学生记录", data.len());
    ok_msg(json!(data), Some(&msg))
}

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

pub async fn students_csv(State(state): State<SharedState>) -> Response {
    let raw_list = match fetch_students(&state) {
        Ok(v) => v,
        Err(e) => return server_error(format!("导出CSV文件失败: {}", e)),
    };
    let (tq, pq) = fetch_question_maps(&state);
    let smap = subject_map(&state);
    let mut out = String::new();
    out.push_str("学生编号,姓名,当前步骤,考试状态,翻译题目编号,专业题目编号,专业科目,开始时间,结束时间,考试时长(分钟),创建时间,记录状态\r\n");
    for s in raw_list {
        let tq_num = s.translation_question_id.and_then(|id| tq.get(&id).and_then(|(idx, _)| *idx));
        let (pq_num, pq_subject) = match s.professional_question_id.and_then(|id| pq.get(&id).cloned()) {
            Some((idx, _, subj)) => (idx, subj),
            None => (None, None),
        };
        let prof_subject = pq_subject
            .as_ref()
            .map(|code| smap.get(code).cloned().unwrap_or_else(|| code.clone()))
            .unwrap_or_default();
        let duration_minutes = s.total_duration.filter(|d| *d != 0).map(|d| round1(d as f64 / 60.0));
        let record_status = match s.record_status.as_deref() {
            Some("completed") => "已完成",
            Some(_) => "未完成",
            None => "无记录",
        };
        let row = vec![
            s.student_number.unwrap_or_default(),
            s.name.unwrap_or_default(),
            step_name(s.current_step),
            status_name(s.exam_status.as_deref().unwrap_or("")),
            tq_num.map(|v| v.to_string()).unwrap_or_default(),
            pq_num.map(|v| v.to_string()).unwrap_or_default(),
            prof_subject,
            format_time(s.start_time.as_deref()).unwrap_or_default(),
            format_time(s.end_time.as_deref()).unwrap_or_default(),
            duration_minutes.map(|v| v.to_string()).unwrap_or_default(),
            s.created_at.unwrap_or_default(),
            record_status.to_string(),
        ];
        let line: Vec<String> = row.iter().map(|f| csv_escape(f)).collect();
        out.push_str(&line.join(","));
        out.push_str("\r\n");
    }
    let fname = format!("exam_export_{}.csv", chrono::Local::now().format("%Y%m%d_%H%M%S"));
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/csv; charset=utf-8")
        .header(header::CONTENT_DISPOSITION, format!("attachment; filename={}", fname))
        .body(axum::body::Body::from(out))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub async fn statistics(State(state): State<SharedState>) -> Response {
    let smap = subject_map(&state);
    let conn = state.conn();
    let res: Result<Value, rusqlite::Error> = (|| {
        let total_students: i64 = conn.query_row("SELECT COUNT(*) FROM students", [], |r| r.get(0))?;
        let completed_exams: i64 = conn.query_row("SELECT COUNT(*) FROM exam_records WHERE exam_status = 'completed'", [], |r| r.get(0))?;
        let mut subject_stats = Vec::new();
        let mut stmt = conn.prepare(
            "SELECT professional_subject, COUNT(*) as count FROM students WHERE professional_subject IS NOT NULL AND professional_subject != '' GROUP BY professional_subject",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for (subj, count) in rows.flatten() {
            let name = smap.get(&subj).cloned().unwrap_or_else(|| subj.clone());
            subject_stats.push(json!({"subject": subj, "subjectName": name, "count": count}));
        }
        let mut step_dist = Vec::new();
        let mut stmt2 = conn.prepare("SELECT current_step, COUNT(*) FROM students GROUP BY current_step ORDER BY current_step")?;
        let rows2 = stmt2.query_map([], |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, i64>(1)?)))?;
        for (step, count) in rows2.flatten() {
            step_dist.push(json!({"step": step, "stepName": step_name(step), "count": count}));
        }
        let (avg, min, max): (Option<f64>, Option<f64>, Option<f64>) = conn.query_row(
            "SELECT AVG(total_duration), MIN(total_duration), MAX(total_duration) FROM students WHERE total_duration IS NOT NULL AND total_duration > 0",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok(json!({
            "summary": {"totalStudents": total_students, "completedExams": completed_exams, "subjectStats": subject_stats},
            "stepDistribution": step_dist,
            "durationStats": {
                "averageMinutes": avg.map(|v| round1(v / 60.0)).unwrap_or(0.0),
                "minMinutes": min.map(|v| round1(v / 60.0)).unwrap_or(0.0),
                "maxMinutes": max.map(|v| round1(v / 60.0)).unwrap_or(0.0),
            },
            "exportTime": now_iso()
        }))
    })();
    match res {
        Ok(v) => ok_msg(v, Some("统计信息导出成功")),
        Err(e) => server_error(format!("导出统计信息失败: {}", e)),
    }
}

pub async fn bundle(State(state): State<SharedState>) -> Response {
    let conn = state.conn();
    let res: Result<Value, rusqlite::Error> = (|| {
        let mut students = Vec::new();
        {
            let mut stmt = conn.prepare(
                "SELECT s.id, s.student_number, s.name, s.current_step, s.exam_status, s.translation_question,
                        s.translation_question_id, s.professional_question, s.professional_question_id,
                        s.professional_subject, s.start_time, s.end_time, s.total_duration, s.created_at,
                        er.exam_status as record_status, er.created_at as record_created_at
                 FROM students s LEFT JOIN exam_records er ON s.student_number = er.student_number
                 ORDER BY CAST(s.student_number AS INTEGER)",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?, "student_number": r.get::<_, Option<String>>(1)?, "name": r.get::<_, Option<String>>(2)?,
                    "current_step": r.get::<_, Option<i64>>(3)?, "exam_status": r.get::<_, Option<String>>(4)?,
                    "translation_question": r.get::<_, Option<String>>(5)?, "translation_question_id": r.get::<_, Option<i64>>(6)?,
                    "professional_question": r.get::<_, Option<String>>(7)?, "professional_question_id": r.get::<_, Option<i64>>(8)?,
                    "professional_subject": r.get::<_, Option<String>>(9)?, "start_time": r.get::<_, Option<String>>(10)?,
                    "end_time": r.get::<_, Option<String>>(11)?, "total_duration": r.get::<_, Option<i64>>(12)?,
                    "created_at": r.get::<_, Option<String>>(13)?, "record_status": r.get::<_, Option<String>>(14)?,
                    "record_created_at": r.get::<_, Option<String>>(15)?,
                }))
            })?;
            for v in rows {
                students.push(v?);
            }
        }
        let mut tq = Vec::new();
        {
            let mut stmt = conn.prepare("SELECT id, question_index, question_data, created_at FROM translation_questions ORDER BY question_index")?;
            let rows = stmt.query_map([], |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "question_index": r.get::<_, Option<i64>>(1)?, "question_data": r.get::<_, Option<String>>(2)?, "created_at": r.get::<_, Option<String>>(3)?}))
            })?;
            for v in rows { tq.push(v?); }
        }
        let mut pq = Vec::new();
        {
            let mut stmt = conn.prepare("SELECT id, question_index, question_data, difficulty, subject, created_at FROM professional_questions ORDER BY subject, question_index")?;
            let rows = stmt.query_map([], |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "question_index": r.get::<_, Option<i64>>(1)?, "question_data": r.get::<_, Option<String>>(2)?, "difficulty": r.get::<_, Option<String>>(3)?, "subject": r.get::<_, Option<String>>(4)?, "created_at": r.get::<_, Option<String>>(5)?}))
            })?;
            for v in rows { pq.push(v?); }
        }
        let mut subjects = Vec::new();
        {
            let mut stmt = conn.prepare("SELECT id, code, name, description, is_active, created_at FROM subjects ORDER BY code")?;
            let rows = stmt.query_map([], |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "code": r.get::<_, Option<String>>(1)?, "name": r.get::<_, Option<String>>(2)?, "description": r.get::<_, Option<String>>(3)?, "is_active": r.get::<_, Option<i64>>(4)?, "created_at": r.get::<_, Option<String>>(5)?}))
            })?;
            for v in rows { subjects.push(v?); }
        }
        let mut records = Vec::new();
        {
            let mut stmt = conn.prepare("SELECT id, student_number, exam_status, created_at FROM exam_records ORDER BY created_at DESC")?;
            let rows = stmt.query_map([], |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "student_number": r.get::<_, Option<String>>(1)?, "exam_status": r.get::<_, Option<String>>(2)?, "created_at": r.get::<_, Option<String>>(3)?}))
            })?;
            for v in rows { records.push(v?); }
        }
        let completed = records.iter().filter(|r| r.get("exam_status").and_then(|v| v.as_str()) == Some("completed")).count();
        Ok(json!({
            "exportTime": now_iso(),
            "summary": {
                "totalStudents": students.len(), "completedExams": completed,
                "translationQuestions": tq.len(), "professionalQuestions": pq.len(),
                "subjects": subjects.len(), "examRecords": records.len()
            },
            "students": students, "translationQuestions": tq, "professionalQuestions": pq,
            "subjects": subjects, "examRecords": records
        }))
    })();
    match res {
        Ok(v) => ok_msg(v, Some("完整数据导出成功")),
        Err(e) => server_error(format!("导出完整数据失败: {}", e)),
    }
}

fn subject_stats_html(students: &[Value]) -> String {
    let mut counts: Vec<(String, i64)> = Vec::new();
    for s in students {
        if let Some(subj) = s.get("professionalSubject").and_then(|v| v.as_str()) {
            if subj.is_empty() {
                continue;
            }
            if let Some(e) = counts.iter_mut().find(|(k, _)| k == subj) {
                e.1 += 1;
            } else {
                counts.push((subj.to_string(), 1));
            }
        }
    }
    if counts.is_empty() {
        return "<p>暂无专业科目数据</p>".into();
    }
    let mut html = String::from(r#"<div class="subject-grid">"#);
    for (name, count) in counts {
        html.push_str(&format!(
            r#"<div class="subject-item"><span class="subject-name">{}</span><span class="subject-count">{}人</span></div>"#,
            name, count
        ));
    }
    html.push_str("</div>");
    html
}

pub async fn export_html(State(state): State<SharedState>) -> Response {
    let students = match build_preview_data(&state) {
        Ok(v) => v,
        Err(e) => return server_error(format!("导出HTML失败: {}", e)),
    };
    let now = chrono::Local::now();
    let total = students.len();
    let completed = students.iter().filter(|s| s.get("isCompleted").and_then(|v| v.as_bool()) == Some(true)).count();
    let rate = if total > 0 { round1(completed as f64 / total as f64 * 100.0) } else { 0.0 };
    let subject_html = subject_stats_html(&students);

    let mut html = format!(
        r#"<!DOCTYPE html>
<html lang="zh-CN">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>研究生复试考试记录 - {date}</title>
    <style>
        body {{ font-family: 'Microsoft YaHei', Arial, sans-serif; margin: 20px; line-height: 1.6; color: #333; }}
        .header {{ text-align: center; margin-bottom: 30px; border-bottom: 2px solid #007bff; padding-bottom: 20px; }}
        .header h1 {{ color: #007bff; margin: 0; font-size: 28px; }}
        .header .subtitle {{ color: #666; margin-top: 10px; font-size: 16px; }}
        .summary {{ background: #f8f9fa; padding: 15px; border-radius: 8px; margin-bottom: 30px; }}
        .summary h3 {{ margin: 0 0 10px 0; color: #007bff; }}
        .student-record {{ border: 1px solid #dee2e6; border-radius: 8px; margin-bottom: 20px; overflow: hidden; }}
        .student-header {{ background: #007bff; color: white; padding: 15px; font-weight: bold; font-size: 18px; }}
        .student-content {{ padding: 20px; }}
        .info-grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 15px; margin-bottom: 20px; }}
        .info-item {{ display: flex; flex-direction: column; }}
        .info-label {{ font-weight: bold; color: #666; margin-bottom: 5px; }}
        .info-value {{ color: #333; }}
        .question-section {{ margin-top: 20px; padding: 15px; background: #f8f9fa; border-radius: 6px; }}
        .question-title {{ font-weight: bold; color: #007bff; margin-bottom: 10px; }}
        .question-content {{ background: white; padding: 10px; border-radius: 4px; border-left: 4px solid #007bff; margin-top: 10px; }}
        .question-text-part {{ margin-bottom: 10px; line-height: 1.5; }}
        .question-image-part {{ margin-bottom: 10px; text-align: center; }}
        .question-image-part img {{ max-width: 100%; height: auto; border-radius: 4px; box-shadow: 0 2px 4px rgba(0,0,0,0.1); }}
        .question-item {{ margin-bottom: 15px; padding: 10px; background: white; border-radius: 4px; border-left: 3px solid #28a745; }}
        .question-item-title {{ font-weight: bold; color: #007bff; margin-bottom: 8px; font-size: 14px; }}
        .subject-stats {{ margin-top: 15px; }}
        .subject-grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 10px; margin-top: 10px; }}
        .subject-item {{ background: white; padding: 10px; border-radius: 4px; border-left: 4px solid #28a745; display: flex; justify-content: space-between; align-items: center; }}
        .subject-name {{ font-weight: 500; color: #333; }}
        .subject-count {{ font-weight: bold; color: #28a745; }}
        .status-badge {{ padding: 4px 8px; border-radius: 4px; font-size: 12px; font-weight: 500; }}
        .status-completed {{ background: #d4edda; color: #155724; }}
        .status-ready {{ background: #fff3cd; color: #856404; }}
        .footer {{ text-align: center; margin-top: 40px; padding-top: 20px; border-top: 1px solid #dee2e6; color: #666; font-size: 14px; }}
        @media print {{ body {{ margin: 0; }} .student-record {{ page-break-inside: avoid; }} }}
    </style>
</head>
<body>
    <div class="header">
        <h1>研究生复试考试记录</h1>
        <div class="subtitle">导出时间: {export_time}</div>
    </div>
    <div class="summary">
        <h3>考试概况</h3>
        <p>总计学生数: {total} 人 | 已完成考试: {completed} 人 | 完成率: {rate}%</p>
        <h4>专业科目分布</h4>
        <div class="subject-stats">
            {subject_html}
        </div>
    </div>
"#,
        date = now.format("%Y-%m-%d"),
        export_time = now.format("%Y年%m月%d日 %H:%M:%S"),
        total = total,
        completed = completed,
        rate = rate,
        subject_html = subject_html
    );

    for s in &students {
        let is_completed = s.get("isCompleted").and_then(|v| v.as_bool()).unwrap_or(false);
        let status_class = if is_completed { "status-completed" } else { "status-ready" };
        let status_text = if is_completed { "已完成" } else { "未完成" };
        let num = s.get("studentNumber").and_then(|v| v.as_str()).unwrap_or("");
        let name = s.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let name_part = if name.is_empty() { String::new() } else { format!(" - {}", name) };
        html.push_str(&format!(
            r#"
    <div class="student-record">
        <div class="student-header">
            学生编号: {num} {name_part}
            <span class="status-badge {status_class}" style="float: right;">{status_text}</span>
        </div>
        <div class="student-content">
            <div class="info-grid">
                <div class="info-item"><div class="info-label">当前步骤</div><div class="info-value">{step}</div></div>
                <div class="info-item"><div class="info-label">考试状态</div><div class="info-value">{status}</div></div>
                <div class="info-item"><div class="info-label">开始时间</div><div class="info-value">{start}</div></div>
                <div class="info-item"><div class="info-label">结束时间</div><div class="info-value">{end}</div></div>
                <div class="info-item"><div class="info-label">考试时长</div><div class="info-value">{dur}</div></div>
                <div class="info-item"><div class="info-label">专业科目</div><div class="info-value">{subject}</div></div>
            </div>
"#,
            num = num,
            name_part = name_part,
            status_class = status_class,
            status_text = status_text,
            step = s.get("currentStep").and_then(|v| v.as_str()).unwrap_or(""),
            status = s.get("examStatus").and_then(|v| v.as_str()).unwrap_or(""),
            start = s.get("startTime").and_then(|v| v.as_str()).unwrap_or("未开始"),
            end = s.get("endTime").and_then(|v| v.as_str()).unwrap_or("未结束"),
            dur = s
                .get("durationMinutes")
                .and_then(|v| v.as_f64())
                .map(|d| format!("{}分钟", d))
                .unwrap_or_else(|| "未计时".into()),
            subject = s.get("professionalSubject").and_then(|v| v.as_str()).unwrap_or("未选择"),
        ));

        if let Some(ti) = s.get("translationInfo").filter(|v| v.is_object()) {
            let content = ti.get("questionContent").cloned().unwrap_or(Value::Null);
            let formatted = format_question_content_for_html(&state, &content);
            html.push_str(&format!(
                r#"
            <div class="question-section">
                <div class="question-title">英文翻译题目 (题目编号: {})</div>
                <div class="question-content">{}</div>
            </div>
"#,
                ti.get("questionNumber").and_then(|v| v.as_i64()).unwrap_or(0),
                formatted
            ));
        }
        if let Some(pi) = s.get("professionalInfo").filter(|v| v.is_object()) {
            let content = pi.get("questionContent").cloned().unwrap_or(Value::Null);
            let formatted = format_question_content_for_html(&state, &content);
            html.push_str(&format!(
                r#"
            <div class="question-section">
                <div class="question-title">专业问题 (题目编号: {})</div>
                <div class="question-content">{}</div>
            </div>
"#,
                pi.get("questionNumber").and_then(|v| v.as_i64()).unwrap_or(0),
                formatted
            ));
        }
        html.push_str("\n        </div>\n    </div>\n");
    }

    html.push_str(&format!(
        r#"
    <div class="footer">
        <p>北京石油化工学院 | 研究生复试管理系统 V1.0 | 软著登记号：2026SR1230722 | 生成时间: {}</p>
    </div>
</body>
</html>
"#,
        now.format("%Y-%m-%d %H:%M:%S")
    ));

    let fname = format!("exam_records_{}.html", now.format("%Y%m%d_%H%M%S"));
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::CONTENT_DISPOSITION, format!("attachment; filename={}", fname))
        .body(axum::body::Body::from(html))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub async fn export_pdf(State(state): State<SharedState>) -> Response {
    let students = match build_preview_data(&state) {
        Ok(v) => v,
        Err(e) => return server_error(format!("导出PDF失败: {}", e)),
    };
    match crate::pdf::render_exam_report(&state, &students) {
        Ok(bytes) => {
            let fname = format!("exam_records_{}.pdf", chrono::Local::now().format("%Y%m%d_%H%M%S"));
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "application/pdf")
                .header(header::CONTENT_DISPOSITION, format!("attachment; filename={}", fname))
                .body(axum::body::Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        Err(e) => server_error(format!("导出PDF失败: {}", e)),
    }
}

