# 研究生复试系统 · Rust 轻量版

对原 `Exam_v5.0`（Vue 3 + Flask）项目的 Rust 重构版本：**单个 exe 即可运行**，无需安装 Python、Node.js 或任何依赖。

- 后端：Rust（axum + tokio + rusqlite）
- 前端：原 Vue 3 构建产物，经 `rust-embed` 编译期内嵌进 exe
- 帮助文档（`docs/`）与 Logo 同样内嵌进 exe
- 数据库：SQLite（单文件，首次运行自动建表并写入默认步骤/设置/科目）
- 导出：CSV / HTML / PDF 全部在进程内生成。PDF 使用内置轻量排版引擎 + 系统中文字体子集（Windows 自动使用 `simhei.ttf` / `msyh.ttc`），不再依赖 reportlab

## 功能对照

| 模块 | 接口前缀 | 说明 |
|------|----------|------|
| 考试系统 | `/exam-api/*` | 考生管理、随机抽题、步骤/计时进度保存与恢复、完成考试、重置系统、操作日志、统计 |
| 题库编辑 | `/api/*` | 翻译题/专业题 CRUD、批量导入/导出/删除/改科目、科目管理、页头设置、图片上传（含缩略图） |
| 导出 | `/export-api/*` | 预览、学生名单 JSON/CSV、统计、完整数据包、HTML 报告、PDF 报告（含图片） |
| AI 智能出题 | `/api/ai/*` | 多 Provider 管理（Key 保存在本地 SQLite，不返回明文）、默认 Provider、连通性测试、单题生成、批量/套题生成；支持 OpenAI / Claude / Gemini / MiniMax / ModelScope / SiliconFlow 及自定义 Provider，Key 读取优先级 ENV → DB → JSON 模板 |
| 静态资源 | `/`、`/docs`、`/backend-assets`、`/uploads` | 前端 SPA、帮助文档、Logo、上传图片 |

所有接口的路径、请求体与返回结构均与原 Flask 版保持兼容，原前端无需修改即可运行。

## 运行

### 图形界面（默认）

直接双击 `ExamSystem.exe`（不带参数）会打开桌面窗口，不再只显示黑窗：

1. **首次使用**：设置管理员用户名（默认 `admin`）和密码（6–64 位、不能含空格、不能与用户名相同、不能全为相同字符），确认后自动登录；
2. **登录**：输入用户名和密码，校验通过后在后台启动本地 Web 服务并自动在浏览器打开网页界面；密码错误提示「用户名或密码错误」，空输入也有对应提示；
3. **主页**：显示「● 服务运行中」、访问地址、软件版本、数据目录、管理账号，并提供按钮：
   - **打开网页界面**：在默认浏览器打开 `http://localhost:<端口>`；
   - **修改管理密码**：填写原密码、新密码、确认新密码，逐项校验并给出错误提示（原密码不正确、长度不足、与用户名相同、全部为相同字符、与原密码相同、两次输入不一致等），成功后立即生效；
   - **检查更新**：进入更新页，显示当前版本并检查新版本；发现新版本时展示版本号、发布时间、安装包大小、SHA-256 与更新说明，可「下载并安装此更新」（需在确认框中确认）或「前往 GitHub 手动下载」；下载时实时显示进度条、已下载/总大小、百分比与平均速度；
   - **退出软件**：停止本地服务并退出。
   - **关闭主窗口默认最小化到右下角托盘**：点窗口右上角 × 或 Alt+F4 不会退出软件，主窗口隐藏到右下角系统托盘（本地服务仍在后台运行，网页界面照常可用；首次最小化会弹出气泡提示）。**左键单击**托盘图标恢复主窗口；**右键单击**托盘图标弹出菜单「显示主窗口 / 检查更新 / 退出软件」：「检查更新」会恢复主窗口、切换到更新页并立即检查一次是否有新版本；选「退出软件」才真正退出（移除托盘图标并停止服务）。窗口与托盘图标均使用北京石油化工学院校徽（内嵌多尺寸 ICO，离线可用）。直接结束进程（任务管理器）或命令行 `--headless` 模式不受影响。
