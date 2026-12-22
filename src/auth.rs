//! 管理员凭据（桌面端登录密码）的本地存储与校验
//!
//! 凭据保存在数据目录下的 `admin_auth.json`，只保存随机盐值与加盐迭代哈希（SHA-256），
//! 不保存明文密码。该文件独立于数据库，删除后下次启动会重新进入「首次设置密码」流程。

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const AUTH_FILE_NAME: &str = "admin_auth.json";
const ALGO: &str = "sha256-iter-v1";
const DEFAULT_ITERATIONS: u32 = 60_000;
const SALT_LEN: usize = 16;

pub const MIN_USERNAME_LEN: usize = 2;
pub const MAX_USERNAME_LEN: usize = 32;
pub const MIN_PASSWORD_LEN: usize = 6;
pub const MAX_PASSWORD_LEN: usize = 64;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthCred {
    pub version: u32,
    pub username: String,
    pub salt: String,
    pub hash: String,
    pub iterations: u32,
    pub algo: String,
}

pub fn auth_path(data_dir: &Path) -> PathBuf {
    data_dir.join(AUTH_FILE_NAME)
}

/// 逐条检查密码规则（供界面实时提示使用，与 `validate_password` 保持一致）
/// 返回：[密码长度 6–64 位, 不含空格/控制字符, 不与用户名相同, 非全相同字符]
pub fn password_rule_checks(password: &str, username: &str) -> [bool; 4] {
    let n = password.chars().count();
    let len_ok = (MIN_PASSWORD_LEN..=MAX_PASSWORD_LEN).contains(&n);
    let chars_ok = !password.chars().any(|c| c.is_whitespace() || c.is_control());
    let not_user = !password.is_empty() && !password.eq_ignore_ascii_case(username);
    let first = password.chars().next();
    let not_all_same = !password.is_empty() && !password.chars().all(|c| Some(c) == first);
    [len_ok, chars_ok, not_user, not_all_same]
}

/// 读取已保存的凭据：`Ok(None)` 表示尚未设置管理员账号
pub fn load(data_dir: &Path) -> Result<Option<AuthCred>, String> {
    let path = auth_path(data_dir);
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("读取凭据文件失败：{}", e))?;
    let cred: AuthCred = serde_json::from_str(&text).map_err(|_| "凭据文件格式无效".to_string())?;
    if cred.algo != ALGO
        || cred.username.is_empty()
        || cred.salt.is_empty()
        || cred.hash.is_empty()
        || cred.iterations == 0
    {
        return Err("凭据文件内容无效".to_string());
    }
    Ok(Some(cred))
}

// ---------- 校验规则 ----------

pub fn validate_username(username: &str) -> Result<(), String> {
    let n = username.chars().count();
    if n == 0 {
        return Err("请输入用户名".to_string());
    }
    if !(MIN_USERNAME_LEN..=MAX_USERNAME_LEN).contains(&n) {
        return Err(format!(
            "用户名长度需为 {}~{} 个字符（当前 {} 个）",
            MIN_USERNAME_LEN, MAX_USERNAME_LEN, n
        ));
    }
    if username.chars().any(|c| c.is_whitespace()) {
        return Err("用户名不能包含空格".to_string());
    }
    if username.chars().any(|c| c.is_control()) {
        return Err("用户名不能包含控制字符".to_string());
    }
    Ok(())
}

pub fn validate_password(password: &str, username: &str) -> Result<(), String> {
    let n = password.chars().count();
    if n == 0 {
        return Err("请输入密码".to_string());
    }
    if n < MIN_PASSWORD_LEN {
        return Err(format!(
            "密码长度至少 {} 位（当前 {} 位）",
            MIN_PASSWORD_LEN, n
        ));
    }
    if n > MAX_PASSWORD_LEN {
        return Err(format!("密码长度不能超过 {} 位", MAX_PASSWORD_LEN));
    }
    if password.chars().any(|c| c.is_whitespace()) {
        return Err("密码不能包含空格".to_string());
    }
    if password.chars().any(|c| c.is_control()) {
        return Err("密码不能包含控制字符".to_string());
    }
    if password.eq_ignore_ascii_case(username) {
        return Err("密码不能与用户名相同".to_string());
    }
    let first = password.chars().next().unwrap_or(' ');
    if password.chars().all(|c| c == first) {
        return Err("密码不能全部为相同字符，请使用更复杂的密码".to_string());
    }
    Ok(())
}

