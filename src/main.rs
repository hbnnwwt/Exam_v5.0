//! 研究生复试系统 —— Rust 轻量单文件版
//!
//! 启动方式：
//! - 无参数（双击 exe）：打开图形界面 → 管理员登录 → 在后台启动本地服务 → 可一键打开网页界面、修改管理密码。
//! - 带 `--no-open` / `--port` / 端口号 / `--headless`：命令行（无界面）模式，与旧版行为一致，直接启动服务。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod api;
mod auth;
mod embed;
#[cfg(windows)]
mod gui;
mod pdf;
mod resp;
mod server;
mod state;

use std::path::PathBuf;

struct Cli {
    port: u16,
    no_open: bool,
    data_dir: Option<PathBuf>,
    help: bool,
    /// 是否走命令行（无界面）模式
    headless: bool,
}

fn parse_args() -> Cli {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut cli = Cli {
        port: 5000,
        no_open: false,
        data_dir: None,
        help: false,
        headless: false,
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" | "-p" => {
                if let Some(v) = args.get(i + 1) {
                    if let Ok(p) = v.parse::<u16>() {
                        cli.port = p;
                    }
                    i += 1;
                }
                cli.headless = true;
            }
            "--no-open" => {
                cli.no_open = true;
                cli.headless = true;
            }
            "--data-dir" => {
                if let Some(v) = args.get(i + 1) {
                    cli.data_dir = Some(PathBuf::from(v));
                    i += 1;
                }
            }
            "--headless" => cli.headless = true,
            "--help" | "-h" => cli.help = true,
            other => {
                if let Ok(p) = other.parse::<u16>() {
                    cli.port = p;
                    cli.headless = true;
                }
            }
        }
        i += 1;
    }
    cli
}

fn print_help() {
    println!("用法: ExamSystem [端口] [--port 端口] [--data-dir 目录] [--no-open] [--headless]");
    println!("  无参数启动：打开图形界面（管理员登录 → 启动本地服务）");
    println!("  --port / 端口 / --no-open / --headless：命令行方式直接启动服务（不显示图形界面）");
    println!("  --data-dir 目录：指定数据目录（默认 exe 同级目录下的 data）");
}

fn main() {
    let cli = parse_args();

    #[cfg(windows)]
    if cli.headless || cli.help {
        gui::attach_parent_console();
    }

    if cli.help {
        print_help();
        return;
    }

    // 清理上次升级遗留的旧版本备份（ExamSystem.old.exe），失败不影响启动
    api::update::cleanup_old_backup(&server::exe_dir());

    #[cfg(windows)]
    if !cli.headless {
        gui::run(cli.port, cli.data_dir);
        return;
    }

    server::run_headless(cli.port, cli.no_open, cli.data_dir);
}