4. **自动检查更新（登录之前，不打扰）**：每次启动程序、打开登录窗口后（尚未登录时），就在后台线程静默检查一次是否有新版本（不设时间间隔，每次启动都会检查）。**只有发现新版本时才会弹窗**询问「是否现在下载并安装更新」：
   - 选「是」→ 切到更新页，在后台下载、校验并替换程序（旧版本保留为 `ExamSystem.old.exe` 备份），完成后提示退出并重新打开软件（不会自动重启）；此时点「返回」回到登录页，登录后正常使用；
   - 选「否」→ 不改动任何文件，继续留在登录页（登录后在更新页可查看该版本并安装）；
   - 离线或更新源不可达时静默跳过，**不会弹窗、不会报错、不影响启动、登录与其它功能**。
5. 管理密码只以「随机盐 + 60,000 次迭代 SHA-256」哈希保存在数据目录的 `admin_auth.json`，不保存明文。**忘记密码**：先退出软件（右键托盘图标选「退出软件」，或在主页点「退出软件」），再删除该文件，重新启动会回到「首次设置密码」流程（考生数据不受影响）。

界面使用 Windows 自带的 Win32 控件实现（无 WebView / Electron / Python 等额外依赖），体积与运行时开销都很小，完全离线可用。代码结构：`src/gui.rs`（窗口与页面，控件 ID 按页面分组登记，新增页面只需加一组 ID 与命令分支）、`src/auth.rs`（密码校验与哈希存储）、`src/server.rs`（本地服务启动，图形界面与命令行模式共用）、`src/api/update.rs`（版本检查、下载校验与手动安装，HTTP 接口与图形界面共用同一套核心逻辑）。

### 命令行模式（兼容旧用法）

带以下任一参数时以命令行无界面方式启动（行为与 5.1.0 及以前一致，适合脚本/服务器场景）：

```powershell
ExamSystem.exe --headless             # 强制无界面启动，默认端口 5000
ExamSystem.exe --port 8080            # 指定端口（自动进入无界面模式）
ExamSystem.exe --no-open              # 不自动打开浏览器（无界面模式）
ExamSystem.exe --data-dir D:\exam-data   # 指定数据目录（图形 / 命令行模式均可用）
ExamSystem.exe 5000                   # 兼容原 Flask 的位置参数写法（无界面模式）
ExamSystem.exe --help                 # 查看帮助
```

启动后访问 `http://localhost:5000`（若端口被占用会自动顺延尝试后续端口）。网页端接口未做任何鉴权改动，保持与原版完全兼容。

### 数据目录

默认在 exe 同级目录下创建 `data/`：

```
ExamSystem.exe
data/
├── interview_system.db     # SQLite 数据库（首次启动自动初始化）
├── admin_auth.json         # 桌面端管理员账号（加盐哈希，首次设置密码后生成）
├── ai_providers.json       # AI Provider 默认模板（首次启动自动生成，不含 Key）
├── uploads/                # 上传的题目图片
│   └── thumbs/             # 缩略图
└── backups/                # 预留备份目录
```

迁移旧数据：把原 `backend/assets/data/interview_system.db` 复制为 `data/interview_system.db` 即可（程序启动时会自动补齐缺失字段/表）；把上传过的图片放入 `data/uploads/`（缩略图放 `data/uploads/thumbs/`）。

### AI Key 配置

1. 界面配置：进入「AI 设置」页面填写 Key（保存到本地数据库，接口只返回 `hasApiKey`，不回传明文）；
2. 环境变量：`OPENAI_API_KEY`、`ANTHROPIC_API_KEY`、`GEMINI_API_KEY`、`MINIMAX_API_KEY`、`MODELSCOPE_API_KEY`、`SILICONFLOW_API_KEY`，可配合 `<ID>_BASE_URL`、`<ID>_MODEL`、`<ID>_API_FORMAT`、`DEFAULT_PROVIDER` 使用（`<ID>` 为 Provider 标识大写，如 `OPENAI`、`CLAUDE`、`GEMINI`）。优先级：环境变量 → 本地数据库 → `ai_providers.json` 模板。

## 构建

环境：Rust（stable，1.80+）、Node.js 18+。仓库已包含 `dist/` 构建产物，只改了前端才需要 Node；否则克隆后直接 `cargo build --release` 即可。

```powershell
# 1. 构建前端（输出到 ../dist）
cd frontend
npm install
npm run build

# 2. 构建单文件 exe（内嵌 dist/、docs/、assets/）
cd ..
cargo build --release

# 产物：target\release\ExamSystem.exe
```

