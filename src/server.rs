//! 本地服务（axum）的启动与运行
//!
//! 命令行无界面模式（`--no-open` / `--port` / `--headless`）与图形界面模式共用这里的逻辑。

use axum::http::header;
use axum::Router;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};

/// Web 服务信息（界面展示用）
#[derive(Debug, Clone)]
pub struct ServerInfo {
    pub url: String,
    pub port: u16,
    pub data_dir: PathBuf,
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// 解析数据目录：优先使用命令行参数；默认在 exe 同级目录下创建 `data/`，
/// 若 exe 所在目录不可写则退回到当前工作目录。
pub fn resolve_data_dir(data_dir_arg: Option<PathBuf>) -> PathBuf {
    if let Some(d) = data_dir_arg {
        let _ = std::fs::create_dir_all(&d);
        return d;
    }
    let dir = exe_dir().join("data");
    if std::fs::create_dir_all(&dir).is_ok() {
        dir
    } else {
        let alt = std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("data");
        let _ = std::fs::create_dir_all(&alt);
        alt
    }
}

/// 探测某端口是否已被本机其他程序监听（IPv4/IPv6 回环任一可连上即视为占用）
async fn loopback_port_in_use(port: u16) -> bool {
    use std::net::Ipv6Addr;
    use std::time::Duration;
    let probe = Duration::from_millis(300);
    let targets = [
        SocketAddr::from(([127, 0, 0, 1], port)),
        SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
    ];
    for addr in targets {
        if let Ok(Ok(_)) = tokio::time::timeout(probe, tokio::net::TcpStream::connect(addr)).await {
            return true;
        }
    }
    false
}

fn app_router(state: Arc<crate::state::AppState>) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);
    crate::api::build_router(state).layer(cors).layer(axum::middleware::from_fn(
        |req: axum::extract::Request, next: axum::middleware::Next| async move {
            let mut resp = next.run(req).await;
            if !resp.headers().contains_key(header::CACHE_CONTROL) {
                resp.headers_mut()
                    .insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-cache"));
            }
            resp
        },
    ))
}

struct Prepared {
    listener: tokio::net::TcpListener,
    port: u16,
    state: Arc<crate::state::AppState>,
    data_dir: PathBuf,
    db_path: PathBuf,
}

async fn prepare(data_dir: PathBuf, port: u16) -> Result<Prepared, String> {
    crate::state::ensure_dirs(&data_dir);
    // 供更新模块定位数据目录下的 update_proxy.json（命令行无界面模式也支持代理设置）
    crate::api::update::set_data_dir(data_dir.clone());
    let db_path = data_dir.join("interview_system.db");
    let conn = crate::state::open_db(&db_path)
        .map_err(|e| format!("数据库初始化失败: {} ({})", e, db_path.display()))?;
    let app_state = Arc::new(crate::state::AppState::new(data_dir.clone(), conn));
    crate::api::ai::ensure_config_file(&app_state);

    // 绑定端口（若被占用则自动尝试后续端口）
    // 注意：Windows 下 0.0.0.0:port 的绑定不会因本机已有 127.0.0.1:port 的监听而失败，
    // 且 localhost 连接会被更具体的 127.0.0.1 监听者截走，因此绑定前先探测回环地址是否已被占用。
    let mut listener_opt = None;
    let mut used_port = port;
    for offset in 0..20u16 {
        let p = port.saturating_add(offset);
        if loopback_port_in_use(p).await {
            continue;
        }
        let addr = SocketAddr::from(([0, 0, 0, 0], p));
        match tokio::net::TcpListener::bind(addr).await {
            Ok(l) => {
                listener_opt = Some(l);
                used_port = p;
                break;
            }
            Err(_) => continue,
        }
    }
    let listener = listener_opt.ok_or_else(|| {
        format!(
            "无法绑定端口 {}~{}，请使用 --port 指定其他端口",
            port,
            port.saturating_add(19)
        )
    })?;
    Ok(Prepared {
        listener,
        port: used_port,
        state: app_state,
        data_dir,
        db_path,
    })
}

async fn serve_prepared(prep: Prepared) -> Result<(), String> {
    let app = app_router(prep.state);
    axum::serve(prep.listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|e| format!("服务异常退出: {}", e))
}

/// 命令行（无界面）模式：与旧版行为完全一致，直接启动服务并打印访问信息
pub fn run_headless(port: u16, no_open: bool, data_dir_arg: Option<PathBuf>) {
    let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[错误] 无法创建异步运行时: {}", e);
            std::process::exit(1);
        }
    };
    rt.block_on(async move {
        let data_dir = resolve_data_dir(data_dir_arg);
        let prep = match prepare(data_dir, port).await {
            Ok(p) => p,
            Err(e) => {
                eprintln!("[错误] {}", e);
                std::process::exit(1);
            }
        };
        let url = format!("http://localhost:{}", prep.port);
        println!("==============================================");
        println!("  研究生复试系统 (Rust 轻量版) 已启动");
        println!("  访问地址: {}", url);
        println!("  数据目录: {}", prep.data_dir.display());
        println!("  数据库:   {}", prep.db_path.display());
        println!("  按 Ctrl+C 退出");
        println!("==============================================");

        if !no_open {
            let url_clone = url.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(400));
                let _ = open::that(url_clone);
            });
        }

        if let Err(e) = serve_prepared(prep).await {
            eprintln!("[错误] {}", e);
        }
    });
}

/// 在后台线程启动本地服务（供图形界面调用）：端口绑定成功后立即返回访问信息，线程继续提供服务
pub fn spawn_background(data_dir: PathBuf, port: u16) -> Result<ServerInfo, String> {
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<ServerInfo, String>>(1);
    std::thread::Builder::new()
        .name("exam-server".to_string())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
                Ok(r) => r,
                Err(e) => {
                    let _ = tx.send(Err(format!("创建服务运行时失败: {}", e)));
                    return;
                }
            };
            rt.block_on(async move {
                let prep = match prepare(data_dir, port).await {
                    Ok(p) => p,
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                };
                let info = ServerInfo {
                    url: format!("http://localhost:{}", prep.port),
                    port: prep.port,
                    data_dir: prep.data_dir.clone(),
                };
                if tx.send(Ok(info)).is_err() {
                    return;
                }
                let _ = serve_prepared(prep).await;
            });
        })
        .map_err(|e| format!("创建服务线程失败: {}", e))?;
    rx.recv_timeout(std::time::Duration::from_secs(20))
        .map_err(|_| "服务启动超时".to_string())?
}