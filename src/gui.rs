//! 桌面图形界面（Windows 原生 Win32 控件，轻量、无额外运行时依赖）
//!
//! 结构：
//! - 一个固定尺寸的主窗口，内部按「页面」切换显示控件：`Login`（登录 / 首次设置密码）、
//!   `Home`（服务状态与常用操作）、`ChangePwd`（修改管理密码）。
//! - 每个页面的控件 ID 统一登记在 `LOGIN_IDS` / `HOME_IDS` / `PWD_IDS` 中，
//!   新增页面只需：定义一组 ID → 在 `build_ui` 里创建控件 → 加进页面列表 → 在 `on_command` 处理按钮。
//! - 登录成功后才会在后台线程启动本地 Web 服务（见 `server::spawn_background`）。

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, GetDC, GetDeviceCaps, GetStockObject, ReleaseDC, SetBkMode, SetTextColor, HBRUSH,
    HFONT, HGDIOBJ, CLEARTYPE_QUALITY, DEFAULT_CHARSET, LOGPIXELSX, NULL_BRUSH,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, EM_SETSEL, EM_SETMARGINS, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRect, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetDlgItem, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, GetWindowTextW, IsDialogMessageW,
    LoadCursorW, LoadIconW, MessageBoxW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetForegroundWindow, SetProcessDPIAware, SetWindowLongPtrW, SetWindowTextW, ShowWindow,
    TranslateMessage, BN_CLICKED, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CREATESTRUCTW, ES_AUTOHSCROLL,
    ES_LEFT, ES_PASSWORD, GWLP_USERDATA, IDC_ARROW, IDI_APPLICATION, MSG, SW_HIDE, SW_SHOW,
    WM_COMMAND, WM_CREATE, WM_CTLCOLORSTATIC, WM_DESTROY, WM_KEYDOWN, WM_SETFONT, WNDCLASSEXW,
    WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};
use windows_sys::Win32::System::Console::AttachConsole;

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
    let hwnd = (*st).ui.hwnd;
    let h = GetDlgItem(hwnd, id);
    if h.is_null() {
        return;
    }
    (*st).ui.colors.insert(h as isize, if ok { COLOR_OK } else { COLOR_ERR });
    let w = wide(text);
    SetWindowTextW(h, w.as_ptr());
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
    let pages: [(Page, &[i32]); 3] = [
        (Page::Login, LOGIN_IDS),
        (Page::Home, HOME_IDS),
        (Page::ChangePwd, PWD_IDS),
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
    ui.make_button(ID_HOME_CHANGE, "修改管理密码", 40, 276, 232, 38, false, body);
    ui.make_button(ID_HOME_EXIT, "退出软件", 288, 276, 232, 38, false, body);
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
            DestroyWindow(hwnd);
        }
        ID_PWD_SAVE => on_change_pwd(st),
        ID_PWD_BACK => {
            set_feedback(st, ID_PWD_MSG, "", true);
            apply_page(st, Page::Home);
            focus_ctrl(hwnd, ID_HOME_OPEN);
        }
        _ => {}
    }
}

// ==================== 窗口过程与消息循环 ====================

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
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
                    SetBkMode(hdc, 1 /* TRANSPARENT */);
                    return GetStockObject(NULL_BRUSH) as HGDIOBJ as LRESULT;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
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
            dwICC: ICC_STANDARD_CLASSES,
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

        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        if let Some(err) = startup_err {
            set_feedback(st, ID_LOGIN_ERR, &err, false);
        }
        if (*st).init_mode {
            focus_select(hwnd, ID_LOGIN_USER);
        } else {
            focus_select(hwnd, ID_LOGIN_PWD);
        }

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