// ---------- 对外操作 ----------

/// 首次设置管理员用户名与密码
pub fn set_credentials(data_dir: &Path, username: &str, password: &str) -> Result<(), String> {
    validate_username(username)?;
    validate_password(password, username)?;
    write_cred(data_dir, username, password)
}

/// 校验用户名与密码
pub fn verify(data_dir: &Path, username: &str, password: &str) -> Result<bool, String> {
    let Some(cred) = load(data_dir)? else {
        return Ok(false);
    };
    if cred.username != username {
        return Ok(false);
    }
    Ok(check_password(&cred, password))
}

/// 修改管理员密码（需要验证原密码，并对新密码做完整校验）
pub fn change_password(
    data_dir: &Path,
    old_password: &str,
    new_password: &str,
    confirm_password: &str,
) -> Result<(), String> {
    if old_password.is_empty() {
        return Err("请输入原密码".to_string());
    }
    let Some(cred) = load(data_dir)? else {
        return Err("尚未设置管理密码".to_string());
    };
    if !check_password(&cred, old_password) {
        return Err("原密码不正确".to_string());
    }
    if new_password.is_empty() {
        return Err("请输入新密码".to_string());
    }
    validate_password(new_password, &cred.username)?;
    if new_password == old_password {
        return Err("新密码不能与原密码相同".to_string());
    }
    if confirm_password.is_empty() {
        return Err("请再次输入新密码".to_string());
    }
    if new_password != confirm_password {
        return Err("两次输入的新密码不一致".to_string());
    }
    write_cred(data_dir, &cred.username, new_password)
}

// ---------- 内部实现 ----------

fn write_cred(data_dir: &Path, username: &str, password: &str) -> Result<(), String> {
    std::fs::create_dir_all(data_dir).map_err(|e| format!("无法创建数据目录：{}", e))?;
    let mut salt = [0u8; SALT_LEN];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut salt);
    let hash = derive(password, &salt, DEFAULT_ITERATIONS);
    let cred = AuthCred {
        version: 1,
        username: username.to_string(),
        salt: to_hex(&salt),
        hash: to_hex(&hash),
        iterations: DEFAULT_ITERATIONS,
        algo: ALGO.to_string(),
    };
    let json = serde_json::to_string_pretty(&cred).map_err(|e| e.to_string())?;
    let path = auth_path(data_dir);
    let tmp = data_dir.join(format!("{}.tmp", AUTH_FILE_NAME));
    std::fs::write(&tmp, json.as_bytes()).map_err(|e| format!("写入凭据文件失败：{}", e))?;
    if path.exists() {
        let _ = std::fs::remove_file(&path);
    }
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("保存凭据文件失败：{}", e));
    }
    Ok(())
}

fn check_password(cred: &AuthCred, password: &str) -> bool {
    match from_hex(&cred.salt) {
        Some(salt) => {
            let h = derive(password, &salt, cred.iterations.max(1));
            ct_eq(&to_hex(&h), &cred.hash)
        }
        None => false,
    }
}

/// 迭代哈希：h0 = SHA256(salt || pw)，h(i) = SHA256(h(i-1) || salt || pw)
fn derive(password: &str, salt: &[u8], iterations: u32) -> [u8; 32] {
    let pw = password.as_bytes();
    let mut first = Vec::with_capacity(salt.len() + pw.len());
    first.extend_from_slice(salt);
    first.extend_from_slice(pw);
    let mut h: [u8; 32] = Sha256::digest(&first).into();
    for _ in 1..iterations {
        let mut d = Sha256::new();
        d.update(h);
        d.update(salt);
        d.update(pw);
        h = d.finalize().into();
    }
    h
}

fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    if b.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(b.len() / 2);
    let mut i = 0;
    while i < b.len() {
        let hi = (b[i] as char).to_digit(16)?;
        let lo = (b[i + 1] as char).to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
        i += 2;
    }
    Some(out)
}