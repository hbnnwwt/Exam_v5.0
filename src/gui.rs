//! 桌面图形界面（Windows 原生 Win32 控件，轻量、无额外运行时依赖）
//!
//! 结构：
//! - 一个固定尺寸的主窗口，内部按「页面」切换显示控件：`Login`（登录 / 首次设置密码）、
//!   `Home`（服务状态与常用操作）、`ChangePwd`（修改管理密码）、`Update`（检查更新 / 手动安装更新）。
//! - 每个页面的控件 ID 统一登记在 `LOGIN_IDS` / `HOME_IDS` / `PWD_IDS` / `UPDATE_IDS` 中，
//!   新增页面只需：定义一组 ID → 在 `build_ui` 里创建控件 → 加进页面列表 → 在 `on_command` 处理按钮。
//! - 登录成功后才会在后台线程启动本地 Web 服务（见 `server::spawn_background`）。
//! - 检查更新 / 下载更新在后台线程执行，完成后通过窗口自定义消息 `WM_APP_EVENT` 把结果投递回 UI 线程，
//!   不阻塞界面；更新只在用户点击并确认后下载与安装，绝不自动安装或自动重启。
//! - 关闭主窗口（点 × 或 Alt+F4）默认最小化到右下角系统托盘，不退出程序；
//!   右键托盘图标可选择「显示主窗口 / 检查更新 / 退出软件」，真正退出只通过托盘菜单「退出软件」或主页「退出软件」按钮。
//! - 窗口与托盘图标使用学校校徽（多尺寸 ICO 内嵌在程序中，离线可用）。

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, GetDC, GetDeviceCaps, GetSysColor, GetSysColorBrush, ReleaseDC, SetBkColor,
    SetBkMode, SetTextColor, HBRUSH, HFONT, HGDIOBJ, CLEARTYPE_QUALITY, DEFAULT_CHARSET,
    LOGPIXELSX,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, EM_SETSEL, EM_SETMARGINS, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus, VK_ESCAPE};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRect, AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetDlgItem,
    GetMessageW, GetSystemMetrics, GetWindowLongPtrW, GetWindowTextW, IsDialogMessageW, IsIconic,
    LoadCursorW, LoadIconW, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SendMessageW, SetForegroundWindow, SetProcessDPIAware, SetWindowLongPtrW,
    SetWindowTextW, ShowWindow, TrackPopupMenu, TranslateMessage, BN_CLICKED, BS_DEFPUSHBUTTON,
    BS_PUSHBUTTON, CREATESTRUCTW, ES_AUTOHSCROLL, ES_LEFT, ES_PASSWORD, GWLP_USERDATA, HICON, ICON_BIG,
    ICON_SMALL, IDC_ARROW, IDI_APPLICATION, MF_SEPARATOR, MF_STRING, MSG, SM_CXICON, SM_CXSMICON, SW_HIDE, SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_CREATE,
    WM_CTLCOLORSTATIC, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_SETFONT,
    WM_SETICON, WNDCLASSEXW, WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
    WS_TABSTOP, WS_VISIBLE,
};
use windows_sys::Win32::System::Console::AttachConsole;

use crate::api::update::{self, CheckOutcome};
use crate::server::{self, ServerInfo};

// ==================== 版式常量（96 DPI 逻辑像素，运行时按系统 DPI 缩放） ====================

const CLIENT_W: i32 = 560;
const CLIENT_H: i32 = 420;

/// 静态文本样式（避免依赖额外的 feature，直接使用 Win32 数值常量）
const SS_CENTER: u32 = 0x1;
const SS_RIGHT: u32 = 0x2;
const SS_NOPREFIX: u32 = 0x80;
const SS_CENTERIMAGE: u32 = 0x200;
const SS_PATHELLIPSIS: u32 = 0x8000;

const EM_SETLIMITTEXT: u32 = 0x00C5;
const MB_ICONERROR: u32 = 0x10;
const MB_ICONQUESTION: u32 = 0x20;
const MB_YESNO: u32 = 0x4;
const MB_DEFBUTTON2: u32 = 0x100;
const IDYES: i32 = 6;

/// 编辑框 / 滚动条样式（本地数值常量）
const ES_MULTILINE_U: u32 = 0x0004;
const ES_READONLY_U: u32 = 0x0800;
const WS_VSCROLL_U: u32 = 0x0020_0000;

/// 后台线程 → UI 线程的自定义消息（lParam 为 `Box<UiEvent>` 指针）
const WM_APP_EVENT: u32 = 0x8000 + 1;
/// 系统托盘图标回调消息（lParam 低字为鼠标消息，如 WM_RBUTTONUP / WM_LBUTTONUP）
const WM_TRAYICON: u32 = 0x8000 + 2;
/// 托盘图标 ID
const TRAY_UID: u32 = 1;
/// 托盘右键菜单命令
const ID_TRAY_SHOW: i32 = 5001;
const ID_TRAY_CHECK: i32 = 5002;
const ID_TRAY_EXIT: i32 = 5003;

/// 学校校徽图标（多尺寸 ICO：16/20/24/32/40/48/64/128/256，内嵌在程序中，离线可用）
const SCHOOL_LOGO_ICO: &[u8] = include_bytes!("../assets/school_logo.ico");

const COLOR_BTNFACE: i32 = 15; // Win32 系统色：对话框背景

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}
const COLOR_TEXT: COLORREF = rgb(32, 33, 36);
const COLOR_GRAY: COLORREF = rgb(95, 99, 104);
const COLOR_ACCENT: COLORREF = rgb(25, 103, 210);
const COLOR_OK: COLORREF = rgb(22, 140, 60);
const COLOR_ERR: COLORREF = rgb(198, 40, 40);

// ==================== 页面与控件 ID ====================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Login,
    Home,
    ChangePwd,
    Update,
}

// —— 登录页（也是首次设置密码页）——
const ID_LOGIN_TITLE: i32 = 1001;
const ID_LOGIN_SUBTITLE: i32 = 1002;
const ID_LOGIN_USER_LBL: i32 = 1003;
const ID_LOGIN_USER: i32 = 1004;
const ID_LOGIN_PWD_LBL: i32 = 1005;
const ID_LOGIN_PWD: i32 = 1006;
const ID_LOGIN_PWD2_LBL: i32 = 1007;
const ID_LOGIN_PWD2: i32 = 1008;
const ID_LOGIN_ERR: i32 = 1009;
const ID_LOGIN_BTN: i32 = 1010;
const ID_LOGIN_HINT: i32 = 1011;
const LOGIN_IDS: &[i32] = &[
    ID_LOGIN_TITLE,
    ID_LOGIN_SUBTITLE,
    ID_LOGIN_USER_LBL,
    ID_LOGIN_USER,
    ID_LOGIN_PWD_LBL,
    ID_LOGIN_PWD,
    ID_LOGIN_PWD2_LBL,
    ID_LOGIN_PWD2,
    ID_LOGIN_ERR,
    ID_LOGIN_BTN,
    ID_LOGIN_HINT,
];

// —— 主页（服务状态 + 常用操作）——
const ID_HOME_STATUS: i32 = 2001;
const ID_HOME_URL_LBL: i32 = 2002;
const ID_HOME_URL: i32 = 2003;
const ID_HOME_VER_LBL: i32 = 2004;
const ID_HOME_VER: i32 = 2005;
const ID_HOME_DATA_LBL: i32 = 2006;
const ID_HOME_DATA: i32 = 2007;
const ID_HOME_USER_LBL: i32 = 2008;
const ID_HOME_USER: i32 = 2009;
const ID_HOME_OPEN: i32 = 2010;
const ID_HOME_CHANGE: i32 = 2011;
const ID_HOME_EXIT: i32 = 2012;
const ID_HOME_MSG: i32 = 2013;
const ID_HOME_HINT: i32 = 2014;
const ID_HOME_UPDATE: i32 = 2015;
const HOME_IDS: &[i32] = &[
    ID_HOME_STATUS,
    ID_HOME_URL_LBL,
    ID_HOME_URL,
    ID_HOME_VER_LBL,
    ID_HOME_VER,
    ID_HOME_DATA_LBL,
    ID_HOME_DATA,
    ID_HOME_USER_LBL,
    ID_HOME_USER,
    ID_HOME_OPEN,
    ID_HOME_CHANGE,
    ID_HOME_UPDATE,
    ID_HOME_EXIT,
    ID_HOME_MSG,
    ID_HOME_HINT,
];

