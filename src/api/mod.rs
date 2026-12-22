pub mod ai;
pub mod editor;
pub mod exam_config;
pub mod exam_flow;
pub mod exam_questions;
pub mod export;
pub mod students;
pub mod update;
pub mod upload;

use crate::embed::{BackendAssets, DistAssets, DocsAssets};
use crate::state::AppState;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::Router;
use rust_embed::RustEmbed;
use std::sync::Arc;

pub type SharedState = Arc<AppState>;

fn embed_response<T: RustEmbed>(path: &str) -> Option<Response> {
    let file = T::get(path)?;
    let mime = mime_guess::from_path(path).first_raw().unwrap_or("application/octet-stream");
    let mut resp = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .body(Body::from(file.data.into_owned()))
        .ok()?;
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=3600"),
    );
    Some(resp)
}

/// /uploads/* —— 运行目录下的上传图片
pub async fn serve_uploads(
    State(state): State<SharedState>,
    Path(path): Path<String>,
) -> Response {
    if path.contains("..") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let full = state.uploads_dir.join(&path);
    match tokio::fs::read(&full).await {
        Ok(bytes) => {
            let mime = mime_guess::from_path(&full)
                .first_raw()
                .unwrap_or("application/octet-stream");
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .header(header::CACHE_CONTROL, "public, max-age=86400")
                .body(Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn serve_docs(Path(path): Path<String>) -> Response {
    let path = path.trim_start_matches('/');
    let path = if path.is_empty() { "index.html".to_string() } else { path.to_string() };
    embed_response::<DocsAssets>(&path)
        .unwrap_or_else(|| (StatusCode::NOT_FOUND, "Not Found").into_response())
}

pub async fn serve_docs_root() -> Response {
    embed_response::<DocsAssets>("index.html")
        .unwrap_or_else(|| (StatusCode::NOT_FOUND, "Not Found").into_response())
}

pub async fn serve_backend_assets(Path(path): Path<String>) -> Response {
    embed_response::<BackendAssets>(path.trim_start_matches('/'))
        .unwrap_or_else(|| (StatusCode::NOT_FOUND, "Not Found").into_response())
}

/// 前端静态资源 + SPA 路由回退
pub async fn serve_spa(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/")
        || path.starts_with("exam-api/")
        || path.starts_with("export-api/")
        || path.starts_with("backup-api/")
        || path == "api"
        || path == "exam-api"
        || path == "export-api"
        || path == "backup-api"
    {
        return (
            StatusCode::NOT_FOUND,
            axum::Json(serde_json::json!({"success": false, "error": "Not found"})),
        )
            .into_response();
    }
    if !path.is_empty() && !path.ends_with('/') {
        if let Some(resp) = embed_response::<DistAssets>(path) {
            return resp;
        }
    }
    match embed_response::<DistAssets>("index.html") {
        Some(mut resp) => {
            resp.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
            resp
        }
        None => (StatusCode::NOT_FOUND, "Frontend not built").into_response(),
    }
}

pub fn build_router(state: SharedState) -> Router {
    Router::new()
        // ---------- 考试系统 ----------
        .route("/exam-api/test", get(exam_flow::test_route))
        .route("/exam-api/health", get(exam_config::health))
        .route("/exam-api/info", get(exam_config::info))
        .route("/exam-api/students/max-number", get(students::max_number))
        .route("/exam-api/students/next", post(students::next_student))
        .route("/exam-api/students", get(students::list_students).post(students::create_student))
        .route(
            "/exam-api/students/{student_number}",
            get(students::get_student)
                .put(students::update_student)
                .delete(students::delete_student),
        )
        .route("/exam-api/questions/{question_type}", get(exam_questions::list_questions))
        .route(
            "/exam-api/questions/{question_type}/random",
            get(exam_questions::random_question),
        )
        .route(
            "/exam-api/questions/{question_type}/used",
            get(exam_questions::used_questions),
        )
        .route(
            "/exam-api/questions/{question_type}/available",
            get(exam_questions::available_questions),
        )
        .route(
            "/exam-api/questions/{question_type}/id/{question_id}",
            get(exam_questions::question_by_id),
        )
        .route(
            "/exam-api/questions/{question_type}/{question_index}",
            get(exam_questions::question_by_index),
        )
        .route("/exam-api/questions/subjects", get(exam_questions::question_subjects))
        .route("/exam-api/current-student", get(exam_flow::current_student))
        .route("/exam-api/start", post(exam_flow::start_exam))
        .route("/exam-api/update-step", post(exam_flow::update_step))
        .route("/exam-api/complete", post(exam_flow::complete_exam))
        .route("/exam-api/reset", post(exam_flow::reset_exam))
        .route("/exam-api/clear-all-data", get(exam_flow::clear_all_data))
        .route("/exam-api/progress/save", post(exam_flow::save_progress))
        .route("/exam-api/progress/load", get(exam_flow::load_progress))
        .route("/exam-api/operation-logs", get(exam_flow::operation_logs))
        .route("/exam-api/stats/overview", get(exam_config::stats_overview))
        .route(
            "/exam-api/statistics/questions",
            get(exam_config::statistics_questions),
        )
        .route("/exam-api/exam-steps", get(exam_config::get_exam_steps))
        .route(
            "/exam-api/exam-steps/{step_number}",
            put(exam_config::update_exam_step),
        )
        .route("/exam-api/settings", get(exam_config::get_settings).put(exam_config::update_settings))
        // ---------- 题库编辑 / 系统设置 ----------
        .route("/api/health", get(editor::health))
        .route(
            "/api/header-settings",
            get(editor::get_header_settings).put(editor::update_header_settings),
        )
        .route("/api/subjects", get(editor::get_subjects))
        .route("/api/editor/subjects", post(editor::create_subject))
        .route(
            "/api/editor/subjects/{id}",
            get(editor::get_subject_detail)
                .put(editor::update_subject)
                .delete(editor::delete_subject),
        )
        .route(
            "/api/editor/subjects/{id}/toggle",
            post(editor::toggle_subject),
        )
        .route("/api/questions", post(editor::create_question))
        .route("/api/questions/batch-export", get(editor::batch_export))
        .route("/api/questions/batch-import", post(editor::batch_import))
        .route("/api/questions/batch-delete", post(editor::batch_delete))
        .route(
            "/api/questions/batch-update-subject",
            post(editor::batch_update_subject),
        )
        .route(
            "/api/questions/question/{id}",
            put(editor::update_question).delete(editor::delete_question),
        )
        .route(
            "/api/questions/{question_type}/max-index",
            get(editor::max_index),
        )
        .route("/api/questions/{question_type}", get(editor::list_questions))
        .route("/api/image", post(upload::upload_image))
        .route("/api/upload/image", post(upload::upload_image).delete(upload::delete_image))
        .route("/api/upload/{filename}", get(upload::get_image))
        // ---------- AI ----------
        .route(
            "/api/ai/providers",
            get(ai::get_providers).post(ai::save_provider),
        )
        .route(
            "/api/ai/providers/{provider_id}",
            put(ai::update_provider).delete(ai::delete_provider),
        )
        .route(
            "/api/ai/default-provider",
            get(ai::get_default_provider).post(ai::set_default_provider),
        )
        .route("/api/ai/test", post(ai::test_connection))
        .route("/api/ai/test/{provider_id}", post(ai::test_connection_by_id))
        .route("/api/ai/generate", post(ai::generate_question))
        .route("/api/ai/batch-generate", post(ai::batch_generate))
        // ---------- 导出 ----------
        .route("/export-api/preview", get(export::preview))
        .route("/export-api/students", get(export::students_json))
        .route("/export-api/students/csv", get(export::students_csv))
        .route("/export-api/statistics", get(export::statistics))
        .route("/export-api/bundle", get(export::bundle))
        .route("/export-api/html", get(export::export_html))
        .route("/export-api/pdf", get(export::export_pdf))
        // ---------- 版本与手动升级（全部为用户手动触发；不参与启动/核心流程） ----------
        .route("/api/system/version", get(update::version))
        .route(
            "/api/system/update-proxy",
            get(update::get_update_proxy).post(update::set_update_proxy),
        )
        .route("/api/system/check-update", get(update::check_update))
        .route("/api/system/download-update", post(update::download_update))
        .route("/api/system/install-update", post(update::install_update))
        // ---------- 静态资源 ----------
        .route("/uploads/{*path}", get(serve_uploads))
        .route("/docs", get(serve_docs_root))
        .route("/docs/", get(serve_docs_root))
        .route("/docs/{*path}", get(serve_docs))
        .route("/backend-assets/{*path}", get(serve_backend_assets))
        .fallback(serve_spa)
        .with_state(state)
}