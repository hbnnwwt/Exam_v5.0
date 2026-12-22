//! 版本信息与手动升级模块
//!
//! 设计原则：
//! - 完全离线可用：启动与核心功能不依赖任何联网操作；除桌面界面启动时（登录前）在后台静默查询一次版本外，
//!   所有网络请求仅在用户手动点击或确认后发生；离线或更新源不可达时静默跳过，不阻断启动
//! - 不后台自动升级、不自动安装、不强制重启；升级必须由用户确认后执行
//! - 下载后校验 SHA-256；安装时先备份旧版本，任何一步失败都回滚或保持当前版本可用
//! - 更新源不可达时返回 available=false 的友好提示，不影响其他接口

use crate::resp::{bad_request, now_iso, ok, ok_msg, server_error};
use axum::extract::State;
use axum::response::Response;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use super::SharedState;

/// 当前程序版本（编译期写入）
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const GITHUB_API_DEFAULT: &str = "https://api.github.com";
const RELEASES_PATH: &str = "/repos/hbnnwwt/Exam_v5.0/releases?per_page=30";
const ASSET_NAME: &str = "ExamSystem.exe";
/// 国内可用的 GitHub 加速镜像（仅作为直连失败后的兜底，可通过环境变量 EXAM_UPDATE_PROXIES 覆盖）
const DEFAULT_PROXIES: [&str; 2] = ["https://gh-proxy.com/", "https://ghproxy.net/"];
/// 下载到 exe 同目录的待安装文件（与 exe 同盘，保证 rename 原子性）
const STAGING_NAME: &str = "ExamSystem.update.exe";
/// 安装时旧版本备份（新版本启动成功后会清理；若需回滚可手动改名回来）
const BACKUP_NAME: &str = "ExamSystem.old.exe";

// ==================== 更新代理设置 ====================
//
// 仅在「检查更新 / 下载更新」时生效，不影响其它离线功能。
// 优先级：界面保存的 `数据目录/update_proxy.json` > 环境变量 EXAM_UPDATE_PROXY > 不使用代理（直连 + 国内镜像）。

/// 写入数据目录的代理配置文件名
pub const PROXY_FILE_NAME: &str = "update_proxy.json";

/// 数据目录（由桌面程序启动与本地服务启动时注入），用于定位 update_proxy.json
static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// 记录数据目录（进程内只生效一次；须在发起任何更新网络请求之前调用）
pub fn set_data_dir(dir: PathBuf) {
    let _ = DATA_DIR.set(dir);
}

fn update_data_dir() -> Option<&'static Path> {
    DATA_DIR.get().map(|p| p.as_path())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProxyFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    proxy: String,
}

/// 当前生效的更新代理设置（桌面界面与网页端共用）
#[derive(Debug, Clone)]
pub struct ProxyStatus {
    /// 生效的代理地址（已规范化）；空字符串表示未使用代理
    pub proxy: String,
    /// 来源："config"（界面保存的配置）/ "env"（环境变量 EXAM_UPDATE_PROXY）/ "none"
    pub source: String,
    /// 配置文件完整路径（便于界面提示）
    pub config_path: String,
    /// 环境变量 EXAM_UPDATE_PROXY 的值（未设置时为空）
    pub env_proxy: String,
}