// —— 修改管理密码页 ——
const ID_PWD_TITLE: i32 = 3001;
const ID_PWD_OLD_LBL: i32 = 3002;
const ID_PWD_OLD: i32 = 3003;
const ID_PWD_NEW_LBL: i32 = 3004;
const ID_PWD_NEW: i32 = 3005;
const ID_PWD_NEW2_LBL: i32 = 3006;
const ID_PWD_NEW2: i32 = 3007;
const ID_PWD_HINT: i32 = 3008;
const ID_PWD_MSG: i32 = 3009;
const ID_PWD_SAVE: i32 = 3010;
const ID_PWD_BACK: i32 = 3011;
const PWD_IDS: &[i32] = &[
    ID_PWD_TITLE,
    ID_PWD_OLD_LBL,
    ID_PWD_OLD,
    ID_PWD_NEW_LBL,
    ID_PWD_NEW,
    ID_PWD_NEW2_LBL,
    ID_PWD_NEW2,
    ID_PWD_HINT,
    ID_PWD_MSG,
    ID_PWD_SAVE,
    ID_PWD_BACK,
];

// —— 检查更新页 ——
const ID_UPD_TITLE: i32 = 4001;
const ID_UPD_CURRENT: i32 = 4002;
const ID_UPD_STATUS: i32 = 4003;
const ID_UPD_INFO: i32 = 4004;
const ID_UPD_INSTALL: i32 = 4006;
const ID_UPD_MANUAL: i32 = 4007;
const ID_UPD_CHECK: i32 = 4008;
const ID_UPD_BACK: i32 = 4009;
const ID_UPD_PROGRESS: i32 = 4010;
const ID_UPD_PROGRESS_TXT: i32 = 4011;
const UPDATE_IDS: &[i32] = &[
    ID_UPD_TITLE,
    ID_UPD_CURRENT,
    ID_UPD_STATUS,
    ID_UPD_INFO,
    ID_UPD_INSTALL,
    ID_UPD_MANUAL,
    ID_UPD_CHECK,
    ID_UPD_BACK,
    ID_UPD_PROGRESS,
    ID_UPD_PROGRESS_TXT,
];

/// 进度条控件样式与消息（msctls_progress32）
const PBS_SMOOTH_U: u32 = 0x0000_0001;
const PBM_SETPOS_U: u32 = 0x0402;
const PBM_SETRANGE32_U: u32 = 0x0406;
/// InitCommonControlsEx 进度条控件标志
const ICC_PROGRESS_CLASS_U: u32 = 0x0000_0020;

/// 后台更新线程投递给 UI 线程的事件
enum UiEvent {
    /// 检查更新完成（Ok=得到结果，Err=本地线程/运行时创建失败；第二项 true 表示由启动时的自动检查触发）
    CheckDone(Result<CheckOutcome, String>, bool),
    /// 下载阶段的进度文字（下载完成、开始安装等）
    InstallProgress(String),
    /// 下载进度更新（已下载/总大小/平均速度）
    DownloadProgress(update::DownloadProgress),
    /// 下载并安装结束：Ok(新版本号) / Err(失败原因)
    InstallDone(Result<String, String>),
}

// ==================== 状态与控件辅助 ====================

struct Ui {
    hwnd: HWND,
    scale: f64,
    font_body: HFONT,
    font_bold: HFONT,
    font_sub: HFONT,
    font_title: HFONT,
    font_status: HFONT,
    font_small: HFONT,
    font_btn: HFONT,
    /// 需要自定义文字颜色的控件（HWND → 颜色），在 WM_CTLCOLORSTATIC 中使用
    colors: HashMap<isize, COLORREF>,
    hinst: *mut c_void,
}

struct GuiState {
    ui: Ui,
    data_dir: PathBuf,
    base_port: u16,
    page: Page,
    /// true 表示尚未设置管理员账号（登录页显示「设置密码」表单）
    init_mode: bool,
    cred_user: Option<String>,
    server: Option<ServerInfo>,
    /// 是否已通过管理员登录（决定更新页「返回」回到主页还是登录页）
    logged_in: bool,
    /// 正在后台检查更新
    checking: bool,
    /// 正在后台下载/安装更新
    installing: bool,
    /// 已在本进程内成功替换为新版本（需手动重启生效）
    installed: bool,
    /// 最近一次检查更新的结果
    outcome: Option<CheckOutcome>,
    /// 最近一次下载/安装更新的失败原因（成功后清空）
    update_err: Option<String>,
    /// 当前下载进度（下载中 Some，开始前/结束后清空）
    progress: Option<update::DownloadProgress>,
    /// 下载完成后的阶段提示（如「正在安装…」）
    stage_msg: Option<String>,
    /// 托盘图标是否已添加到右下角通知区域
    tray_added: bool,
    /// 托盘 / 窗口小图标句柄（学校校徽）
    tray_icon: HICON,
    /// 窗口大图标句柄（学校校徽）
    big_icon: HICON,
    /// Explorer 重启后广播的 "TaskbarCreated" 消息号（用于重建托盘图标）
    taskbar_created_msg: u32,
    /// 本次运行是否已显示过「最小化到托盘」气泡提示
    tray_tip_shown: bool,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

impl Ui {
    fn px(&self, v: i32) -> i32 {
        (v as f64 * self.scale).round() as i32
    }

    unsafe fn make_static(
        &mut self,
        id: i32,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        font: HFONT,
        style: u32,
        color: Option<COLORREF>,
    ) -> HWND {
        let cls = wide("STATIC");
        let txt = wide(text);
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            self.px(x),
            self.px(y),
            self.px(w),
            self.px(h),
            self.hwnd,
            id as usize as *mut c_void,
            self.hinst,
            std::ptr::null(),
        );
        if !hwnd.is_null() {
            SendMessageW(hwnd, WM_SETFONT, font as usize, 1);
            if let Some(c) = color {
                self.colors.insert(hwnd as isize, c);
            }
        }
        hwnd
    }

    unsafe fn make_edit(
        &mut self,
        id: i32,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        password: bool,
        max_chars: usize,
    ) -> HWND {
        let cls = wide("EDIT");
        let txt = wide(text);
        let mut style = (WS_CHILD | WS_VISIBLE | WS_TABSTOP) as u32
            | (ES_LEFT as u32)
            | (ES_AUTOHSCROLL as u32);
        if password {
            style |= ES_PASSWORD as u32;
        }
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            txt.as_ptr(),
            style,
            self.px(x),
            self.px(y),
            self.px(w),
            self.px(h),
            self.hwnd,
            id as usize as *mut c_void,
            self.hinst,
            std::ptr::null(),
        );
        if !hwnd.is_null() {
            SendMessageW(hwnd, WM_SETFONT, self.font_body as usize, 1);
            SendMessageW(hwnd, EM_SETLIMITTEXT, max_chars, 0);
            let margin = (self.px(5) & 0xFFFF) | ((self.px(5) & 0xFFFF) << 16);
            SendMessageW(hwnd, EM_SETMARGINS, 0x3 /* EC_LEFTMARGIN|EC_RIGHTMARGIN */, margin as isize);
        }
        hwnd
    }

    /// 进度条控件（msctls_progress32）：取值范围 0–1000，便于显示到 0.1%
    unsafe fn make_progress(&mut self, id: i32, x: i32, y: i32, w: i32, h: i32) -> HWND {
        let cls = wide("msctls_progress32");
        let txt = wide("");
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            txt.as_ptr(),
            WS_CHILD | WS_VISIBLE | PBS_SMOOTH_U,
            self.px(x),
            self.px(y),
            self.px(w),
            self.px(h),
            self.hwnd,
            id as usize as *mut c_void,
            self.hinst,
            std::ptr::null(),
        );
        if !hwnd.is_null() {
            SendMessageW(hwnd, PBM_SETRANGE32_U, 0, 1000);
            SendMessageW(hwnd, PBM_SETPOS_U, 0, 0);
        }
        hwnd
    }

    /// 只读多行文本框（显示更新说明等长文本，带垂直滚动条）
    unsafe fn make_notes_edit(&mut self, id: i32, x: i32, y: i32, w: i32, h: i32) -> HWND {
        let cls = wide("EDIT");
        let txt = wide("");
        let style = (WS_CHILD | WS_VISIBLE) as u32
            | WS_VSCROLL_U
            | ES_MULTILINE_U
            | ES_READONLY_U
            | (ES_AUTOHSCROLL as u32 & 0);
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            txt.as_ptr(),
            style,
            self.px(x),
            self.px(y),
            self.px(w),
            self.px(h),
            self.hwnd,
            id as usize as *mut c_void,
            self.hinst,
            std::ptr::null(),
        );
        if !hwnd.is_null() {
            SendMessageW(hwnd, WM_SETFONT, self.font_small as usize, 1);
            let margin = (self.px(4) & 0xFFFF) | ((self.px(4) & 0xFFFF) << 16);
            SendMessageW(hwnd, EM_SETMARGINS, 0x3, margin as isize);
        }
        hwnd
    }

    unsafe fn make_button(
        &mut self,
        id: i32,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        default: bool,
        font: HFONT,
    ) -> HWND {
        let cls = wide("BUTTON");
        let txt = wide(text);
        let style = (WS_CHILD | WS_VISIBLE | WS_TABSTOP) as u32
            | if default {
                BS_DEFPUSHBUTTON as u32
            } else {
                BS_PUSHBUTTON as u32
            };
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            txt.as_ptr(),
            style,
            self.px(x),
            self.px(y),
            self.px(w),
            self.px(h),
            self.hwnd,
            id as usize as *mut c_void,
            self.hinst,
            std::ptr::null(),
        );
        if !hwnd.is_null() {
            SendMessageW(hwnd, WM_SETFONT, font as usize, 1);
        }
        hwnd
    }
}

