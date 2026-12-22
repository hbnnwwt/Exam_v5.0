use crate::resp::now_iso;
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// 默认页脚版权文案（含软件著作权登记信息：研究生复试管理系统 V1.0 · 登记号 2026SR1230722）
pub const DEFAULT_FOOTER_COPYRIGHT: &str =
    "版权所有 © 2026 北京石油化工学院 | 研究生复试管理系统 V1.0 | 软著登记号：2026SR1230722";
/// 旧版默认页脚文案（用于旧数据库自动迁移）
pub const LEGACY_FOOTER_COPYRIGHT: &str = "版权所有 © 2026 北京石油化工学院";

#[allow(dead_code)]
pub struct AppState {
    pub db: Mutex<Connection>,
    /// 数据目录（数据库、上传图片、备份、AI 配置）
    pub data_dir: PathBuf,
    pub uploads_dir: PathBuf,
    pub thumbs_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub config_file: PathBuf,
    pub http: reqwest::Client,
}

impl AppState {
    pub fn new(data_dir: PathBuf, conn: Connection) -> Self {
        let uploads_dir = data_dir.join("uploads");
        let thumbs_dir = uploads_dir.join("thumbs");
        let backups_dir = data_dir.join("backups");
        let config_file = data_dir.join("ai_providers.json");
        let _ = std::fs::create_dir_all(&uploads_dir);
        let _ = std::fs::create_dir_all(&thumbs_dir);
        let _ = std::fs::create_dir_all(&backups_dir);
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(130))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        AppState {
            db: Mutex::new(conn),
            data_dir,
            uploads_dir,
            thumbs_dir,
            backups_dir,
            config_file,
            http,
        }
    }

    pub fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// 记录一条操作日志（失败不影响主流程）
pub fn log_operation(
    state: &AppState,
    student_number: Option<&str>,
    operation_type: &str,
    operation_detail: Option<&str>,
    step_number: Option<i64>,
    ip_address: Option<&str>,
) {
    let conn = state.conn();
    let _ = conn.execute(
        "INSERT INTO operation_logs (student_number, operation_type, operation_detail, step_number, created_at, ip_address)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            student_number,
            operation_type,
            operation_detail,
            step_number,
            now_iso(),
            ip_address
        ],
    );
}

/// 确保必要的数据目录存在
pub fn ensure_dirs(data_dir: &Path) {
    let _ = std::fs::create_dir_all(data_dir);
    let _ = std::fs::create_dir_all(data_dir.join("uploads"));
    let _ = std::fs::create_dir_all(data_dir.join("uploads").join("thumbs"));
    let _ = std::fs::create_dir_all(data_dir.join("backups"));
}

/// 打开（或创建）数据库并初始化表结构与默认数据
pub fn open_db(db_path: &Path) -> rusqlite::Result<Connection> {
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let conn = Connection::open(db_path)?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    init_schema(&conn)?;
    Ok(conn)
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> bool {
    let sql = format!("PRAGMA table_info({})", table);
    if let Ok(mut stmt) = conn.prepare(&sql) {
        if let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(1)) {
            for r in rows.flatten() {
                if r == column {
                    return true;
                }
            }
        }
    }
    false
}

fn add_column_if_missing(conn: &Connection, table: &str, column: &str, ddl: &str) {
    if !column_exists(conn, table, column) {
        let sql = format!("ALTER TABLE {} ADD COLUMN {}", table, ddl);
        let _ = conn.execute(&sql, []);
    }
}