/// 规范化并校验代理地址：
/// - 留空 → `Ok(None)`（不使用代理）
/// - 不写协议（如 `127.0.0.1:7890`）→ 自动补 `http://`
/// - 支持 http://、https://、socks5://、socks5h://
pub fn normalize_proxy(input: &str) -> Result<Option<String>, String> {
    let t = input.trim();
    if t.is_empty() {
        return Ok(None);
    }
    if t.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("代理地址不能包含空格或换行".to_string());
    }
    let raw = if t.contains("://") {
        t.to_string()
    } else {
        format!("http://{}", t)
    };
    let lower = raw.to_ascii_lowercase();
    let scheme = lower.split("://").next().unwrap_or("");
    match scheme {
        "http" | "https" | "socks5" | "socks5h" => {}
        _ => {
            return Err(format!(
                "不支持的代理协议「{}://」，仅支持 http://、https://、socks5://（例如 http://127.0.0.1:7890）",
                scheme
            ))
        }
    }
    let trimmed = raw.trim_end_matches('/').to_string();
    let host_part = trimmed.split("://").nth(1).unwrap_or("");
    if host_part.is_empty() || host_part.starts_with(':') || host_part.starts_with('/') {
        return Err("代理地址缺少主机名或端口（例如 http://127.0.0.1:7890）".to_string());
    }
    // 用 reqwest 的代理构造器做最终格式校验（只解析，不发起连接）
    reqwest::Proxy::all(&trimmed).map_err(|e| format!("代理地址格式无效：{}", short_err(&e.to_string())))?;
    Ok(Some(trimmed))
}

fn read_proxy_file(dir: &Path) -> Option<ProxyFile> {
    let text = std::fs::read_to_string(dir.join(PROXY_FILE_NAME)).ok()?;
    serde_json::from_str::<ProxyFile>(&text).ok()
}

/// 计算当前生效的代理（None 表示不使用代理）及其来源
fn effective_proxy() -> (Option<String>, &'static str) {
    if let Some(dir) = update_data_dir() {
        if let Some(cfg) = read_proxy_file(dir) {
            let p = cfg.proxy.trim();
            if p.is_empty() {
                return (None, "config");
            }
            return match normalize_proxy(p) {
                Ok(v) => (v, "config"),
                Err(_) => (None, "config"),
            };
        }
    }
    if let Ok(v) = std::env::var("EXAM_UPDATE_PROXY") {
        if let Ok(Some(p)) = normalize_proxy(&v) {
            return (Some(p), "env");
        }
    }
    (None, "none")
}

/// 读取当前生效的更新代理状态
pub fn proxy_status() -> ProxyStatus {
    let (proxy, source) = effective_proxy();
    let env_proxy = std::env::var("EXAM_UPDATE_PROXY")
        .ok()
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let config_path = update_data_dir()
        .map(|d| d.join(PROXY_FILE_NAME).display().to_string())
        .unwrap_or_default();
    ProxyStatus {
        proxy: proxy.unwrap_or_default(),
        source: source.to_string(),
        config_path,
        env_proxy,
    }
}

/// 保存代理设置到数据目录下的 update_proxy.json；传入空字符串表示不使用代理（返回规范化后的地址）
pub fn save_proxy(input: &str) -> Result<String, String> {
    let norm = normalize_proxy(input)?;
    let dir = update_data_dir().ok_or_else(|| "数据目录尚未初始化，无法保存代理设置".to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| format!("无法创建数据目录：{}", e))?;
    let cfg = ProxyFile {
        version: 1,
        proxy: norm.clone().unwrap_or_default(),
    };
    let json = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
    let path = dir.join(PROXY_FILE_NAME);
    let tmp = dir.join(format!("{}.tmp", PROXY_FILE_NAME));
    std::fs::write(&tmp, json.as_bytes()).map_err(|e| format!("写入代理设置失败：{}", e))?;
    if path.exists() {
        let _ = std::fs::remove_file(&path);
    }
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("保存代理设置失败：{}", e));
    }
    Ok(norm.unwrap_or_default())
}

/// 构造带代理设置的 HTTP 客户端构造器：
/// 配置了代理时所有更新请求（含镜像兜底）都经该代理转发；未配置时显式禁用隐式代理，
/// 保持「先直连 GitHub、失败再走国内镜像」的原有行为。
fn update_client_builder() -> Result<reqwest::ClientBuilder, String> {
    let (proxy, _) = effective_proxy();
    let builder = reqwest::Client::builder();
    match proxy {
        Some(url) => {
            let p = reqwest::Proxy::all(&url)
                .map_err(|e| format!("代理地址无效（{}）：{}", url, short_err(&e.to_string())))?;
            Ok(builder.proxy(p))
        }
        None => Ok(builder.no_proxy()),
    }
}