unsafe fn get_text(hwnd: HWND, id: i32) -> String {
    let h = GetDlgItem(hwnd, id);
    let mut buf = [0u16; 512];
    let n = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
    if n <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..n as usize])
}

unsafe fn set_text(hwnd: HWND, id: i32, s: &str) {
    let h = GetDlgItem(hwnd, id);
    if h.is_null() {
        return;
    }
    let w = wide(s);
    SetWindowTextW(h, w.as_ptr());
}

/// 清空输入框（密码框等）
unsafe fn clear_edits(hwnd: HWND, ids: &[i32]) {
    for &id in ids {
        set_text(hwnd, id, "");
    }
}

/// 聚焦输入框并全选（方便直接重新输入）
unsafe fn focus_select(hwnd: HWND, id: i32) {
    let h = GetDlgItem(hwnd, id);
    if !h.is_null() {
        SetFocus(h);
        SendMessageW(h, EM_SETSEL, 0, -1);
    }
}

/// 聚焦按钮（不选中文本）
unsafe fn focus_ctrl(hwnd: HWND, id: i32) {
    let h = GetDlgItem(hwnd, id);
    if !h.is_null() {
        SetFocus(h);
    }
}

/// 在底部反馈标签上显示一行提示（绿色=成功，红色=错误）
unsafe fn set_feedback(st: *mut GuiState, id: i32, text: &str, ok: bool) {
    set_label_color(st, id, text, if ok { COLOR_OK } else { COLOR_ERR });
}

/// 设置静态文本内容与颜色（用于更新状态等需要多种颜色提示的标签）
unsafe fn set_label_color(st: *mut GuiState, id: i32, text: &str, color: COLORREF) {
    let hwnd = (*st).ui.hwnd;
    let h = GetDlgItem(hwnd, id);
    if h.is_null() {
        return;
    }
    (*st).ui.colors.insert(h as isize, color);
    let w = wide(text);
    SetWindowTextW(h, w.as_ptr());
}

/// 启用/禁用按钮或其它控件
unsafe fn set_enabled(hwnd: HWND, id: i32, enabled: bool) {
    let h = GetDlgItem(hwnd, id);
    if !h.is_null() {
        EnableWindow(h, if enabled { 1 } else { 0 });
    }
}

/// 显示/隐藏控件
unsafe fn set_visible(hwnd: HWND, id: i32, visible: bool) {
    let h = GetDlgItem(hwnd, id);
    if !h.is_null() {
        ShowWindow(h, if visible { SW_SHOW } else { SW_HIDE });
    }
}

