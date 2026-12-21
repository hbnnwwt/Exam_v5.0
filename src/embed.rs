//! 静态资源嵌入（前端构建产物、帮助文档、Logo）
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "dist/"]
pub struct DistAssets;

#[derive(RustEmbed)]
#[folder = "docs/"]
pub struct DocsAssets;

#[derive(RustEmbed)]
#[folder = "assets/"]
pub struct BackendAssets;