#[derive(Clone, Debug)]
struct ReleaseInfo {
    version: String,
    tag: String,
    name: String,
    notes: String,
    published_at: String,
    html_url: String,
    asset_size: u64,
    download_url: String,
    /// 期望的 SHA-256（小写十六进制，可能为空表示发布方未提供摘要）
    sha256: String,
}

#[derive(Clone)]
struct CachedRelease {
    info: ReleaseInfo,
    checked_at: std::time::Instant,
}

static CACHE: Mutex<Option<CachedRelease>> = Mutex::new(None);
const CACHE_TTL: Duration = Duration::from_secs(30 * 60);

fn update_api_url() -> String {
    match std::env::var("EXAM_UPDATE_API") {
        Ok(v) if !v.trim().is_empty() => format!("{}{}", v.trim().trim_end_matches('/'), RELEASES_PATH),
        _ => format!("{}{}", GITHUB_API_DEFAULT, RELEASES_PATH),
    }
}

fn update_proxies() -> Vec<String> {
    match std::env::var("EXAM_UPDATE_PROXIES") {
        Ok(v) => v
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(|s| if s.ends_with('/') { s } else { format!("{}/", s) })
            .collect(),
        Err(_) => {
            // 仅在未自定义更新源时启用默认镜像
            if std::env::var("EXAM_UPDATE_API").ok().filter(|s| !s.trim().is_empty()).is_some() {
                Vec::new()
            } else {
                DEFAULT_PROXIES.iter().map(|s| s.to_string()).collect()
            }
        }
    }
}

fn short_err(e: &str) -> String {
    let t: String = e.chars().take(160).collect();
    t.replace(['\r', '\n'], " ")
}

/// 从 tag（如 "rust-v5.0.1"）中解析数字版本 (major, minor, patch)
fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let tail = &s[start..];
    let mut nums = tail
        .split(|c: char| !c.is_ascii_digit())
        .filter(|x| !x.is_empty())
        .map(|x| x.parse::<u64>().unwrap_or(0));
    let a = nums.next()?;
    let b = nums.next().unwrap_or(0);
    let c = nums.next().unwrap_or(0);
    Some((a, b, c))
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    hex(&h.finalize())
}

fn sha256_file(path: &std::path::Path) -> std::io::Result<String> {
    let bytes = std::fs::read(path)?;
    Ok(sha256_bytes(&bytes))
}

// ==================== 查询最新版本 ====================

async fn fetch_latest_release() -> Result<(ReleaseInfo, String), String> {
    let url = update_api_url();
    let mut urls: Vec<(String, &'static str)> = vec![(url.clone(), "direct")];
    for p in update_proxies() {
        urls.push((format!("{}{}", p, url), "mirror"));
    }

    let client = update_client_builder()?
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(16))
        .build()
        .map_err(|e| short_err(&e.to_string()))?;

    let mut last_err = String::from("unknown error");
    for (u, kind) in urls {
        let resp = match client
            .get(&u)
            .header("User-Agent", format!("ExamSystem/{}", CURRENT_VERSION))
            .header("Accept", "application/vnd.github+json")
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                last_err = short_err(&e.to_string());
                continue;
            }
        };
        if !resp.status().is_success() {
            last_err = format!("HTTP {}", resp.status().as_u16());
            continue;
        }
        let list: Value = match resp.json().await {
            Ok(v) => v,
            Err(e) => {
                last_err = format!("响应解析失败: {}", short_err(&e.to_string()));
                continue;
            }
        };
        if let Some(info) = pick_best_release(&list) {
            let source = if kind == "direct" { "github".to_string() } else { "mirror".to_string() };
            return Ok((info, source));
        }
        last_err = "未找到可用的发布版本".to_string();
    }
    Err(format!("更新源不可达（{}）", last_err))
}