/// 把字节数格式化为易读大小
fn fmt_size(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

fn show_error_box(text: &str) {
    unsafe {
        let caption = wide("研究生复试管理系统");
        let msg = wide(text);
        MessageBoxW(
            std::ptr::null_mut(),
            msg.as_ptr(),
            caption.as_ptr(),
            MB_ICONERROR,
        );
    }
}

// ==================== 页面切换 ====================

unsafe fn apply_login_mode(st: *mut GuiState) {
    let hwnd = (*st).ui.hwnd;
    let init_mode = (*st).init_mode;
    if init_mode {
        set_text(hwnd, ID_LOGIN_SUBTITLE, "首次使用，请设置管理员账号与密码");
        set_text(hwnd, ID_LOGIN_PWD_LBL, "设置密码");
        set_text(hwnd, ID_LOGIN_BTN, "设置密码并登录");
        ShowWindow(GetDlgItem(hwnd, ID_LOGIN_PWD2_LBL), SW_SHOW);
        ShowWindow(GetDlgItem(hwnd, ID_LOGIN_PWD2), SW_SHOW);
    } else {
        set_text(hwnd, ID_LOGIN_SUBTITLE, "管理员登录");
        set_text(hwnd, ID_LOGIN_PWD_LBL, "密码");
        set_text(hwnd, ID_LOGIN_BTN, "登 录");
        ShowWindow(GetDlgItem(hwnd, ID_LOGIN_PWD2_LBL), SW_HIDE);
        ShowWindow(GetDlgItem(hwnd, ID_LOGIN_PWD2), SW_HIDE);
    }
}

unsafe fn apply_page(st: *mut GuiState, page: Page) {
    let hwnd = (*st).ui.hwnd;
    (*st).page = page;
    let pages: [(Page, &[i32]); 4] = [
        (Page::Login, LOGIN_IDS),
        (Page::Home, HOME_IDS),
        (Page::ChangePwd, PWD_IDS),
        (Page::Update, UPDATE_IDS),
    ];
    for (p, ids) in pages {
        for &id in ids {
            let h = GetDlgItem(hwnd, id);
            if !h.is_null() {
                ShowWindow(h, if p == page { SW_SHOW } else { SW_HIDE });
            }
        }
    }
    if page == Page::Login {
        apply_login_mode(st);
    }
    if page == Page::Update {
        refresh_update_ui(st);
    }
}

// ==================== 界面构建 ====================

unsafe fn build_ui(st: *mut GuiState) {
    let scale = (*st).ui.scale;
    let hinst = (*st).ui.hinst;
    let face = wide("Microsoft YaHei UI");
    let mk = |px: f64, weight: i32| -> HFONT {
        CreateFontW(
            -(px * scale).round() as i32,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            face.as_ptr(),
        )
    };
    {
        let ui = &mut (*st).ui;
        ui.font_body = mk(14.0, 400);
        ui.font_bold = mk(14.0, 700);
        ui.font_sub = mk(16.0, 400);
        ui.font_title = mk(22.0, 700);
        ui.font_status = mk(19.0, 700);
        ui.font_small = mk(12.0, 400);
        ui.font_btn = mk(15.0, 700);
        let _ = hinst;
    }

    let body = (*st).ui.font_body;
    let bold = (*st).ui.font_bold;
    let sub = (*st).ui.font_sub;
    let title = (*st).ui.font_title;
    let status = (*st).ui.font_status;
    let small = (*st).ui.font_small;
    let btn = (*st).ui.font_btn;

    let default_user = (*st).cred_user.clone().unwrap_or_else(|| "admin".to_string());
    let data_dir_text = (*st).data_dir.display().to_string();
    let version_text = format!("v{}（Rust 轻量版）", env!("CARGO_PKG_VERSION"));

    let ui = &mut (*st).ui;

    // ---------- 登录页 ----------
    ui.make_static(ID_LOGIN_TITLE, "研究生复试管理系统", 30, 40, 500, 42, title, SS_CENTER | SS_NOPREFIX, Some(COLOR_TEXT));
    ui.make_static(ID_LOGIN_SUBTITLE, "管理员登录", 30, 90, 500, 26, sub, SS_CENTER | SS_NOPREFIX, Some(COLOR_GRAY));
    ui.make_static(ID_LOGIN_USER_LBL, "用户名", 138, 152, 82, 26, body, SS_RIGHT | SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_TEXT));
    ui.make_edit(ID_LOGIN_USER, &default_user, 228, 148, 240, 30, false, 32);
    ui.make_static(ID_LOGIN_PWD_LBL, "密码", 138, 200, 82, 26, body, SS_RIGHT | SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_TEXT));
    ui.make_edit(ID_LOGIN_PWD, "", 228, 196, 240, 30, true, 64);
    ui.make_static(ID_LOGIN_PWD2_LBL, "确认密码", 138, 248, 82, 26, body, SS_RIGHT | SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_TEXT));
    ui.make_edit(ID_LOGIN_PWD2, "", 228, 244, 240, 30, true, 64);
    ui.make_static(ID_LOGIN_ERR, "", 118, 286, 460, 24, small, SS_CENTER | SS_NOPREFIX, Some(COLOR_ERR));
    ui.make_button(ID_LOGIN_BTN, "登 录", 228, 320, 160, 40, true, btn);
    ui.make_static(
        ID_LOGIN_HINT,
        "密码仅保存在本机数据目录；忘记密码可删除该目录下 admin_auth.json 后重新设置",
        30,
        382,
        500,
        22,
        small,
        SS_CENTER | SS_NOPREFIX,
        Some(COLOR_GRAY),
    );

    // ---------- 主页 ----------
    ui.make_static(ID_HOME_STATUS, "● 服务运行中", 40, 28, 480, 34, status, SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_OK));
    ui.make_static(ID_HOME_URL_LBL, "访问地址", 40, 86, 72, 24, body, SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_GRAY));
    ui.make_static(ID_HOME_URL, "", 118, 84, 402, 26, bold, SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_ACCENT));
    ui.make_static(ID_HOME_VER_LBL, "软件版本", 40, 122, 72, 24, body, SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_GRAY));
    ui.make_static(ID_HOME_VER, &version_text, 118, 122, 402, 24, body, SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_TEXT));
    ui.make_static(ID_HOME_DATA_LBL, "数据目录", 40, 150, 72, 24, body, SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_GRAY));
    ui.make_static(ID_HOME_DATA, &data_dir_text, 118, 150, 402, 24, body, SS_CENTERIMAGE | SS_PATHELLIPSIS | SS_NOPREFIX, Some(COLOR_TEXT));
    ui.make_static(ID_HOME_USER_LBL, "管理账号", 40, 178, 72, 24, body, SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_GRAY));
    ui.make_static(ID_HOME_USER, &default_user, 118, 178, 402, 24, body, SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_TEXT));
    ui.make_button(ID_HOME_OPEN, "打开网页界面", 40, 216, 480, 46, true, btn);
    ui.make_button(ID_HOME_CHANGE, "修改管理密码", 40, 276, 152, 38, false, body);
    ui.make_button(ID_HOME_UPDATE, "检查更新", 204, 276, 152, 38, false, body);
    ui.make_button(ID_HOME_EXIT, "退出软件", 368, 276, 152, 38, false, body);
    ui.make_static(ID_HOME_MSG, "", 40, 330, 480, 22, small, SS_CENTER | SS_NOPREFIX, Some(COLOR_OK));
    ui.make_static(
        ID_HOME_HINT,
        "关闭本窗口或点击「退出软件」将停止本地服务并退出程序。\n所有数据均保存在本机，完全离线可用。",
        40,
        360,
        480,
        40,
        small,
        SS_NOPREFIX,
        Some(COLOR_GRAY),
    );

    // ---------- 修改管理密码页 ----------
    ui.make_static(ID_PWD_TITLE, "修改管理密码", 40, 34, 480, 36, title, SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_TEXT));
    ui.make_static(ID_PWD_OLD_LBL, "原密码", 40, 98, 108, 26, body, SS_RIGHT | SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_TEXT));
    ui.make_edit(ID_PWD_OLD, "", 156, 94, 364, 30, true, 64);
    ui.make_static(ID_PWD_NEW_LBL, "新密码", 40, 146, 108, 26, body, SS_RIGHT | SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_TEXT));
    ui.make_edit(ID_PWD_NEW, "", 156, 142, 364, 30, true, 64);
    ui.make_static(ID_PWD_NEW2_LBL, "确认新密码", 40, 194, 108, 26, body, SS_RIGHT | SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_TEXT));
    ui.make_edit(ID_PWD_NEW2, "", 156, 190, 364, 30, true, 64);
    ui.make_static(
        ID_PWD_HINT,
        "密码长度 6–64 位，不能包含空格、不能与用户名相同，\n也不能与原密码相同。",
        156,
        228,
        364,
        38,
        small,
        SS_NOPREFIX,
        Some(COLOR_GRAY),
    );
    ui.make_static(ID_PWD_MSG, "", 40, 272, 480, 24, small, SS_CENTER | SS_NOPREFIX, Some(COLOR_ERR));
    ui.make_button(ID_PWD_SAVE, "保存修改", 272, 308, 118, 38, true, body);
    ui.make_button(ID_PWD_BACK, "返回", 402, 308, 118, 38, false, body);

    // ---------- 检查更新页 ----------
    ui.make_static(ID_UPD_TITLE, "检查更新", 40, 22, 480, 34, title, SS_CENTERIMAGE | SS_NOPREFIX, Some(COLOR_TEXT));
    let cur_text = format!(
        "当前版本：v{}（Rust 轻量版） · 完全离线可用",
        env!("CARGO_PKG_VERSION")
    );
    ui.make_static(ID_UPD_CURRENT, &cur_text, 40, 58, 480, 22, body, SS_NOPREFIX, Some(COLOR_GRAY));
    ui.make_static(
        ID_UPD_STATUS,
        "点击「重新检查更新」可随时查询是否有新版本。\n每次启动打开登录界面时都会自动检查一次；\n发现新版本会弹窗询问，确认后才会下载并替换旧版本，不会自动重启。",
        40,
        84,
        480,
        62,
        body,
        SS_NOPREFIX,
        Some(COLOR_GRAY),
    );
    // 更新详情与更新说明统一放在只读多行框内（自带滚动条，文字换行不会与按钮重叠）
    ui.make_notes_edit(ID_UPD_INFO, 40, 148, 480, 102);
    // 下载进度条 + 进度明细（仅在下载/安装/已安装时显示，平时隐藏）
    ui.make_progress(ID_UPD_PROGRESS, 40, 258, 480, 18);
    ui.make_static(
        ID_UPD_PROGRESS_TXT,
        "",
        40,
        280,
        480,
        20,
        small,
        SS_NOPREFIX,
        Some(COLOR_ACCENT),
    );
    ui.make_button(ID_UPD_INSTALL, "下载并安装此更新", 40, 306, 220, 36, true, body);
    ui.make_button(ID_UPD_MANUAL, "前往 GitHub 手动下载", 272, 306, 248, 36, false, body);
    ui.make_button(ID_UPD_CHECK, "重新检查更新", 40, 352, 150, 36, false, body);
    ui.make_button(ID_UPD_BACK, "返回", 398, 352, 122, 36, false, body);
}

// ==================== 按钮业务逻辑 ====================

/// 登录 / 首次设置密码：校验 → 启动本地服务 → 进入主页
unsafe fn on_login(st: *mut GuiState) {
    let hwnd = (*st).ui.hwnd;
    let user = get_text(hwnd, ID_LOGIN_USER).trim().to_string();
    let pwd = get_text(hwnd, ID_LOGIN_PWD);

    if (*st).init_mode {
        let pwd2 = get_text(hwnd, ID_LOGIN_PWD2);
        if let Err(e) = crate::auth::validate_username(&user) {
            set_feedback(st, ID_LOGIN_ERR, &e, false);
            focus_select(hwnd, ID_LOGIN_USER);
            return;
        }
        if pwd.is_empty() {
            set_feedback(st, ID_LOGIN_ERR, "请设置密码", false);
            focus_select(hwnd, ID_LOGIN_PWD);
            return;
        }
        if let Err(e) = crate::auth::validate_password(&pwd, &user) {
            set_feedback(st, ID_LOGIN_ERR, &e, false);
            focus_select(hwnd, ID_LOGIN_PWD);
            return;
        }
        if pwd2.is_empty() {
            set_feedback(st, ID_LOGIN_ERR, "请再次输入密码", false);
            focus_select(hwnd, ID_LOGIN_PWD2);
            return;
        }
        if pwd != pwd2 {
            set_feedback(st, ID_LOGIN_ERR, "两次输入的密码不一致", false);
            focus_select(hwnd, ID_LOGIN_PWD2);
            return;
        }
        if let Err(e) = crate::auth::set_credentials(&(*st).data_dir, &user, &pwd) {
            set_feedback(st, ID_LOGIN_ERR, &format!("保存管理员凭据失败：{}", e), false);
            return;
        }
        (*st).init_mode = false;
        (*st).cred_user = Some(user.clone());
        set_text(hwnd, ID_HOME_USER, &user);
    } else {
        if user.is_empty() {
            set_feedback(st, ID_LOGIN_ERR, "请输入用户名", false);
            focus_select(hwnd, ID_LOGIN_USER);
            return;
        }
        if pwd.is_empty() {
            set_feedback(st, ID_LOGIN_ERR, "请输入密码", false);
            focus_select(hwnd, ID_LOGIN_PWD);
            return;
        }
        match crate::auth::verify(&(*st).data_dir, &user, &pwd) {
            Ok(true) => {}
            Ok(false) => {
                set_feedback(st, ID_LOGIN_ERR, "用户名或密码错误", false);
                clear_edits(hwnd, &[ID_LOGIN_PWD]);
                focus_select(hwnd, ID_LOGIN_PWD);
                return;
            }
            Err(e) => {
                set_feedback(st, ID_LOGIN_ERR, &format!("登录失败：{}", e), false);
                return;
            }
        }
    }

    // 启动本地服务（整个进程生命周期只启动一次）
    if (*st).server.is_none() {
        match server::spawn_background((*st).data_dir.clone(), (*st).base_port) {
            Ok(info) => (*st).server = Some(info),
            Err(e) => {
                set_feedback(st, ID_LOGIN_ERR, &format!("服务启动失败：{}", e), false);
                clear_edits(hwnd, &[ID_LOGIN_PWD]);
                return;
            }
        }
    }

    clear_edits(hwnd, &[ID_LOGIN_PWD, ID_LOGIN_PWD2]);
    set_feedback(st, ID_LOGIN_ERR, "", true);
    let (url, port, dir_text) = match &(*st).server {
        Some(i) => (i.url.clone(), i.port, i.data_dir.display().to_string()),
        None => return,
    };
    set_text(hwnd, ID_HOME_URL, &url);
    set_text(hwnd, ID_HOME_DATA, &dir_text);
    (*st).logged_in = true;
    apply_page(st, Page::Home);
    focus_ctrl(hwnd, ID_HOME_OPEN);

    // 与旧版「启动后自动打开浏览器」保持一致：登录成功后自动打开网页界面
    match open::that(&url) {
        Ok(()) => set_feedback(
            st,
            ID_HOME_MSG,
            &format!("登录成功，本地服务已启动（端口 {}），已打开网页界面", port),
            true,
        ),
        Err(_) => set_feedback(
            st,
            ID_HOME_MSG,
            "登录成功，本地服务已启动；未能自动打开浏览器，请点击「打开网页界面」",
            true,
        ),
    }
}