如需自定义 PDF 字体，可在运行前设置环境变量 `EXAM_PDF_FONT=C:\Windows\Fonts\msyh.ttc`。

## 目录结构

```
Exam_v5.0_rust/
├── Cargo.toml
├── src/
│   ├── main.rs           # 入口：参数解析（无参数→图形界面，带参数→命令行无界面模式）
│   ├── gui.rs            # 桌面图形界面（Win32 原生控件：登录 / 主页 / 修改管理密码 / 检查更新）
│   ├── auth.rs           # 管理员凭据：校验规则、加盐迭代 SHA-256、admin_auth.json 读写
│   ├── server.rs         # 本地 Web 服务启动与运行（图形界面与命令行模式共用）
│   ├── state.rs          # 全局状态、SQLite 建表/迁移/默认数据、操作日志
│   ├── resp.rs           # 统一响应封装（success/data/message/error/timestamp）
│   ├── embed.rs          # rust-embed 静态资源嵌入
│   ├── pdf.rs            # 轻量 PDF 排版与生成（中文字体子集内嵌）
│   └── api/
│       ├── mod.rs        # 路由表、静态资源与 SPA 回退
│       ├── students.rs   # /exam-api/students/*
│       ├── exam_questions.rs  # /exam-api/questions/*
│       ├── exam_flow.rs  # /exam-api/start|update-step|complete|reset|progress/*
│       ├── exam_config.rs# /exam-api/exam-steps|stats|health|info|settings
│       ├── editor.rs     # /api/questions*、/api/subjects*、/api/header-settings
│       ├── upload.rs     # /api/upload/image、/api/image
│       ├── ai.rs         # /api/ai/*
│       ├── export.rs     # /export-api/*
│       └── update.rs     # /api/system/*（版本信息、检查更新、下载校验、手动安装）
├── frontend/             # Vue 3 前端源码（与原项目一致，vite outDir 改为 ../dist）
├── dist/                 # 前端构建产物（构建时生成，编译期嵌入 exe）
├── docs/                 # 帮助文档（编译期嵌入 exe）
└── assets/               # Logo 等静态资源（编译期嵌入 exe；含学校校徽图标 school_logo.ico）
```

## 软件著作权

- 软件名称：研究生复试管理系统 V1.0
- 登记号：2026SR1230722（证书号：软著登字第18445003号）
- 著作权人：北京石油化工学院；王文通；张程；孙泽钰；刘强
- 权利取得方式：原始取得 · 权利范围：全部权利 · 发证日期：2026-11-24

界面页脚默认显示：`版权所有 © 2026 北京石油化工学院 | 研究生复试管理系统 V1.0 | 软著登记号：2026SR1230722`（可在「系统设置 → 页头页脚」中修改；旧数据库若仍为旧默认文案，启动时会自动迁移为新文案）。

## 版本与升级

界面入口：桌面端主页「**检查更新**」按钮（欢迎页按钮行中间，进入更新页，显示当前版本、检查结果、新版本详情与更新说明）；网页端「**系统设置 → 关于 → 版本与升级**」面板仍然保留，两边共用同一套后端逻辑（`src/api/update.rs` 的 `check_update_impl` / `download_update_impl` / `install_update_impl`）。