/// 从 releases 列表中筛选出带 ExamSystem.exe 附件的最高版本
fn pick_best_release(list: &Value) -> Option<ReleaseInfo> {
    let arr = list.as_array()?;
    let mut best: Option<(ReleaseInfo, (u64, u64, u64))> = None;
    for rel in arr {
        if rel.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        if rel.get("prerelease").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        let tag = rel.get("tag_name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let ver = match parse_version(&tag) {
            Some(v) => v,
            None => continue,
        };
        let assets = match rel.get("assets").and_then(|v| v.as_array()) {
            Some(a) => a,
            None => continue,
        };
        let asset = match assets
            .iter()
            .find(|a| a.get("name").and_then(|v| v.as_str()) == Some(ASSET_NAME))
        {
            Some(a) => a,
            None => continue,
        };
        let digest = asset
            .get("digest")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .trim_start_matches("sha256:")
            .to_lowercase();
        let info = ReleaseInfo {
            version: format!("{}.{}.{}", ver.0, ver.1, ver.2),
            tag: tag.clone(),
            name: rel.get("name").and_then(|v| v.as_str()).unwrap_or(&tag).to_string(),
            notes: rel.get("body").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            published_at: rel.get("published_at").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            html_url: rel.get("html_url").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            asset_size: asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
            download_url: asset.get("browser_download_url").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            sha256: digest,
        };
        if info.download_url.is_empty() {
            continue;
        }
        let better = match &best {
            Some((_, bv)) => ver > *bv,
            None => true,
        };
        if better {
            best = Some((info, ver));
        }
    }
    best.map(|(i, _)| i)
}

fn cached_release() -> Option<ReleaseInfo> {
    let guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    guard.as_ref().and_then(|c| {
        if c.checked_at.elapsed() <= CACHE_TTL {
            Some(c.info.clone())
        } else {
            None
        }
    })
}

fn store_cached(info: &ReleaseInfo) {
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(CachedRelease { info: info.clone(), checked_at: std::time::Instant::now() });
}

// ==================== 接口：版本号 ====================

pub async fn version() -> Response {
    ok(json!({
        "version": CURRENT_VERSION,
        "name": "ExamSystem",
        "product": "研究生复试管理系统 V1.0",
        "offlineCapable": true,
    }))
}

// ==================== 接口：更新代理设置 ====================

fn proxy_status_json() -> Value {
    let s = proxy_status();
    json!({
        "proxy": s.proxy,
        "source": s.source,
        "envProxy": s.env_proxy,
        "configFile": s.config_path,
    })
}

/// GET /api/system/update-proxy —— 读取当前生效的更新代理设置（纯本地读取，不联网）
pub async fn get_update_proxy() -> Response {
    ok(proxy_status_json())
}

/// POST /api/system/update-proxy —— 保存更新代理设置（请求体 `{ "proxy": "http://127.0.0.1:7890" }`，留空表示不使用代理）
pub async fn set_update_proxy(Json(body): Json<Value>) -> Response {
    let input = body.get("proxy").and_then(|v| v.as_str()).unwrap_or("");
    match save_proxy(input) {
        Ok(saved) => {
            let msg = if saved.is_empty() {
                "已保存：不使用代理（直连 GitHub，失败时自动尝试国内镜像）".to_string()
            } else {
                format!("已保存：更新将使用代理 {}", saved)
            };
            ok_msg(proxy_status_json(), Some(&msg))
        }
        Err(e) => bad_request(e),
    }
}

// ==================== 接口：检查更新 ====================

/// 检查更新的完整结果（HTTP 接口与桌面图形界面共用）
#[derive(Clone, Debug)]
pub struct CheckOutcome {
    pub current: String,
    pub available: bool,
    pub has_update: bool,
    pub latest: String,
    pub tag: String,
    pub release_name: String,
    pub notes: String,
    pub published_at: String,
    pub html_url: String,
    pub asset_size: u64,
    pub sha256: String,
    pub source: String,
    /// 检查不可用时的原因说明（available=false 时有效，含排查提示，适合完整展示）
    pub reason: String,
    /// 检查不可用时的简短底层错误（available=false 时有效，适合桌面界面单行显示）
    pub detail: String,
}