unsafe fn on_open_web(st: *mut GuiState) {
    let Some(info) = &(*st).server else {
        set_feedback(st, ID_HOME_MSG, "本地服务尚未启动", false);
        return;
    };
    match open::that(&info.url) {
        Ok(()) => set_feedback(st, ID_HOME_MSG, &format!("已在默认浏览器中打开：{}", info.url), true),
        Err(e) => set_feedback(
            st,
            ID_HOME_MSG,
            &format!("无法打开浏览器（{}），请手动访问：{}", e, info.url),
            false,
        ),
    }
}

unsafe fn on_change_pwd(st: *mut GuiState) {
    let hwnd = (*st).ui.hwnd;
    let old = get_text(hwnd, ID_PWD_OLD);
    let new = get_text(hwnd, ID_PWD_NEW);
    let new2 = get_text(hwnd, ID_PWD_NEW2);
    match crate::auth::change_password(&(*st).data_dir, &old, &new, &new2) {
        Ok(()) => {
            clear_edits(hwnd, &[ID_PWD_OLD, ID_PWD_NEW, ID_PWD_NEW2]);
            set_feedback(st, ID_PWD_MSG, "密码修改成功，下次登录请使用新密码", true);
            focus_select(hwnd, ID_PWD_OLD);
        }
        Err(e) => {
            set_feedback(st, ID_PWD_MSG, &e, false);
        }
    }
}

// ==================== 检查更新 / 下载安装（后台线程 + WM_APP_EVENT 回传） ====================

/// 从后台线程把事件投递回 UI 线程
unsafe fn post_event(hwnd: HWND, ev: UiEvent) {
    let ptr = Box::into_raw(Box::new(ev));
    if PostMessageW(hwnd, WM_APP_EVENT, 0, ptr as isize) == 0 {
        // 窗口已销毁：释放事件，避免泄漏
        drop(Box::from_raw(ptr));
    }
}

/// 组装更新详情文本（版本、发布时间、安装包大小、SHA-256 与更新说明），显示在下方的只读多行框中
fn build_info_text(o: &CheckOutcome) -> String {
    let date: String = o.published_at.chars().take(10).collect();
    let source_note = if o.source == "mirror" { "（经国内镜像获取）" } else { "" };
    let mut s = String::new();
    s.push_str(&format!("最新版本：v{}（{}）\r\n", o.latest, o.tag));
    s.push_str(&format!(
        "发布时间：{}{}\r\n",
        if date.is_empty() { "未知" } else { &date },
        source_note
    ));
    s.push_str(&format!("安装包：ExamSystem.exe，大小 {}\r\n", fmt_size(o.asset_size)));
    if !o.sha256.is_empty() {
        s.push_str(&format!("SHA-256：{}\r\n", o.sha256));
    }
    s.push_str("\r\n更新说明：\r\n");
    let notes = o.notes.trim();
    if notes.is_empty() {
        s.push_str("（本次发布未提供更新说明）\r\n");
    } else {
        s.push_str(&notes.replace("\r\n", "\n").replace('\n', "\r\n"));
        s.push_str("\r\n");
    }
    s
}

/// 根据当前下载/安装状态刷新进度条与进度明细文字（非下载/安装阶段隐藏）
unsafe fn refresh_progress_ui(st: *mut GuiState) {
    let hwnd = (*st).ui.hwnd;
    let show = (*st).installing || (*st).installed;
    set_visible(hwnd, ID_UPD_PROGRESS, show);
    set_visible(hwnd, ID_UPD_PROGRESS_TXT, show);
    if !show {
        return;
    }
    let (permille, txt, color) = if (*st).installed {
        (1000u32, "安装完成（100%），退出软件后重新打开即可生效".to_string(), COLOR_OK)
    } else if let Some(msg) = (*st).stage_msg.clone() {
        (1000u32, msg, COLOR_ACCENT)
    } else if let Some(p) = (*st).progress.clone() {
        let permille = if p.total > 0 {
            ((p.downloaded.min(p.total) * 1000) / p.total) as u32
        } else {
            0
        };
        let pct = permille / 10;
        let txt = if p.total > 0 {
            format!(
                "已下载 {} / {}（{}%），平均速度 {}/s",
                fmt_size(p.downloaded),
                fmt_size(p.total),
                pct,
                fmt_size(p.speed_bps)
            )
        } else {
            format!("已下载 {}，平均速度 {}/s", fmt_size(p.downloaded), fmt_size(p.speed_bps))
        };
        (permille, txt, COLOR_ACCENT)
    } else {
        (0u32, String::new(), COLOR_GRAY)
    };
    let bar = GetDlgItem(hwnd, ID_UPD_PROGRESS);
    if !bar.is_null() {
        SendMessageW(bar, PBM_SETPOS_U, permille as usize, 0);
    }
    set_label_color(st, ID_UPD_PROGRESS_TXT, &txt, color);
}

/// 根据当前状态刷新「检查更新」页：状态文字、更新详情框与按钮可用性
unsafe fn refresh_update_ui(st: *mut GuiState) {
    let hwnd = (*st).ui.hwnd;
    let installed = (*st).installed;
    let checking = (*st).checking;
    let installing = (*st).installing;
    let busy = checking || installing;
    let current = env!("CARGO_PKG_VERSION");

    let mut has_update = false;
    let mut show_info = false;
    let mut can_manual = false;
    let mut info_text = String::new();

    if installed {
        set_label_color(
            st,
            ID_UPD_STATUS,
            "新版本已安装完成，旧版本已替换。请退出软件后重新打开即可生效。\n（右键右下角托盘图标选择「退出软件」；已登录时也可在主页点击「退出软件」）",
            COLOR_OK,
        );
    } else if let Some(err) = (*st).update_err.clone() {
        set_label_color(
            st,
            ID_UPD_STATUS,
            &format!("更新失败：{}。当前版本 v{} 仍可正常使用，可稍后重试。", err, current),
            COLOR_ERR,
        );
        if let Some(o) = &(*st).outcome {
            if o.available && o.has_update {
                has_update = true;
                can_manual = !o.html_url.is_empty();
                info_text = build_info_text(o);
                show_info = true;
            }
        }
    } else if let Some(o) = (*st).outcome.clone() {
        if o.available {
            if o.has_update {
                has_update = true;
                can_manual = !o.html_url.is_empty();
                info_text = build_info_text(&o);
                if !busy {
                    show_info = true;
                    set_label_color(
                        st,
                        ID_UPD_STATUS,
                        &format!("发现新版本：v{}（当前版本 v{}）", o.latest, o.current),
                        COLOR_ACCENT,
                    );
                }
            } else if !busy {
                set_label_color(
                    st,
                    ID_UPD_STATUS,
                    &format!("已是最新版本（当前 v{}，更新源最新 v{}），无需更新。", o.current, o.latest),
                    COLOR_OK,
                );
            }
        } else if !busy {
            set_label_color(
                st,
                ID_UPD_STATUS,
                "检查不可用：当前无法连接更新源。\n可能离线、被网络限制或更新源暂不可用；不影响离线使用其它功能，\n网络恢复后可点击「重新检查更新」。",
                COLOR_ERR,
            );
        }
    }

    let on_page = (*st).page == Page::Update;
    let show = show_info && on_page;
    set_text(hwnd, ID_UPD_INFO, if show { &info_text } else { "" });
    set_visible(hwnd, ID_UPD_INFO, show);

    set_enabled(hwnd, ID_UPD_CHECK, !busy && !installed);
    set_enabled(hwnd, ID_UPD_BACK, !installing);
    set_enabled(hwnd, ID_UPD_INSTALL, has_update && !busy && !installed);
    set_enabled(hwnd, ID_UPD_MANUAL, can_manual && !installed);
    refresh_progress_ui(st);
}