pub fn init_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        r#"
CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY, attribute TEXT UNIQUE, value TEXT, created_at TEXT DEFAULT CURRENT_TIMESTAMP, updated_at TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS exam_steps (id INTEGER PRIMARY KEY AUTOINCREMENT, step_number INTEGER NOT NULL UNIQUE, title TEXT NOT NULL, description TEXT NOT NULL, duration INTEGER NOT NULL, step_type TEXT NOT NULL, is_active BOOLEAN DEFAULT 1, created_at TEXT DEFAULT CURRENT_TIMESTAMP, updated_at TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS step_contents (id INTEGER PRIMARY KEY AUTOINCREMENT, step_number INTEGER NOT NULL, content_type TEXT NOT NULL, content_html TEXT NOT NULL, is_active BOOLEAN DEFAULT 1, created_at TEXT DEFAULT CURRENT_TIMESTAMP, updated_at TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS students (id INTEGER PRIMARY KEY AUTOINCREMENT, student_number TEXT UNIQUE, name TEXT NOT NULL DEFAULT '', current_step INTEGER DEFAULT 1, exam_status TEXT DEFAULT 'ready', step_data TEXT, start_time TEXT, end_time TEXT, total_duration INTEGER, translation_question_id INTEGER, professional_question_id INTEGER, translation_question TEXT, professional_question TEXT, professional_subject TEXT, created_at TEXT DEFAULT CURRENT_TIMESTAMP, updated_at TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS exam_records (id INTEGER PRIMARY KEY AUTOINCREMENT, student_id INTEGER, student_number TEXT, current_step INTEGER DEFAULT 1, current_step_remaining_time INTEGER DEFAULT 0, translation_question_id INTEGER, professional_question_id INTEGER, used_question_ids TEXT, exam_status TEXT DEFAULT 'pending', created_at TEXT DEFAULT CURRENT_TIMESTAMP, updated_at TEXT DEFAULT CURRENT_TIMESTAMP, exam_date TEXT, total_score REAL, status TEXT DEFAULT 'pending');
CREATE TABLE IF NOT EXISTS translation_questions (id INTEGER PRIMARY KEY AUTOINCREMENT, question_index INTEGER, question_data TEXT, difficulty TEXT DEFAULT 'medium', is_used BOOLEAN DEFAULT 0, created_at TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS professional_questions (id INTEGER PRIMARY KEY AUTOINCREMENT, question_index INTEGER, question_data TEXT, difficulty TEXT DEFAULT 'medium', subject TEXT, is_used BOOLEAN DEFAULT 0, created_at TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS subjects (id INTEGER PRIMARY KEY AUTOINCREMENT, code TEXT UNIQUE, name TEXT NOT NULL, description TEXT, is_active BOOLEAN DEFAULT 1, created_at TEXT DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE IF NOT EXISTS operation_logs (id INTEGER PRIMARY KEY AUTOINCREMENT, student_number TEXT, operation_type TEXT, operation_detail TEXT, step_number INTEGER, created_at TEXT DEFAULT CURRENT_TIMESTAMP, ip_address TEXT);
CREATE TABLE IF NOT EXISTS api_keys (id TEXT PRIMARY KEY, api_key TEXT, base_url TEXT, default_model TEXT, is_default INTEGER DEFAULT 0, updated_at TEXT DEFAULT CURRENT_TIMESTAMP, created_at TEXT DEFAULT CURRENT_TIMESTAMP);
"#,
    )?;

    // 字段自动迁移（兼容旧库）
    add_column_if_missing(conn, "students", "translation_question_id", "translation_question_id INTEGER");
    add_column_if_missing(conn, "students", "professional_question_id", "professional_question_id INTEGER");
    add_column_if_missing(conn, "students", "translation_question", "translation_question TEXT");
    add_column_if_missing(conn, "students", "professional_question", "professional_question TEXT");
    add_column_if_missing(conn, "students", "professional_subject", "professional_subject TEXT");
    add_column_if_missing(conn, "students", "step_data", "step_data TEXT");
    add_column_if_missing(conn, "students", "start_time", "start_time TEXT");
    add_column_if_missing(conn, "students", "end_time", "end_time TEXT");
    add_column_if_missing(conn, "students", "total_duration", "total_duration INTEGER");

    add_column_if_missing(conn, "exam_records", "completed_at", "completed_at TEXT");
    add_column_if_missing(conn, "exam_records", "current_step_remaining_time", "current_step_remaining_time INTEGER DEFAULT 0");
    add_column_if_missing(conn, "exam_records", "translation_question_id", "translation_question_id INTEGER");
    add_column_if_missing(conn, "exam_records", "professional_question_id", "professional_question_id INTEGER");
    add_column_if_missing(conn, "exam_records", "used_question_ids", "used_question_ids TEXT");
    add_column_if_missing(conn, "exam_records", "translation_question", "translation_question TEXT");
    add_column_if_missing(conn, "exam_records", "professional_question", "professional_question TEXT");

    add_column_if_missing(conn, "api_keys", "name", "name TEXT");
    add_column_if_missing(conn, "api_keys", "api_format", "api_format TEXT");

    // 默认考试步骤（来自原 init_db.py）
    let default_steps: [(i64, &str, &str, i64, &str); 6] = [
        (1, "中文自我介绍", "", 60, "introduction"),
        (2, "英文自我介绍", "进行简短的英文自我介绍", 60, "introduction"),
        (3, "英文翻译", "阅读并翻译一段英文材料", 240, "translation"),
        (4, "专业问题", "回答专业相关问题", 300, "professional"),
        (5, "综合问答", "考官将针对考生的个人陈述、研究计划、专业能力等方面进行提问。\n⏰本环节无时间限制，由考官自由掌握时间", 540, "introduction"),
        (6, "考试结束", "面试结束", 0, "completion"),
    ];
    for (n, title, desc, dur, stype) in default_steps {
        conn.execute(
            "INSERT OR IGNORE INTO exam_steps (step_number, title, description, duration, step_type) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![n, title, desc, dur, stype],
        )?;
    }

    // 默认系统设置
    for (attr, value) in [
        ("header_title", "北京石油化工学院研究生复试"),
        ("footer_copyright", DEFAULT_FOOTER_COPYRIGHT),
    ] {
        conn.execute(
            "INSERT OR IGNORE INTO settings (attribute, value) VALUES (?1, ?2)",
            params![attr, value],
        )?;
    }
    // 旧库页脚迁移：仅当仍是旧默认文案时，更新为带软著信息的默认文案（用户自定义的不动）
    let _ = conn.execute(
        "UPDATE settings SET value = ?1, updated_at = CURRENT_TIMESTAMP WHERE attribute = 'footer_copyright' AND value = ?2",
        params![DEFAULT_FOOTER_COPYRIGHT, LEGACY_FOOTER_COPYRIGHT],
    );

    // 默认科目（仅在科目表为空时写入）
    let subject_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM subjects", [], |r| r.get(0))
        .unwrap_or(0);
    if subject_count == 0 {
        let defaults: [(&str, &str, &str); 5] = [
            ("computer_science", "计算机科学", "计算机科学与技术相关题目"),
            ("data_structure", "数据结构", "数据结构相关题目"),
            ("ai_introduction", "人工智能导论", "人工智能导论相关题目"),
            ("accounting", "会计学", "会计学相关题目"),
            ("marketing", "市场营销", "市场营销相关题目"),
        ];
        for (code, name, desc) in defaults {
            let _ = conn.execute(
                "INSERT OR IGNORE INTO subjects (code, name, description, is_active, created_at) VALUES (?1, ?2, ?3, 1, ?4)",
                params![code, name, desc, now_iso()],
            );
        }
    }

    Ok(())
}