/// 检查是否有新版本（仅在用户手动触发时调用；失败不返回 Err，而是 available=false + reason）
pub async fn check_update_impl() -> CheckOutcome {
    match fetch_latest_release().await {
        Ok((info, source)) => {
            let has_update = match (parse_version(CURRENT_VERSION), parse_version(&info.version)) {
                (Some(cur), Some(lat)) => lat > cur,
                _ => false,
            };
            store_cached(&info);
            CheckOutcome {
                current: CURRENT_VERSION.to_string(),
                available: true,
                has_update,
                latest: info.version.clone(),
                tag: info.tag.clone(),
                release_name: info.name.clone(),
                notes: info.notes.clone(),
                published_at: info.published_at.clone(),
                html_url: info.html_url.clone(),
                asset_size: info.asset_size,
                sha256: info.sha256.clone(),
                source,
                reason: String::new(),
                detail: String::new(),
            }
        }
        Err(e) => {
            let (proxy, _) = effective_proxy();
            let hint = match proxy {
                Some(url) => format!("；已配置代理 {}，请确认代理软件正在运行且能访问外网", url),
                None => "；如本机运行了 Clash / v2rayN 等代理软件，可在更新页「代理设置」中填写代理地址后重试".to_string(),
            };
            CheckOutcome {
                current: CURRENT_VERSION.to_string(),
                available: false,
                has_update: false,
                latest: String::new(),
                tag: String::new(),
                release_name: String::new(),
                notes: String::new(),
                published_at: String::new(),
                html_url: String::new(),
                asset_size: 0,
                sha256: String::new(),
                source: String::new(),
                reason: format!("当前无法连接更新源（可能离线、被网络限制或更新源暂不可用）：{}{}", e, hint),
                detail: e,
            }
        }
    }
}

pub async fn check_update() -> Response {
    let r = check_update_impl().await;
    if r.available {
        ok(json!({
            "currentVersion": r.current,
            "available": true,
            "hasUpdate": r.has_update,
            "latestVersion": r.latest,
            "tag": r.tag,
            "releaseName": r.release_name,
            "releaseNotes": r.notes,
            "publishedAt": r.published_at,
            "htmlUrl": r.html_url,
            "assetName": ASSET_NAME,
            "assetSize": r.asset_size,
            "sha256": r.sha256,
            "source": r.source,
            "checkedAt": now_iso(),
        }))
    } else {
        ok(json!({
            "currentVersion": r.current,
            "available": false,
            "hasUpdate": false,
            "reason": r.reason,
            "checkedAt": now_iso(),
        }))
    }
}

// ==================== 接口：下载更新包 ====================

fn download_candidates(orig: &str) -> Vec<String> {
    let mut v = vec![orig.to_string()];
    for p in update_proxies() {
        v.push(format!("{}{}", p, orig));
    }
    v
}

/// 下载更新包的结果（已通过大小与 SHA-256 校验并保存为待安装文件）
#[derive(Clone, Debug)]
pub struct DownloadOutcome {
    pub version: String,
    pub size: usize,
    pub sha256: String,
    pub verified: bool,
}

/// 更新包下载进度（供桌面界面实时显示进度条）
#[derive(Clone, Debug)]
pub struct DownloadProgress {
    /// 已下载字节数
    pub downloaded: u64,
    /// 更新包总字节数（未知时为 0）
    pub total: u64,
    /// 从开始下载到目前的平均速度（字节/秒）
    pub speed_bps: u64,
}

/// 下载更新包并校验（供 HTTP 接口使用，不报告进度；错误用 `(是否请求错误, 说明)` 表示：true → HTTP 400，false → HTTP 500）
pub async fn download_update_impl() -> Result<DownloadOutcome, (bool, String)> {
    download_update_with_progress(|_| {}).await
}

