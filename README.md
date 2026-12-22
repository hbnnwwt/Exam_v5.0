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

直接双击 `ExamSystem.exe`（或命令行运行）：

```powershell
ExamSystem.exe                 # 默认端口 5000，自动打开浏览器
ExamSystem.exe --port 8080     # 指定端口
ExamSystem.exe --no-open       # 不自动打开浏览器（服务器/脚本场景）
ExamSystem.exe --data-dir D:\exam-data   # 指定数据目录
ExamSystem.exe 5000            # 兼容原 Flask 的位置参数写法
```

启动后访问 `http://localhost:5000`（若端口被占用会自动顺延尝试后续端口）。

### 数据目录

默认在 exe 同级目录下创建 `data/`：

```
ExamSystem.exe
data/
├── interview_system.db     # SQLite 数据库（首次启动自动初始化）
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
│   ├── main.rs           # 入口：参数解析、初始化、自动打开浏览器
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
└── assets/               # Logo 等静态资源（编译期嵌入 exe）
```

## 软件著作权

- 软件名称：研究生复试管理系统 V1.0
- 登记号：2026SR1230722（证书号：软著登字第18445003号）
- 著作权人：北京石油化工学院；王文通；张程；孙泽钰；刘强
- 权利取得方式：原始取得 · 权利范围：全部权利 · 发证日期：2026-11-24

界面页脚默认显示：`版权所有 © 2026 北京石油化工学院 | 研究生复试管理系统 V1.0 | 软著登记号：2026SR1230722`（可在「系统设置 → 页头页脚」中修改；旧数据库若仍为旧默认文案，启动时会自动迁移为新文案）。

## 版本与升级

界面入口：**系统设置 → 关于 → 版本与升级**（显示当前版本号与「离线可用」标记）。

- **完全离线可用**：启动与全部核心功能不依赖任何在线服务；「检查更新」仅在你点击时访问 GitHub Releases（`https://api.github.com/repos/hbnnwwt/Exam_v5.0/releases`，直连优先，失败时经 `gh-proxy.com` / `ghproxy.net` 镜像兜底）。离线或更新源不可达时提示「检查不可用」及原因，不阻断使用。
- **只手动升级**：不会在后台自动检查、自动下载、自动安装或强制重启。检查到新版本后，由你点击「下载并安装此更新」并在确认框中确认后才会执行。
- **校验与回滚**：下载的 `ExamSystem.exe` 先核对文件大小与 SHA-256（取自 Release 资产的 `digest` 字段），写入临时文件 `ExamSystem.update.exe`；安装时先复核哈希，再把当前程序改名为 `ExamSystem.old.exe` 并换入新文件，换入失败会自动还原。新版本在你手动关闭并重新打开程序后生效，下次启动时自动清理 `ExamSystem.old.exe` 备份。升级失败或中断时当前版本保持可用。
- **手动下载**：升级面板同时提供「前往 GitHub 手动下载」链接（国内网络也可用 `https://gh-proxy.com/https://github.com/hbnnwwt/Exam_v5.0/releases/...` 下载）。
- **相关接口**：`GET /api/system/version`、`GET /api/system/check-update`、`POST /api/system/download-update`、`POST /api/system/install-update`。
- **高级设置（环境变量）**：`EXAM_UPDATE_API` 覆盖更新源基址（如指向内网镜像或测试用的本地 mock），`EXAM_UPDATE_PROXIES` 以逗号分隔覆盖镜像列表（设为空字符串可禁用镜像）。

## 与原版的主要差异

- 运行时：从「Python 便携包 + Node 构建 + Flask」变为单个 `ExamSystem.exe`；内存占用和启动速度显著改善。
- PDF 导出：改为 Rust 原生生成的矢量 PDF（文字可选中、图片按比例缩放、字体子集内嵌，文件体积小），版式对应原 reportlab 报告（标题、统计概况、专业科目分布表、考生信息表、题目框与图片）。
- 修复了原版若干小问题：默认 Provider 在数据库中 name 为空时回退到模板名称；保存 Provider 时保留原有 `is_default` 与 `apiFormat`；自定义 Provider 的显示名称与接口格式可持久化；更新科目时不会因缺少 `code` 字段而把科目代码清空；`/api/image`（设置页 Logo 上传路径）与 `/api/upload/image` 同时可用。
- SQLite 表结构、默认步骤/设置/科目以及全部接口返回结构与原版兼容；旧数据库可直接复用（启动时自动迁移缺失字段）。