# 一键构建脚本：构建前端 -> 编译 release 单文件 exe -> 复制到 release\ 目录
# 用法：在项目根目录执行  .\build.ps1
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

Write-Host "[1/3] 构建前端 (vite build -> dist\)" -ForegroundColor Cyan
Push-Location (Join-Path $root "frontend")
if (-not (Test-Path "node_modules")) { npm install }
npm run build
Pop-Location

Write-Host "[2/3] 编译 Rust release (内嵌 dist / docs / assets)" -ForegroundColor Cyan
cargo build --release

Write-Host "[3/3] 输出到 release\ExamSystem.exe" -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path (Join-Path $root "release") | Out-Null
Copy-Item (Join-Path $root "target\release\ExamSystem.exe") (Join-Path $root "release\ExamSystem.exe") -Force
$size = [Math]::Round((Get-Item (Join-Path $root "release\ExamSystem.exe")).Length / 1MB, 2)
Write-Host "完成：release\ExamSystem.exe ($size MB)" -ForegroundColor Green