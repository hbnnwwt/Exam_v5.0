//! 研究生复试系统 —— Rust 轻量单文件版
mod api;
mod embed;
mod pdf;
mod resp;
mod state;

use axum::http::header;
use axum::Router;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// 探测某端口是否已被本机其他程序监听（IPv4/IPv6 回环任一可连上即视为占用）
async fn loopback_port_in_use(port: u16) -> bool {
    use std::net::{Ipv6Addr, SocketAddr};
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

fn parse_args() -> (u16, bool, Option<PathBuf>) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut port: u16 = 5000;
    let mut no_open = false;
    let mut data_dir: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" | "-p" => {
                if let Some(v) = args.get(i + 1) {
                    if let Ok(p) = v.parse::<u16>() {
                        port = p;
                    }
                    i += 1;
                }
            }
            "--no-open" => no_open = true,
            "--data-dir" => {
                if let Some(v) = args.get(i + 1) {
                    data_dir = Some(PathBuf::from(v));
                    i += 1;
                }
            }
            "--help" | "-h" => {
                println!("用法: ExamSystem [端口] [--port 端口] [--data-dir 目录] [--no-open]");
                std::process::exit(0);
            }
            other => {
                if let Ok(p) = other.parse::<u16>() {
                    port = p;
                }
            }
        }
        i += 1;
    }
    (port, no_open, data_dir)
}

fn app_router(state: Arc<state::AppState>) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);
    api::build_router(state).layer(cors).layer(axum::middleware::from_fn(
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

#[tokio::main]
async fn main() {
    let (port, no_open, data_dir_arg) = parse_args();

    // 清理上次升级遗留的旧版本备份（ExamSystem.old.exe），失败不影响启动
    api::update::cleanup_old_backup(&exe_dir());

    let data_dir = data_dir_arg.unwrap_or_else(|| {
        let dir = exe_dir().join("data");
        // 如果 exe 所在目录不可写，则退回到当前工作目录
        if std::fs::create_dir_all(&dir).is_ok() {
            dir
        } else {
            let alt = std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join("data");
            let _ = std::fs::create_dir_all(&alt);
            alt
        }
    });
    state::ensure_dirs(&data_dir);
    let db_path = data_dir.join("interview_system.db");
    let conn = match state::open_db(&db_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[错误] 数据库初始化失败: {} ({})", e, db_path.display());
            std::process::exit(1);
        }
    };
    let app_state = Arc::new(state::AppState::new(data_dir.clone(), conn));
    api::ai::ensure_config_file(&app_state);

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
    let listener = match listener_opt {
        Some(l) => l,
        None => {
            eprintln!("[错误] 无法绑定端口 {}~{}，请使用 --port 指定其他端口", port, port + 19);
            std::process::exit(1);
        }
    };

    let url = format!("http://localhost:{}", used_port);
    println!("==============================================");
    println!("  研究生复试系统 (Rust 轻量版) 已启动");
    println!("  访问地址: {}", url);
    println!("  数据目录: {}", data_dir.display());
    println!("  数据库:   {}", db_path.display());
    println!("  按 Ctrl+C 退出");
    println!("==============================================");

    if !no_open {
        let url_clone = url.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            let _ = open::that(url_clone);
        });
    }

    let app = app_router(app_state);
    let serve = axum::serve(listener, app).with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
        println!("\n正在退出...");
    });
    if let Err(e) = serve.await {
        eprintln!("[错误] 服务异常退出: {}", e);
    }
}