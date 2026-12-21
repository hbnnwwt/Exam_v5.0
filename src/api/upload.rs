//! 图片上传接口（/api/upload/image、/api/image）
use super::SharedState;
use crate::resp::{bad_request, now_iso, ok_msg, server_error};
use axum::extract::{Multipart, Path, State};
use axum::response::{IntoResponse, Response};
use axum::Json;
use image::imageops::FilterType;
use serde_json::{json, Value};

const ALLOWED_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];
const MAX_FILE_SIZE: usize = 5 * 1024 * 1024;

fn sanitize_filename(name: &str) -> String {
    name.rsplit(['/', '\\']).next().unwrap_or("image").to_string()
}

fn safe_stem(name: &str) -> String {
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    let cleaned: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else if c.is_alphanumeric() {
                c
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches('_').to_string();
    if cleaned.is_empty() {
        "image".into()
    } else {
        cleaned
    }
}

fn make_thumbnail(src: &std::path::Path, dst: &std::path::Path) -> Result<(), String> {
    let img = image::open(src).map_err(|e| e.to_string())?;
    let thumb = img.resize(320, 320, FilterType::Lanczos3);
    let ext = dst
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("jpg")
        .to_lowercase();
    let rgba = thumb.to_rgba8();
    match ext.as_str() {
        "jpg" | "jpeg" => {
            // 白底合成，避免透明变黑
            let (w, h) = rgba.dimensions();
            let mut rgb = image::RgbImage::new(w, h);
            for (x, y, p) in rgba.enumerate_pixels() {
                let a = p[3] as f32 / 255.0;
                let r = (p[0] as f32 * a + 255.0 * (1.0 - a)) as u8;
                let g = (p[1] as f32 * a + 255.0 * (1.0 - a)) as u8;
                let b = (p[2] as f32 * a + 255.0 * (1.0 - a)) as u8;
                rgb.put_pixel(x, y, image::Rgb([r, g, b]));
            }
            rgb.save(dst).map_err(|e| e.to_string())
        }
        "gif" => rgba
            .save_with_format(dst, image::ImageFormat::Gif)
            .map_err(|e| e.to_string()),
        "webp" => rgba
            .save_with_format(dst, image::ImageFormat::WebP)
            .map_err(|e| e.to_string()),
        "bmp" => rgba
            .save_with_format(dst, image::ImageFormat::Bmp)
            .map_err(|e| e.to_string()),
        _ => rgba
            .save_with_format(dst, image::ImageFormat::Png)
            .map_err(|e| e.to_string()),
    }
}

pub async fn upload_image(State(state): State<SharedState>, mut multipart: Multipart) -> Response {
    let mut file_bytes: Option<Vec<u8>> = None;
    let mut file_name: Option<String> = None;
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() == Some("file") {
            file_name = field.file_name().map(|s| s.to_string());
            match field.bytes().await {
                Ok(b) => file_bytes = Some(b.to_vec()),
                Err(e) => return server_error(format!("读取上传文件失败: {}", e)),
            }
            break;
        }
    }
    let bytes = match file_bytes {
        Some(b) if !b.is_empty() => b,
        _ => return bad_request("请选择要上传的文件"),
    };
    let raw_name = match file_name {
        Some(n) if !n.is_empty() => sanitize_filename(&n),
        _ => return bad_request("请选择要上传的文件"),
    };
    let ext = raw_name
        .rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default();
    if ext.is_empty() || !ALLOWED_EXTENSIONS.contains(&ext.as_str()) {
        return bad_request(format!(
            "不支持的文件类型，允许的类型: {}",
            ALLOWED_EXTENSIONS.join(", ")
        ));
    }
    if bytes.len() > MAX_FILE_SIZE {
        return bad_request("文件大小超过限制（最大5MB）");
    }
    let stem = safe_stem(&raw_name);
    let millis = chrono::Local::now().timestamp_millis();
    let filename = format!("{}_{}.{}", stem, millis, ext);
    let filepath = state.uploads_dir.join(&filename);
    if let Err(e) = tokio::fs::write(&filepath, &bytes).await {
        return server_error(format!("图片上传失败: {}", e));
    }
    // 生成缩略图（失败时退化为原图）
    let thumb_path = state.thumbs_dir.join(&filename);
    let src_clone = filepath.clone();
    let dst_clone = thumb_path.clone();
    let thumb_ok = tokio::task::spawn_blocking(move || make_thumbnail(&src_clone, &dst_clone))
        .await
        .ok()
        .and_then(|r| r.ok())
        .is_some();
    if !thumb_ok {
        let _ = tokio::fs::copy(&filepath, &thumb_path).await;
    }
    let _ = now_iso();
    ok_msg(
        json!({
            "path": format!("/uploads/{}", filename),
            "thumbnail": format!("/uploads/thumbs/{}", filename)
        }),
        Some("图片上传成功"),
    )
}

pub async fn delete_image(State(state): State<SharedState>, Json(data): Json<Value>) -> Response {
    let path = match data.get("path").and_then(|v| v.as_str()) {
        Some(p) if !p.is_empty() => p.trim_start_matches('/').to_string(),
        _ => return bad_request("请提供图片路径"),
    };
    if !path.starts_with("uploads/") || path.contains("..") {
        return bad_request("无效的文件路径");
    }
    let rel = path.trim_start_matches("uploads/");
    let filepath = state.uploads_dir.join(rel);
    match tokio::fs::remove_file(&filepath).await {
        Ok(_) => {
            if !rel.starts_with("thumbs/") {
                let base = rel.rsplit('/').next().unwrap_or(rel);
                let _ = tokio::fs::remove_file(state.thumbs_dir.join(base)).await;
            }
            ok_msg(Value::Null, Some("图片删除成功"))
        }
        Err(_) => crate::resp::not_found("文件不存在"),
    }
}

pub async fn get_image(
    State(state): State<SharedState>,
    Path(filename): Path<String>,
) -> Response {
    if filename.contains("..") {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    }
    let full = state.uploads_dir.join(&filename);
    match tokio::fs::read(&full).await {
        Ok(bytes) => {
            let mime = mime_guess::from_path(&full)
                .first_raw()
                .unwrap_or("application/octet-stream");
            axum::response::Response::builder()
                .header(axum::http::header::CONTENT_TYPE, mime)
                .body(axum::body::Body::from(bytes))
                .unwrap_or_else(|_| axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        Err(_) => axum::http::StatusCode::NOT_FOUND.into_response(),
    }
}