/// 触发一次后台检查更新（启动时的自动检查或用户手动点击调用；失败不影响其它功能）
unsafe fn start_check(st: *mut GuiState, is_auto: bool) {
    if (*st).checking || (*st).installing || (*st).installed {
        return;
    }
    (*st).checking = true;
    if !is_auto {
        (*st).update_err = None;
    }
    // 自动检查时若用户正停在更新页也显示检查中；在其它页面则只更新隐藏控件
    set_label_color(st, ID_UPD_STATUS, "正在检查更新，请稍候…", COLOR_ACCENT);
    refresh_update_ui(st);
    let hwnd_val = (*st).ui.hwnd as usize;
    std::thread::spawn(move || {
        let hwnd = hwnd_val as HWND;
        let res = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => Ok(rt.block_on(update::check_update_impl())),
            Err(e) => Err(format!("初始化检查线程失败：{}", e)),
        };
        unsafe { post_event(hwnd, UiEvent::CheckDone(res, is_auto)) };
    });
}

/// 启动时（打开登录窗口、登录之前）自动检查一次更新：
/// - 每次启动都会在后台线程静默检查一次（不设时间间隔，不阻塞界面；离线或更新源不可达时不弹窗、不打扰）
/// - 只有发现新版本时才在登录界面弹窗询问用户是否现在下载并安装；确认后下载、校验并替换旧版本
unsafe fn maybe_auto_check(st: *mut GuiState) {
    if (*st).checking || (*st).installing || (*st).installed || (*st).outcome.is_some() {
        return;
    }
    start_check(st, true);
}

/// 打开更新页并立即发起一次手动检查更新（主页「检查更新」按钮与托盘菜单「检查更新」共用）
unsafe fn open_update_page_and_check(st: *mut GuiState) {
    let hwnd = (*st).ui.hwnd;
    apply_page(st, Page::Update);
    // 明确的用户操作：只要当前空闲就重新检查一次
    if !(*st).installed && !(*st).checking && !(*st).installing {
        start_check(st, false);
    }
    if (*st).checking || (*st).installing {
        focus_ctrl(hwnd, ID_UPD_BACK);
    } else {
        focus_ctrl(hwnd, ID_UPD_CHECK);
    }
}

/// 用户点击「下载并安装此更新」：弹出确认框 → 确认后在后台线程下载、校验并安装
unsafe fn on_install_click(st: *mut GuiState) {
    if (*st).checking || (*st).installing || (*st).installed {
        return;
    }
    let Some(o) = (*st).outcome.clone() else {
        return;
    };
    if !(o.available && o.has_update) {
        return;
    }
    let hwnd = (*st).ui.hwnd;
    let msg = format!(
        "确定要下载并安装新版本 v{} 吗？\n\n• 下载完成后会自动校验文件大小与 SHA-256\n• 校验通过后替换当前程序，旧版本保留为备份（失败会自动还原）\n• 安装完成后不会自动重启，需手动退出并重新打开软件（右键托盘图标→退出软件）\n• 更新包大小约 {}",
        o.latest,
        fmt_size(o.asset_size)
    );
    let caption = wide("确认安装更新");
    let text = wide(&msg);
    let r = MessageBoxW(hwnd, text.as_ptr(), caption.as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2);
    if r != IDYES {
        return;
    }
    begin_install(st, &o);
}

/// 启动时自动检查发现新版本时弹窗询问是否更新（仅用户选择「是」才下载安装）
unsafe fn show_update_prompt(st: *mut GuiState, o: &CheckOutcome) {
    let hwnd = (*st).ui.hwnd;
    let date: String = o.published_at.chars().take(10).collect();
    let msg = format!(
        "发现新版本 v{}（当前版本 v{}）\n\n发布时间：{}\n更新包大小：{}\n\n是否现在下载并安装更新？\n\n• 下载完成后会自动校验文件大小与 SHA-256\n• 安装完成后不会自动重启，需手动退出并重新打开软件（右键托盘图标→退出软件）\n• 选择「否」不影响使用，之后可随时在主页点击「检查更新」安装",
        o.latest,
        o.current,
        if date.is_empty() { "未知" } else { &date },
        fmt_size(o.asset_size)
    );
    let caption = wide("发现新版本");
    let text = wide(&msg);
    let r = MessageBoxW(hwnd, text.as_ptr(), caption.as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2);
    if r == IDYES {
        apply_page(st, Page::Update);
        begin_install(st, o);
        focus_ctrl(hwnd, ID_UPD_BACK);
    } else if (*st).page == Page::Home {
        // 用户暂不更新：停留主页，仅留一条不打扰的提示（登录页上则不打扰，登录后可在更新页查看）
        set_label_color(
            st,
            ID_HOME_MSG,
            &format!("发现新版本 v{}，可随时点击「检查更新」查看并安装", o.latest),
            COLOR_ACCENT,
        );
    }
}

/// 开始下载并安装更新（调用前已完成用户确认）：后台线程下载 → 校验 → 替换，不自动重启
unsafe fn begin_install(st: *mut GuiState, o: &CheckOutcome) {
    if (*st).checking || (*st).installing || (*st).installed {
        return;
    }
    if !(o.available && o.has_update) {
        return;
    }
    let hwnd = (*st).ui.hwnd;
    (*st).installing = true;
    (*st).update_err = None;
    (*st).progress = Some(update::DownloadProgress {
        downloaded: 0,
        total: o.asset_size,
        speed_bps: 0,
    });
    (*st).stage_msg = None;
    set_label_color(
        st,
        ID_UPD_STATUS,
        &format!("正在连接更新源并下载更新包（约 {}），请稍候…", fmt_size(o.asset_size)),
        COLOR_ACCENT,
    );
    refresh_update_ui(st);

    let hwnd_val = hwnd as usize;
    std::thread::spawn(move || {
        let h = hwnd_val as HWND;
        let res: Result<String, String> = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => {
                let dl = rt.block_on(update::download_update_with_progress(|p| unsafe {
                    post_event(hwnd_val as HWND, UiEvent::DownloadProgress(p));
                }));
                match dl {
                    Ok(d) => {
                        unsafe {
                            post_event(
                                h,
                                UiEvent::InstallProgress(format!("更新包已下载并通过校验（{}），正在安装…", fmt_size(d.size as u64))),
                            )
                        };
                        match update::install_update_impl() {
                            Ok(v) => Ok(v),
                            Err((_, msg)) => Err(msg),
                        }
                    }
                    Err((_, msg)) => Err(msg),
                }
            }
            Err(e) => Err(format!("初始化下载线程失败：{}", e)),
        };
        unsafe { post_event(h, UiEvent::InstallDone(res)) };
    });
}

/// 更新页「前往 GitHub 手动下载」
unsafe fn on_manual_download(st: *mut GuiState) {
    let url = (*st)
        .outcome
        .as_ref()
        .map(|o| o.html_url.clone())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| "https://github.com/hbnnwwt/Exam_v5.0/releases".to_string());
    if open::that(&url).is_err() {
        set_label_color(st, ID_UPD_STATUS, &format!("无法打开浏览器，请手动访问：{}", url), COLOR_ERR);
    }
}

/// 处理后台线程投递回来的更新事件（在 UI 线程执行）
unsafe fn on_update_event(st: *mut GuiState, ev: UiEvent) {
    match ev {
        UiEvent::CheckDone(res, is_auto) => {
            (*st).checking = false;
            let outcome = match res {
                Ok(o) => o,
                Err(e) => CheckOutcome {
                    current: env!("CARGO_PKG_VERSION").to_string(),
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
                    reason: e,
                },
            };
            let can_prompt = (*st).page == Page::Login || (*st).page == Page::Home;
            let prompt = is_auto && outcome.available && outcome.has_update && !(*st).installed && can_prompt;
            (*st).outcome = Some(outcome);
            refresh_update_ui(st);
            if prompt {
                if let Some(o) = (*st).outcome.clone() {
                    show_update_prompt(st, &o);
                }
            }
        }
        UiEvent::DownloadProgress(p) => {
            let pct = if p.total > 0 {
                (p.downloaded.min(p.total) * 100 / p.total) as u32
            } else {
                0
            };
            let status = if p.total > 0 {
                format!(
                    "正在下载更新包 {}%（{} / {}），请稍候…",
                    pct,
                    fmt_size(p.downloaded),
                    fmt_size(p.total)
                )
            } else {
                format!("正在下载更新包（已下载 {}），请稍候…", fmt_size(p.downloaded))
            };
            (*st).progress = Some(p);
            set_label_color(st, ID_UPD_STATUS, &status, COLOR_ACCENT);
            refresh_progress_ui(st);
        }
        UiEvent::InstallProgress(msg) => {
            (*st).stage_msg = Some(msg.clone());
            set_label_color(st, ID_UPD_STATUS, &msg, COLOR_ACCENT);
            refresh_update_ui(st);
        }
        UiEvent::InstallDone(res) => {
            (*st).installing = false;
            (*st).progress = None;
            (*st).stage_msg = None;
            match res {
                Ok(_ver) => {
                    (*st).installed = true;
                    (*st).update_err = None;
                    (*st).outcome = None;
                }
                Err(e) => {
                    (*st).update_err = Some(e);
                }
            }
            refresh_update_ui(st);
        }
    }
}