- **自动检查的时机**：每次启动程序、打开登录窗口后（登录之前），在后台线程静默检查一次是否有新版本（不设时间间隔，每次启动都会检查；旧版本遗留的 `update_state.json` 不再使用，可删除）；运行期间不再定时轮询。手动点击「检查更新 / 重新检查更新」随时可查。检查在后台线程执行，不阻塞登录与界面操作。
- **发现新版本才弹窗**：自动检查只有发现可安装的新版本时才弹出对话框询问「是否现在下载并安装更新」——选「是」切到更新页并开始下载、校验、安装（此时「返回」回到登录页）；选「否」不改动任何文件，继续留在登录页，登录后可在更新页查看并安装。离线或更新源不可达时自动检查静默跳过，不弹窗、不报错、不阻断启动与核心功能。
- **更新页布局**：状态提示（正在检查 / 已是最新 / 发现新版本 / 检查不可用 / 更新失败）与版本详情、SHA-256、更新说明分区显示；版本详情与更新说明统一放在带滚动条的只读多行框中，文字自动换行，不会与状态文字或按钮重叠。
- **完全离线可用**：启动与全部核心功能不依赖任何在线服务；只有检查更新时才会访问 GitHub Releases（`https://api.github.com/repos/hbnnwwt/Exam_v5.0/releases`，直连优先，失败时经 `gh-proxy.com` / `ghproxy.net` 镜像兜底）。离线或更新源不可达时提示「检查不可用」及原因，不阻断使用。
- **只在确认后升级**：自动检查只查询版本信息，不会在未确认时下载、安装或强制重启；无论弹窗选「是」还是更新页点击「下载并安装此更新」（更新页会再弹一次确认框），都必须由你确认后才会执行。下载过程中实时显示进度条与进度明细（已下载大小 / 总大小、百分比、平均速度），下载完成后自动校验并安装，安装完成后不会自动重启，需要手动退出（右键托盘图标→退出软件，或主页「退出软件」）并重新打开软件生效。
- **校验与回滚**：下载的 `ExamSystem.exe` 先核对文件大小与 SHA-256（取自 Release 资产的 `digest` 字段），写入临时文件 `ExamSystem.update.exe`；安装时先复核哈希，再把当前程序改名为 `ExamSystem.old.exe` 并换入新文件，换入失败会自动还原。新版本在你手动退出并重新打开程序后生效，下次启动时自动清理 `ExamSystem.old.exe` 备份。升级失败或中断时当前版本保持可用。
- **手动下载**：升级面板同时提供「前往 GitHub 手动下载」链接（国内网络也可用 `https://gh-proxy.com/https://github.com/hbnnwwt/Exam_v5.0/releases/...` 下载）。
- **相关接口**：`GET /api/system/version`、`GET /api/system/check-update`、`POST /api/system/download-update`、`POST /api/system/install-update`。
- **高级设置（环境变量）**：`EXAM_UPDATE_API` 覆盖更新源基址（如指向内网镜像或测试用的本地 mock），`EXAM_UPDATE_PROXIES` 以逗号分隔覆盖镜像列表（设为空字符串可禁用镜像）。

## 与原版的主要差异

- 运行时：从「Python 便携包 + Node 构建 + Flask」变为单个 `ExamSystem.exe`；内存占用和启动速度显著改善。
- 桌面入口：默认启动图形界面（管理员登录 → 启动本地服务 → 一键打开网页界面 / 修改管理密码 / 检查更新），不再是黑窗；仍保留 `--port` / `--no-open` / `--headless` 等命令行方式完全兼容旧脚本。v5.3.0 起支持自动检查更新（发现新版本时弹窗询问是否更新）；v5.3.1 起自动检查提前到程序启动、打开登录窗口之后（登录之前），并优化了更新页布局（详情与更新说明合并到带滚动条的只读多行框，避免多行文字重叠）；v5.3.2 起关闭主窗口默认最小化到右下角系统托盘（不退出、后台服务继续运行），左键单击托盘图标恢复窗口，右键托盘图标选择「显示主窗口 / 退出软件」；v5.3.3 起自动检查不再做 24 小时节流——每次启动打开登录界面都会检测更新，有更新即弹窗询问，确认后下载、校验并替换旧版本；v5.3.4 起窗口与右下角托盘图标换成学校校徽，托盘右键菜单新增「检查更新」（恢复窗口并进入更新页检查新版本）；v5.3.5 起下载更新包时改为流式分片下载并实时显示进度条、百分比、已下载大小与平均速度，下载总超时放宽到 15 分钟以适配较慢的镜像。
- PDF 导出：改为 Rust 原生生成的矢量 PDF（文字可选中、图片按比例缩放、字体子集内嵌，文件体积小），版式对应原 reportlab 报告（标题、统计概况、专业科目分布表、考生信息表、题目框与图片）。
- 修复了原版若干小问题：默认 Provider 在数据库中 name 为空时回退到模板名称；保存 Provider 时保留原有 `is_default` 与 `apiFormat`；自定义 Provider 的显示名称与接口格式可持久化；更新科目时不会因缺少 `code` 字段而把科目代码清空；`/api/image`（设置页 Logo 上传路径）与 `/api/upload/image` 同时可用。
- SQLite 表结构、默认步骤/设置/科目以及全部接口返回结构与原版兼容；旧数据库可直接复用（启动时自动迁移缺失字段）。