/// 下载更新包并校验，同时通过 `on_progress` 回调分片报告下载进度（断点不续传，失败时自动换下一个镜像重试）
pub async fn download_update_with_progress<F>(mut on_progress: F) -> Result<DownloadOutcome, (bool, String)>
where
    F: FnMut(DownloadProgress),
{
    // 优先用刚才检查到的版本信息；缓存过期则重新查询（仍然是用户手动触发的流程）
    let info = match cached_release() {
        Some(i) => i,
        None => match fetch_latest_release().await {
            Ok((i, _)) => {
                store_cached(&i);
                i
            }
            Err(e) => return Err((true, format!("无法获取版本信息：{}", e))),
        },
    };

    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => return Err((false, format!("无法定位当前程序文件：{}", e))),
    };
    let dir = match exe.parent() {
        Some(d) => d.to_path_buf(),
        None => return Err((false, "无法定位程序所在目录".to_string())),
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return Err((false, "无法写入程序所在目录".to_string()));
    }
    let staging = dir.join(STAGING_NAME);
    let partial = dir.join("ExamSystem.update.part");

    let client = match update_client_builder() {
        Ok(b) => match b
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(900))
            .build()
        {
            Ok(c) => c,
            Err(e) => return Err((false, format!("初始化下载器失败：{}", e))),
        },
        Err(e) => return Err((false, format!("初始化下载器失败：{}", e))),
    };

    let mut last_err = String::from("unknown error");
    for url in download_candidates(&info.download_url) {
        let _ = std::fs::remove_file(&partial);
        let mut resp = match client
            .get(&url)
            .header("User-Agent", format!("ExamSystem/{}", CURRENT_VERSION))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                last_err = short_err(&e.to_string());
                continue;
            }
        };
        if !resp.status().is_success() {
            last_err = format!("HTTP {}", resp.status().as_u16());
            continue;
        }
        // 总大小优先取发布信息里的附件大小（经镜像下载时 Content-Length 可能缺失）
        let total = if info.asset_size > 0 {
            info.asset_size
        } else {
            resp.content_length().unwrap_or(0)
        };
        on_progress(DownloadProgress {
            downloaded: 0,
            total,
            speed_bps: 0,
        });
        // 边收边报进度（约每 100ms 回报一次，避免刷屏），而不是等整个文件下完
        let mut bytes: Vec<u8> = Vec::with_capacity(total.min(64 * 1024 * 1024) as usize);
        let started = std::time::Instant::now();
        let mut last_emit = std::time::Instant::now();
        let mut interrupted: Option<String> = None;
        loop {
            match resp.chunk().await {
                Ok(Some(chunk)) => {
                    bytes.extend_from_slice(&chunk);
                    let downloaded = bytes.len() as u64;
                    if last_emit.elapsed() >= Duration::from_millis(100) {
                        let elapsed = started.elapsed().as_secs_f64();
                        let speed = if elapsed > 0.05 {
                            (downloaded as f64 / elapsed) as u64
                        } else {
                            0
                        };
                        on_progress(DownloadProgress {
                            downloaded,
                            total,
                            speed_bps: speed,
                        });
                        last_emit = std::time::Instant::now();
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    interrupted = Some(format!("下载中断: {}", short_err(&e.to_string())));
                    break;
                }
            }
        }
        if let Some(e) = interrupted {
            last_err = e;
            continue;
        }
        if bytes.is_empty() {
            last_err = "下载内容为空".to_string();
            continue;
        }
        if info.asset_size > 0 && bytes.len() as u64 != info.asset_size {
            last_err = format!("文件大小不一致（期望 {} 字节，实际 {} 字节）", info.asset_size, bytes.len());
            continue;
        }
        if !info.sha256.is_empty() {
            let got = sha256_bytes(&bytes);
            if got != info.sha256 {
                last_err = format!("SHA-256 校验失败（期望 {}…，实际 {}…）", &info.sha256[..16.min(info.sha256.len())], &got[..16]);
                continue;
            }
        }
        if let Err(e) = std::fs::write(&partial, &bytes) {
            last_err = format!("写入更新包失败: {}", e);
            continue;
        }
        let _ = std::fs::remove_file(&staging);
        if let Err(e) = std::fs::rename(&partial, &staging) {
            let _ = std::fs::remove_file(&partial);
            last_err = format!("保存更新包失败: {}", e);
            continue;
        }
        return Ok(DownloadOutcome {
            version: info.version.clone(),
            size: bytes.len(),
            sha256: info.sha256.clone(),
            verified: !info.sha256.is_empty(),
        });
    }
    let _ = std::fs::remove_file(&partial);
    Err((false, format!("下载更新失败（已尝试直连与镜像）：{}", last_err)))
}