unsafe fn on_command(st: *mut GuiState, id: i32) {
    let hwnd = (*st).ui.hwnd;
    match id {
        ID_LOGIN_BTN => on_login(st),
        ID_HOME_OPEN => on_open_web(st),
        ID_HOME_CHANGE => {
            clear_edits(hwnd, &[ID_PWD_OLD, ID_PWD_NEW, ID_PWD_NEW2]);
            set_feedback(st, ID_PWD_MSG, "", true);
            apply_page(st, Page::ChangePwd);
            focus_select(hwnd, ID_PWD_OLD);
        }
        ID_HOME_EXIT => {
            exit_app(st);
        }
        ID_PWD_SAVE => on_change_pwd(st),
        ID_PWD_BACK => {
            set_feedback(st, ID_PWD_MSG, "", true);
            apply_page(st, Page::Home);
            focus_ctrl(hwnd, ID_HOME_OPEN);
        }
        ID_HOME_UPDATE => open_update_page_and_check(st),
        ID_UPD_CHECK => {
            start_check(st, false);
            if (*st).checking {
                focus_ctrl(hwnd, ID_UPD_BACK);
            }
        }
        ID_UPD_INSTALL => on_install_click(st),
        ID_UPD_MANUAL => on_manual_download(st),
        ID_UPD_BACK => {
            if (*st).logged_in {
                apply_page(st, Page::Home);
                focus_ctrl(hwnd, ID_HOME_OPEN);
            } else {
                // 登录前（启动自动检查弹窗选择「是」后进入更新页）返回登录页
                apply_page(st, Page::Login);
                if (*st).init_mode {
                    focus_select(hwnd, ID_LOGIN_USER);
                } else {
                    focus_select(hwnd, ID_LOGIN_PWD);
                }
            }
        }
        _ => {}
    }
}

// ==================== 系统托盘（关闭主窗口时最小化到右下角） ====================

/// 从内嵌的多尺寸 ICO 数据中挑选最接近目标尺寸的一档，创建 HICON（失败返回空指针）
unsafe fn make_icon_from_ico(target: i32) -> HICON {
    let data = SCHOOL_LOGO_ICO;
    if data.len() < 6 {
        return std::ptr::null_mut();
    }
    let count = u16::from_le_bytes([data[4], data[5]]) as usize;
    let mut best: Option<(usize, i32, u32)> = None;
    for i in 0..count {
        let e = 6 + i * 16;
        if e + 16 > data.len() {
            break;
        }
        let w = if data[e] == 0 { 256 } else { data[e] as i32 };
        let h = if data[e + 1] == 0 { 256 } else { data[e + 1] as i32 };
        let size = w.min(h);
        let bytes = u32::from_le_bytes([data[e + 8], data[e + 9], data[e + 10], data[e + 11]]);
        let off = u32::from_le_bytes([data[e + 12], data[e + 13], data[e + 14], data[e + 15]]) as usize;
        if off + bytes as usize > data.len() {
            continue;
        }
        let better = match best {
            None => true,
            Some((_, bs, _)) => (size - target).abs() < (bs - target).abs(),
        };
        if better {
            best = Some((off, size, bytes));
        }
    }
    let Some((off, size, bytes)) = best else {
        return std::ptr::null_mut();
    };
    CreateIconFromResourceEx(
        data.as_ptr().add(off),
        bytes,
        1, // fIcon = TRUE
        0x0003_0000,
        size,
        size,
        0, // LR_DEFAULTCOLOR
    )
}

/// 填充托盘图标的基本数据（图标、回调消息、提示文字）
unsafe fn fill_tray_data(st: *mut GuiState) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = (*st).ui.hwnd;
    nid.uID = TRAY_UID;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAYICON;
    nid.hIcon = (*st).tray_icon;
    let tip: Vec<u16> = "研究生复试管理系统".encode_utf16().take(127).collect();
    nid.szTip[..tip.len()].copy_from_slice(&tip);
    nid
}

/// 在右下角通知区域添加托盘图标（若已存在则先移除再添加，用于 Explorer 重启后重建）
unsafe fn tray_add(st: *mut GuiState) {
    let nid = fill_tray_data(st);
    if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
        (*st).tray_added = true;
    }
}

/// 移除托盘图标（退出程序时调用，避免留下「幽灵图标」）
unsafe fn tray_remove(st: *mut GuiState) {
    if (*st).tray_added {
        let nid = fill_tray_data(st);
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        (*st).tray_added = false;
    }
}

/// 首次最小化到托盘时弹一个气泡提示，告诉用户程序仍在右下角后台运行、如何退出
unsafe fn tray_show_minimize_balloon(st: *mut GuiState) {
    if (*st).tray_tip_shown || !(*st).tray_added {
        return;
    }
    (*st).tray_tip_shown = true;
    let mut nid = fill_tray_data(st);
    nid.uFlags |= NIF_INFO;
    let title: Vec<u16> = "研究生复试管理系统".encode_utf16().take(63).collect();
    let info: Vec<u16> = "软件已最小化到右下角托盘，仍在后台运行。右键托盘图标可选择「退出软件」。"
        .encode_utf16()
        .take(255)
        .collect();
    nid.szInfoTitle[..title.len()].copy_from_slice(&title);
    nid.szInfo[..info.len()].copy_from_slice(&info);
    nid.dwInfoFlags = NIIF_INFO;
    let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
}

/// 把主窗口最小化到右下角托盘（隐藏主窗口，不退出程序；本地服务保持运行）
unsafe fn minimize_to_tray(st: *mut GuiState) {
    let hwnd = (*st).ui.hwnd;
    ShowWindow(hwnd, SW_HIDE);
    tray_show_minimize_balloon(st);
}

/// 从托盘恢复显示主窗口
unsafe fn restore_from_tray(st: *mut GuiState) {
    let hwnd = (*st).ui.hwnd;
    ShowWindow(hwnd, SW_SHOW);
    if IsIconic(hwnd) != 0 {
        ShowWindow(hwnd, SW_RESTORE);
    }
    SetForegroundWindow(hwnd);
}

/// 真正退出程序：移除托盘图标并销毁主窗口（随后消息循环结束、进程退出）
unsafe fn exit_app(st: *mut GuiState) {
    tray_remove(st);
    DestroyWindow((*st).ui.hwnd);
}

/// 右键托盘图标弹出的菜单：「显示主窗口 / 检查更新 / 退出软件」
unsafe fn show_tray_menu(st: *mut GuiState) {
    let hwnd = (*st).ui.hwnd;
    let hmenu = CreatePopupMenu();
    if hmenu.is_null() {
        return;
    }
    let show_txt = wide("显示主窗口");
    let check_txt = wide("检查更新");
    let exit_txt = wide("退出软件");
    AppendMenuW(hmenu, MF_STRING, ID_TRAY_SHOW as usize, show_txt.as_ptr());
    AppendMenuW(hmenu, MF_STRING, ID_TRAY_CHECK as usize, check_txt.as_ptr());
    AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
    AppendMenuW(hmenu, MF_STRING, ID_TRAY_EXIT as usize, exit_txt.as_ptr());

    let mut pt = POINT { x: 0, y: 0 };
    let _ = GetCursorPos(&mut pt);
    // 托盘菜单的经典要求：先让主窗口成为前台窗口，否则点击菜单外部时菜单不会自动消失
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        hmenu,
        TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN,
        pt.x,
        pt.y,
        0,
        hwnd,
        std::ptr::null(),
    );
    let _ = DestroyMenu(hmenu);
    let _ = PostMessageW(hwnd, WM_NULL, 0, 0);

    match cmd {
        ID_TRAY_SHOW => restore_from_tray(st),
        ID_TRAY_CHECK => {
            // 托盘菜单「检查更新」：恢复主窗口，切到更新页并立即检查一次
            restore_from_tray(st);
            open_update_page_and_check(st);
        }
        ID_TRAY_EXIT => exit_app(st),
        _ => {}
    }
}

// ==================== 窗口过程与消息循环 ====================

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Explorer 重启后会广播 TaskbarCreated：重新添加托盘图标（消息号运行时注册，故先于 match 判断）
    {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut GuiState;
        if !ptr.is_null() && msg != 0 && msg == (*ptr).taskbar_created_msg {
            (*ptr).tray_added = false;
            tray_add(ptr);
            return 0;
        }
    }
    match msg {
        WM_CREATE => {
            let cs = lparam as *const CREATESTRUCTW;
            let ptr = (*cs).lpCreateParams as *mut GuiState;
            if ptr.is_null() {
                return -1;
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
            (*ptr).ui.hwnd = hwnd;
            build_ui(ptr);
            apply_page(ptr, Page::Login);
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            let code = ((wparam >> 16) & 0xFFFF) as u32;
            if code == BN_CLICKED && lparam != 0 {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut GuiState;
                if !ptr.is_null() {
                    on_command(ptr, id);
                    return 0;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CTLCOLORSTATIC => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut GuiState;
            if !ptr.is_null() {
                let hctl = lparam as HWND;
                if let Some(&color) = (*ptr).ui.colors.get(&(hctl as isize)) {
                    let hdc = wparam as *mut c_void; // HDC
                    SetTextColor(hdc, color);
                    // 用不透明的窗口底色重绘，保证频繁刷新文字（如下载进度）时不会残留上一次的旧文字
                    SetBkColor(hdc, GetSysColor(COLOR_BTNFACE));
                    SetBkMode(hdc, 2 /* OPAQUE */);
                    return GetSysColorBrush(COLOR_BTNFACE) as HGDIOBJ as LRESULT;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            // 关闭主窗口（点 × 或 Alt+F4）默认最小化到右下角托盘，不退出程序。
            // 真正退出请右键托盘图标选择「退出软件」，或点击主页的「退出软件」按钮。
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut GuiState;
            if !ptr.is_null() {
                minimize_to_tray(ptr);
                0
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_TRAYICON => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut GuiState;
            if !ptr.is_null() {
                let mouse_msg = (lparam & 0xFFFF) as u32;
                match mouse_msg {
                    // 右键托盘图标：弹出菜单（显示主窗口 / 退出软件）
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_tray_menu(ptr),
                    // 左键单击托盘图标：恢复并显示主窗口
                    WM_LBUTTONUP => restore_from_tray(ptr),
                    _ => {}
                }
            }
            0
        }
        WM_DESTROY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut GuiState;
            if !ptr.is_null() {
                tray_remove(ptr);
            }
            PostQuitMessage(0);
            0
        }
        WM_APP_EVENT => {
            // 后台更新线程投递的事件：lParam 为 Box<UiEvent> 指针，取回所有权后处理
            let ptr = lparam as *mut UiEvent;
            if !ptr.is_null() {
                let ev = *Box::from_raw(ptr);
                let st = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut GuiState;
                if !st.is_null() {
                    on_update_event(st, ev);
                }
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// 供命令行无界面模式调用：若从终端启动，把标准输出接回父进程的控制台
pub fn attach_parent_console() {
    unsafe {
        let _ = AttachConsole(0xFFFF_FFFF /* ATTACH_PARENT_PROCESS */);
    }
}

// ==================== 入口 ====================

pub fn run(base_port: u16, data_dir_arg: Option<PathBuf>) {
    unsafe {
        let _ = SetProcessDPIAware();
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES | ICC_PROGRESS_CLASS_U,
        };
        let _ = InitCommonControlsEx(&icc);

        let data_dir = server::resolve_data_dir(data_dir_arg);
        let _ = std::fs::create_dir_all(&data_dir);

        // 读取管理员凭据状态：Ok(None) → 首次使用，进入「设置密码」模式
        let (init_mode, cred_user, startup_err) = match crate::auth::load(&data_dir) {
            Ok(Some(c)) => (false, Some(c.username), None),
            Ok(None) => (true, None, None),
            Err(e) => (
                false,
                None,
                Some(format!(
                    "读取管理员凭据失败：{}（可删除数据目录下的 {} 后重新设置）",
                    e,
                    crate::auth::AUTH_FILE_NAME
                )),
            ),
        };

        // 按系统 DPI 缩放
        let screen_dc = GetDC(std::ptr::null_mut());
        let dpi = GetDeviceCaps(screen_dc, LOGPIXELSX as i32) as f64;
        ReleaseDC(std::ptr::null_mut(), screen_dc);
        let scale = if dpi > 0.0 { dpi / 96.0 } else { 1.0 };

        let hinst = GetModuleHandleW(std::ptr::null());
        // Explorer 重启后会广播 TaskbarCreated 消息（消息号运行时注册）
        let taskbar_created_msg = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());

        let state = Box::new(GuiState {
            ui: Ui {
                hwnd: std::ptr::null_mut(),
                scale,
                font_body: std::ptr::null_mut(),
                font_bold: std::ptr::null_mut(),
                font_sub: std::ptr::null_mut(),
                font_title: std::ptr::null_mut(),
                font_status: std::ptr::null_mut(),
                font_small: std::ptr::null_mut(),
                font_btn: std::ptr::null_mut(),
                colors: HashMap::new(),
                hinst,
            },
            data_dir,
            base_port,
            page: Page::Login,
            init_mode,
            cred_user,
            server: None,
            logged_in: false,
            checking: false,
            installing: false,
            installed: false,
            outcome: None,
            update_err: None,
            progress: None,
            stage_msg: None,
            tray_added: false,
            tray_icon: std::ptr::null_mut(),
            big_icon: std::ptr::null_mut(),
            taskbar_created_msg,
            tray_tip_shown: false,
        });
        let st = Box::into_raw(state);

        let cls_name = wide("ExamSystemGuiWindow");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: LoadIconW(hinst, IDI_APPLICATION),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_BTNFACE + 1) as usize as HBRUSH,
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls_name.as_ptr(),
            hIconSm: LoadIconW(hinst, IDI_APPLICATION),
        };
        if RegisterClassExW(&wc) == 0 {
            show_error_box("初始化界面失败：注册窗口类失败");
            std::process::exit(1);
        }

        let title = wide(&format!("研究生复试管理系统 v{}", env!("CARGO_PKG_VERSION")));
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: (CLIENT_W as f64 * scale).round() as i32,
            bottom: (CLIENT_H as f64 * scale).round() as i32,
        };
        AdjustWindowRect(&mut rc, style, 0);
        let ww = rc.right - rc.left;
        let wh = rc.bottom - rc.top;
        let sw = GetSystemMetrics(0 /* SM_CXSCREEN */);
        let sh = GetSystemMetrics(1 /* SM_CYSCREEN */);
        let hwnd = CreateWindowExW(
            0,
            cls_name.as_ptr(),
            title.as_ptr(),
            style,
            (sw - ww) / 2,
            (sh - wh) / 2,
            ww,
            wh,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            st as *const c_void,
        );
        if hwnd.is_null() {
            show_error_box("创建主窗口失败");
            std::process::exit(1);
        }

        // 窗口与右下角托盘图标使用学校校徽（从内嵌 ICO 按当前系统图标尺寸创建，离线可用）
        let small_px = match GetSystemMetrics(SM_CXSMICON) {
            0 => 16,
            v => v,
        };
        let big_px = match GetSystemMetrics(SM_CXICON) {
            0 => 32,
            v => v,
        };
        let mut small_icon = make_icon_from_ico(small_px);
        if small_icon.is_null() {
            small_icon = LoadIconW(hinst, IDI_APPLICATION);
        }
        if !small_icon.is_null() {
            (*st).tray_icon = small_icon;
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small_icon as isize);
        }
        let big_icon = make_icon_from_ico(big_px);
        if !big_icon.is_null() {
            (*st).big_icon = big_icon;
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, big_icon as isize);
        }
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        tray_add(st);
        if let Some(err) = startup_err {
            set_feedback(st, ID_LOGIN_ERR, &err, false);
        }
        if (*st).init_mode {
            focus_select(hwnd, ID_LOGIN_USER);
        } else {
            focus_select(hwnd, ID_LOGIN_PWD);
        }

        // 登录之前：打开登录窗口后，每次启动都在后台自动检查一次更新
        // （不阻塞登录；发现新版本会弹窗询问是否更新；离线/更新源不可达时静默跳过）
        maybe_auto_check(st);

        // 消息循环：IsDialogMessageW 提供 Tab 切换焦点、回车触发默认按钮
        let mut msg: MSG = std::mem::zeroed();
        loop {
            let r = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
            if r <= 0 {
                break;
            }
            let is_esc = msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize;
            if is_esc || IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    // 退出消息循环：直接结束进程（后台服务线程随之停止）
    std::process::exit(0);
}