pub async fn download_update(State(_state): State<SharedState>) -> Response {
    match download_update_impl().await {
        Ok(d) => ok_msg(
            json!({
                "version": d.version,
                "size": d.size,
                "sha256": d.sha256,
                "verified": d.verified,
            }),
            Some("更新包下载并校验完成"),
        ),
        Err((bad, msg)) => {
            if bad {
                bad_request(msg)
            } else {
                server_error(msg)
            }
        }
    }
}

// ==================== 接口：安装更新（用户确认后调用；不自动重启） ====================

/// 安装已下载的更新包（用户确认后调用；不自动重启）
///
/// 成功返回新版本号；错误用 `(是否请求错误, 说明)` 表示（true → HTTP 400，false → HTTP 500）。
pub fn install_update_impl() -> Result<String, (bool, String)> {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => return Err((false, format!("无法定位当前程序文件：{}", e))),
    };
    let dir = match exe.parent() {
        Some(d) => d.to_path_buf(),
        None => return Err((false, "无法定位程序所在目录".to_string())),
    };
    let staging = dir.join(STAGING_NAME);
    if !staging.exists() {
        return Err((true, "未找到已下载的更新包，请先点击「检查更新」并下载".to_string()));
    }

    // 安装前再次校验更新包完整性（对应缓存中的版本摘要）
    let cached = cached_release();
    if let Some(info) = &cached {
        if info.sha256.is_empty() {
            if info.asset_size > 0 {
                let len = std::fs::metadata(&staging).map(|m| m.len()).unwrap_or(0);
                if len != info.asset_size {
                    let _ = std::fs::remove_file(&staging);
                    return Err((true, "更新包大小不正确，可能已损坏，请重新下载".to_string()));
                }
            }
        } else {
            match sha256_file(&staging) {
                Ok(h) if h == info.sha256 => {}
                _ => {
                    let _ = std::fs::remove_file(&staging);
                    return Err((true, "更新包校验失败，可能已损坏，请重新下载".to_string()));
                }
            }
        }
    }

    let backup = dir.join(BACKUP_NAME);
    // 清理可能存在的旧备份（若被占用则忽略，后面 rename 覆盖也会失败并给出提示）
    let _ = std::fs::remove_file(&backup);

    // 1) 运行中的 exe 允许同目录改名：先改名为备份
    if let Err(e) = std::fs::rename(&exe, &backup) {
        return Err((false, format!("无法替换程序文件（可能缺少写入权限，或程序位于只读目录）：{}", e)));
    }
    // 2) 把已校验的新版本改名为正式文件名；失败则回滚
    if let Err(e) = std::fs::rename(&staging, &exe) {
        let _ = std::fs::rename(&backup, &exe);
        return Err((false, format!("替换程序文件失败，已恢复原版本：{}", e)));
    }

    Ok(cached.map(|c| c.version).unwrap_or_default())
}

pub async fn install_update(State(_state): State<SharedState>) -> Response {
    match install_update_impl() {
        Ok(new_ver) => ok_msg(
            json!({
                "installedVersion": new_ver,
                "backup": BACKUP_NAME,
                "restartRequired": true,
            }),
            Some("新版本已安装，请手动关闭并重新打开软件后生效"),
        ),
        Err((bad, msg)) => {
            if bad {
                bad_request(msg)
            } else {
                server_error(msg)
            }
        }
    }
}

/// 启动时清理上次升级遗留的旧版本备份（若存在且未被占用）
pub fn cleanup_old_backup(exe_dir: &std::path::Path) {
    let p = exe_dir.join(BACKUP_NAME);
    if p.exists() {
        let _ = std::fs::remove_file(p);
    }
}