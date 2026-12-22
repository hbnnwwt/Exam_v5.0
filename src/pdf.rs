//! 轻量 PDF 生成器：将考试记录排版为 A4 PDF（内嵌系统中文字体子集）
use crate::api::export::QPart;
use crate::state::AppState;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const PAGE_W: f32 = 595.28;
const PAGE_H: f32 = 841.89;
const MARGIN: f32 = 56.69; // 2cm
const CONTENT_W: f32 = PAGE_W - 2.0 * MARGIN;

#[derive(Clone, Copy)]
struct Color {
    r: u8,
    g: u8,
    b: u8,
}

impl Color {
    const fn hex(v: u32) -> Self {
        Color {
            r: ((v >> 16) & 0xff) as u8,
            g: ((v >> 8) & 0xff) as u8,
            b: (v & 0xff) as u8,
        }
    }
    fn f(&self) -> (f32, f32, f32) {
        (self.r as f32 / 255.0, self.g as f32 / 255.0, self.b as f32 / 255.0)
    }
}

const C_TITLE: Color = Color::hex(0x2c3e50);
const C_HEADING: Color = Color::hex(0x34495e);
const C_TEXT: Color = Color::hex(0x2c3e50);
const C_WHITE: Color = Color::hex(0xffffff);
const C_GRID: Color = Color::hex(0xbdc3c7);
const C_TBL_HEADER: Color = Color::hex(0x3498db);
const C_TBL_BG: Color = Color::hex(0xecf0f1);
const C_LABEL_BG: Color = Color::hex(0x34495e);
const C_Q_BG: Color = Color::hex(0xf8f9fa);
const C_Q_BORDER: Color = Color::hex(0xdee2e6);

// ==================== 字体 ====================

struct Font {
    data: Vec<u8>,
    index: u32,
    ps_name: String,
}

struct FontMap {
    remapper: subsetter::GlyphRemapper,
    cache: HashMap<char, (u16, f32)>, // char -> (cid, width 1000)
    cid_widths: BTreeMap<u16, f32>,
    cid_unicode: HashMap<u16, char>,
}

impl FontMap {
    fn new() -> Self {
        FontMap {
            remapper: subsetter::GlyphRemapper::new(),
            cache: HashMap::new(),
            cid_widths: BTreeMap::new(),
            cid_unicode: HashMap::new(),
        }
    }
}

impl Font {
    fn load() -> Option<Font> {
        let mut candidates: Vec<(String, u32)> = Vec::new();
        if let Ok(p) = std::env::var("EXAM_PDF_FONT") {
            if !p.is_empty() {
                candidates.push((p, 0));
            }
        }
        for p in [
            "C:/Windows/Fonts/simhei.ttf",
            "C:/Windows/Fonts/msyh.ttc",
            "C:/Windows/Fonts/simkai.ttf",
            "C:/Windows/Fonts/simsun.ttc",
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/STHeiti Medium.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ] {
            candidates.push((p.to_string(), 0));
        }
        for (path, idx) in candidates {
            if let Ok(data) = std::fs::read(&path) {
                if ttf_parser::Face::parse(&data, idx).is_ok() {
                    let base = std::path::Path::new(&path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Font");
                    let ps_name: String = base.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
                    return Some(Font {
                        data,
                        index: idx,
                        ps_name: if ps_name.is_empty() { "Font".into() } else { ps_name },
                    });
                }
            }
        }
        None
    }

    fn with_face<R>(&self, f: impl FnOnce(&ttf_parser::Face) -> R) -> R {
        let face = ttf_parser::Face::parse(&self.data, self.index).expect("font parse");
        f(&face)
    }

    fn glyph(&self, ch: char) -> (u16, f32) {
        self.with_face(|face| {
            let upem = face.units_per_em() as f32;
            let gid = face
                .glyph_index(ch)
                .or_else(|| face.glyph_index('?'))
                .map(|g| g.0)
                .unwrap_or(0);
            let adv = face
                .glyph_hor_advance(ttf_parser::GlyphId(gid))
                .unwrap_or(upem as u16) as f32;
            (gid, adv * 1000.0 / upem)
        })
    }

    fn metrics(&self) -> (f32, f32, f32, [i32; 4]) {
        self.with_face(|face| {
            let upem = face.units_per_em() as f32;
            let asc = face.ascender() as f32 * 1000.0 / upem;
            let desc = face.descender() as f32 * 1000.0 / upem;
            let cap = face.capital_height().map(|c| c as f32 * 1000.0 / upem).unwrap_or(asc);
            let bb = face.global_bounding_box();
            let s = 1000.0 / upem;
            (
                asc,
                desc,
                cap,
                [
                    (bb.x_min as f32 * s) as i32,
                    (bb.y_min as f32 * s) as i32,
                    (bb.x_max as f32 * s) as i32,
                    (bb.y_max as f32 * s) as i32,
                ],
            )
        })
    }
}

fn cid_for(font: &Font, map: &mut FontMap, ch: char) -> (u16, f32) {
    if let Some(v) = map.cache.get(&ch) {
        return *v;
    }
    let (gid, w) = font.glyph(ch);
    let cid = map.remapper.remap(gid);
    let entry = (cid, w);
    map.cache.insert(ch, entry);
    map.cid_widths.insert(cid, w);
    map.cid_unicode.entry(cid).or_insert(ch);
    entry
}

fn text_width(font: &Font, map: &mut FontMap, text: &str, size: f32) -> f32 {
    let mut w = 0.0;
    for ch in text.chars() {
        let (_, cw) = cid_for(font, map, ch);
        w += cw * size / 1000.0;
    }
    w
}

fn encode_text(font: &Font, map: &mut FontMap, text: &str) -> String {
    let mut hex = String::new();
    for ch in text.chars() {
        let (cid, _) = cid_for(font, map, ch);
        hex.push_str(&format!("{:04X}", cid));
    }
    hex
}

fn wrap_text(font: &Font, map: &mut FontMap, text: &str, size: f32, max_w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        if para.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        let mut cur_w = 0.0;
        for ch in para.chars() {
            let (_, cw) = cid_for(font, map, ch);
            let cw = cw * size / 1000.0;
            if cur_w + cw > max_w && !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                cur_w = 0.0;
            }
            cur.push(ch);
            cur_w += cw;
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    lines
}

// ==================== 页面内容模型 ====================

struct ImageData {
    width: u32,
    height: u32,
    data: Vec<u8>, // zlib compressed RGB
}

enum Op {
    FillRect { x: f32, y: f32, w: f32, h: f32, color: Color },
    StrokeRect { x: f32, y: f32, w: f32, h: f32, color: Color, width: f32 },
    StrokeLine { x1: f32, y1: f32, x2: f32, y2: f32, color: Color, width: f32 },
    Text { x: f32, y: f32, size: f32, hex: String, color: Color, bold: bool },
    Image { x: f32, y: f32, w: f32, h: f32, data: Arc<ImageData> },
}

struct Page {
    ops: Vec<Op>,
    images: Vec<Arc<ImageData>>,
}

struct Layout {
    pages: Vec<Page>,
    /// 距页面顶部的距离
    y: f32,
    font: Font,
    map: FontMap,
}

impl Layout {
    fn new(font: Font) -> Self {
        Layout {
            pages: vec![Page { ops: Vec::new(), images: Vec::new() }],
            y: MARGIN,
            font,
            map: FontMap::new(),
        }
    }

    fn page(&mut self) -> &mut Page {
        self.pages.last_mut().unwrap()
    }

    fn new_page(&mut self) {
        self.pages.push(Page { ops: Vec::new(), images: Vec::new() });
        self.y = MARGIN;
    }

    fn avail(&self) -> f32 {
        PAGE_H - MARGIN - self.y
    }

    fn ensure(&mut self, h: f32) {
        if self.y + h > PAGE_H - MARGIN && self.y > MARGIN + 0.5 {
            self.new_page();
        }
    }

    fn space(&mut self, h: f32) {
        self.y += h;
    }

    fn draw_line_raw(&mut self, text: &str, x: f32, size: f32, color: Color, bold: bool) {
        let hex = encode_text(&self.font, &mut self.map, text);
        let baseline = self.y + size * 0.88;
        let pdf_y = PAGE_H - baseline;
        self.page().ops.push(Op::Text { x, y: pdf_y, size, hex, color, bold });
    }

    /// 简单段落（自动换行）
    fn para(&mut self, text: &str, size: f32, color: Color, bold: bool, x: f32, max_w: f32, leading_mul: f32) {
        let lines = wrap_text(&self.font, &mut self.map, text, size, max_w);
        let lh = size * leading_mul;
        for line in lines {
            self.ensure(lh);
            self.draw_line_raw(&line, x, size, color, bold);
            self.y += lh;
        }
    }

    fn title(&mut self, text: &str) {
        let size = 20.0;
        let w = text_width(&self.font, &mut self.map, text, size);
        self.ensure(size * 1.5);
        let x = (PAGE_W - w) / 2.0;
        self.draw_line_raw(text, x.max(MARGIN), size, C_TITLE, true);
        self.y += size * 1.5;
    }

    fn heading(&mut self, text: &str) {
        let size = 14.0;
        // 标题至少需要预留后面一点空间
        self.ensure(size * 1.5 + 18.0);
        self.y += 2.0;
        self._fit_line(text, size, C_HEADING, true, MARGIN, CONTENT_W);
        self.y += 4.0;
    }

    fn _fit_line(&mut self, text: &str, size: f32, color: Color, bold: bool, x: f32, max_w: f32) {
        let lines = wrap_text(&self.font, &mut self.map, text, size, max_w);
        let lh = size * 1.45;
        for line in lines {
            self.ensure(lh);
            self.draw_line_raw(&line, x, size, color, bold);
            self.y += lh;
        }
    }

    /// 两列信息表（左标签深色，右值浅灰）
    fn info_table(&mut self, rows: &[(String, String)], col_w: [f32; 2], font_size: f32) {
        let pad = 8.0;
        let lh = font_size * 1.35;
        for (label, value) in rows {
            let value_lines = wrap_text(&self.font, &mut self.map, value, font_size, col_w[1] - 20.0);
            let n = value_lines.len().max(1) as f32;
            let row_h = n * lh + pad * 2.0;
            if self.y + row_h > PAGE_H - MARGIN && self.y > MARGIN + 0.5 {
                self.new_page();
            }
            let y_top = self.y;
            let x0 = MARGIN;
            let x1 = MARGIN + col_w[0];
            // 绘制背景
            let pdf_y = PAGE_H - (y_top + row_h);
            self.page().ops.push(Op::FillRect { x: x0, y: pdf_y, w: col_w[0], h: row_h, color: C_LABEL_BG });
            self.page().ops.push(Op::FillRect { x: x1, y: pdf_y, w: col_w[1], h: row_h, color: C_TBL_BG });
            self.page().ops.push(Op::StrokeRect { x: x0, y: pdf_y, w: col_w[0] + col_w[1], h: row_h, color: C_GRID, width: 1.0 });
            self.page().ops.push(Op::StrokeLine { x1: x1, y1: pdf_y, x2: x1, y2: pdf_y + row_h, color: C_GRID, width: 1.0 });
            // 标签文本
            let label_lines = wrap_text(&self.font, &mut self.map, label, font_size, col_w[0] - 20.0);
            let mut ty = y_top + pad;
            for l in label_lines.iter().take(1) {
                self.y = ty;
                self.draw_line_raw(l, x0 + 10.0, font_size, C_WHITE, false);
            }
            ty += lh;
            let mut vy = y_top + pad;
            for l in value_lines {
                self.y = vy;
                self.draw_line_raw(&l, x1 + 10.0, font_size, C_TEXT, false);
                vy += lh;
            }
            let _ = ty;
            self.y = y_top + row_h;
        }
    }

    /// 统计表格（首行表头）
    fn grid_table(&mut self, header: &[String], rows: &[Vec<String>], col_w: &[f32], font_size: f32) {
        let pad = 8.0;
        let lh = font_size * 1.35;
        let row_heights = |layout: &mut Layout, cells: &[String], header_row: bool| -> f32 {
            let mut n = 1usize;
            let size = if header_row { font_size + 2.0 } else { font_size };
            for (i, c) in cells.iter().enumerate() {
                let w = col_w.get(i).copied().unwrap_or(100.0) - 12.0;
                let lines = wrap_text(&layout.font, &mut layout.map, c, size, w);
                n = n.max(lines.len());
            }
            n as f32 * lh + pad * 2.0 + if header_row { 4.0 } else { 0.0 }
        };
        let h0 = row_heights(self, header, true);
        self.ensure(h0 + lh);
        let mut y_top = self.y;
        let mut pdf_y = PAGE_H - (y_top + h0);
        self.page().ops.push(Op::FillRect { x: MARGIN, y: pdf_y, w: col_w.iter().sum(), h: h0, color: C_TBL_HEADER });
        let mut x = MARGIN;
        for (i, c) in header.iter().enumerate() {
            self.y = y_top + pad + 2.0;
            self.draw_line_raw(c, x + 6.0, font_size + 2.0, C_WHITE, true);
            x += col_w.get(i).copied().unwrap_or(100.0);
        }
        self.y = y_top + h0;
        for row in rows {
            let h = row_heights(self, row, false);
            if self.y + h > PAGE_H - MARGIN && self.y > MARGIN + 0.5 {
                self.new_page();
            }
            y_top = self.y;
            pdf_y = PAGE_H - (y_top + h);
            self.page().ops.push(Op::FillRect { x: MARGIN, y: pdf_y, w: col_w.iter().sum(), h, color: C_TBL_BG });
            self.page().ops.push(Op::StrokeRect { x: MARGIN, y: pdf_y, w: col_w.iter().sum(), h, color: C_GRID, width: 1.0 });
            let mut x = MARGIN;
            for (i, c) in row.iter().enumerate() {
                let cw = col_w.get(i).copied().unwrap_or(100.0);
                let lines = wrap_text(&self.font, &mut self.map, c, font_size, cw - 12.0);
                let mut ty = y_top + pad;
                for l in lines {
                    self.y = ty;
                    self.draw_line_raw(&l, x + 6.0, font_size, C_TEXT, false);
                    ty += lh;
                }
                if (i + 1) < row.len() {
                    let px = x + cw;
                    self.page().ops.push(Op::StrokeLine { x1: px, y1: pdf_y, x2: px, y2: pdf_y + h, color: C_GRID, width: 1.0 });
                }
                x += cw;
            }
            self.y = y_top + h;
        }
        // 外框
        self.y += 0.0;
    }

    fn image_item(&mut self, state: &AppState, path: &str, max_w: f32, max_h: f32) -> Option<(Arc<ImageData>, f32, f32)> {
        let mut p = path.trim().to_string();
        if p.starts_with("http") || p.starts_with("data:") {
            return None;
        }
        if let Some(rel) = p.strip_prefix("/uploads/") {
            p = rel.to_string();
        } else if let Some(rel) = p.strip_prefix("static/uploads/") {
            p = rel.to_string();
        } else if let Some(rel) = p.strip_prefix("uploads/") {
            p = rel.to_string();
        } else {
            p = p.trim_start_matches("./").trim_start_matches('/').to_string();
        }
        let full = state.uploads_dir.join(&p);
        let bytes = std::fs::read(&full).ok()?;
        let img = image::load_from_memory(&bytes).ok()?;
        let (w0, h0) = (img.width() as f32, img.height() as f32);
        let scale = (max_w / w0).min(max_h / h0).min(1.0);
        let dw = (w0 * scale).max(1.0);
        let dh = (h0 * scale).max(1.0);
        let rgb = img.to_rgb8();
        let (iw, ih) = rgb.dimensions();
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        use std::io::Write;
        enc.write_all(&rgb.into_raw()).ok()?;
        let compressed = enc.finish().ok()?;
        Some((Arc::new(ImageData { width: iw, height: ih, data: compressed }), dw, dh))
    }

    /// 题目内容（支持套题、文本、图片），以浅色方框呈现
    fn question_box(&mut self, state: &AppState, parts_sets: Vec<Vec<QPart>>, is_set: bool) {
        let pad = 8.0;
        let indent = 12.0;
        let size = 10.0;
        let lh = size * 1.35;
        let box_x = MARGIN + indent;
        let box_w = CONTENT_W - indent * 2.0;
        let inner_x = box_x + pad;
        let inner_w = box_w - pad * 2.0;

        enum Item {
            Line { text: String, bold: bool, h: f32, size: f32 },
            Image { data: Arc<ImageData>, w: f32, h: f32 },
        }
        let mut items: Vec<Item> = Vec::new();
        let mut any = false;
        for (si, parts) in parts_sets.iter().enumerate() {
            if is_set {
                items.push(Item::Line { text: format!("第{}题", si + 1), bold: true, h: lh + 4.0, size: size + 1.0 });
            }
            for p in parts {
                match p {
                    QPart::Txt(t) => {
                        any = true;
                        for l in wrap_text(&self.font, &mut self.map, t, size, inner_w) {
                            items.push(Item::Line { text: l, bold: false, h: lh, size });
                        }
                    }
                    QPart::Img { src, .. } => {
                        any = true;
                        match self.image_item(state, src, inner_w, 260.0) {
                            Some((data, dw, dh)) => items.push(Item::Image { data, w: dw, h: dh }),
                            None => items.push(Item::Line {
                                text: format!("[图片无法显示: {}]", src),
                                bold: false,
                                h: lh,
                                size,
                            }),
                        }
                    }
                }
            }
        }
        if !any && items.is_empty() {
            items.push(Item::Line { text: "暂无内容".into(), bold: false, h: lh, size });
        }

        let mut idx = 0usize;
        while idx < items.len() {
            let avail = self.avail();
            if avail < pad * 2.0 + 20.0 && self.y > MARGIN + 0.5 {
                self.new_page();
            }
            let avail = self.avail();
            // 计算本页能容纳的条目
            let mut used = pad * 2.0;
            let mut end = idx;
            while end < items.len() {
                let ih = match &items[end] {
                    Item::Line { h, .. } => *h + 2.0,
                    Item::Image { h, .. } => *h + 8.0,
                };
                if used + ih > avail && end > idx {
                    break;
                }
                used += ih;
                end += 1;
            }
            let box_h = used.min(avail);
            let y_top = self.y;
            let pdf_y = PAGE_H - (y_top + box_h);
            self.page().ops.push(Op::FillRect { x: box_x, y: pdf_y, w: box_w, h: box_h, color: C_Q_BG });
            self.page().ops.push(Op::StrokeRect { x: box_x, y: pdf_y, w: box_w, h: box_h, color: C_Q_BORDER, width: 1.0 });
            let mut cy = y_top + pad;
            for k in idx..end {
                match &items[k] {
                    Item::Line { text, bold, h, size: fs } => {
                        self.y = cy + if *bold { 1.0 } else { 0.0 };
                        self.draw_line_raw(text, inner_x, *fs, C_TEXT, *bold);
                        cy += *h + 2.0;
                    }
                    Item::Image { data, w, h } => {
                        let img_y_top = cy + 2.0;
                        let pdf_iy = PAGE_H - (img_y_top + *h);
                        let ix = inner_x + (inner_w - *w) / 2.0;
                        let idx_in_page = {
                            let page = self.page();
                            let pos = page.images.iter().position(|x| Arc::ptr_eq(x, data));
                            match pos {
                                Some(p) => p,
                                None => {
                                    page.images.push(data.clone());
                                    page.images.len() - 1
                                }
                            }
                        };
                        self.page().ops.push(Op::Image { x: ix, y: pdf_iy, w: *w, h: *h, data: data.clone() });
                        let _ = idx_in_page;
                        cy += *h + 8.0;
                    }
                }
            }
            self.y = y_top + box_h;
            idx = end;
            if idx < items.len() {
                self.new_page();
            }
        }
    }
}

// ==================== PDF 序列化 ====================

fn fmt_color(c: Color) -> String {
    let (r, g, b) = c.f();
    format!("{:.3} {:.3} {:.3}", r, g, b)
}

fn build_content_stream(page: &Page) -> Vec<u8> {
    let mut out = String::new();
    for op in &page.ops {
        match op {
            Op::FillRect { x, y, w, h, color } => {
                out.push_str(&format!("{} rg {:.2} {:.2} {:.2} {:.2} re f\n", fmt_color(*color), x, y, w, h));
            }
            Op::StrokeRect { x, y, w, h, color, width } => {
                out.push_str(&format!("{} RG {:.2} w {:.2} {:.2} {:.2} {:.2} re S\n", fmt_color(*color), width, x, y, w, h));
            }
            Op::StrokeLine { x1, y1, x2, y2, color, width } => {
                out.push_str(&format!("{} RG {:.2} w {:.2} {:.2} m {:.2} {:.2} l S\n", fmt_color(*color), width, x1, y1, x2, y2));
            }
            Op::Text { x, y, size, hex, color, bold } => {
                out.push_str("BT\n");
                out.push_str(&format!("{} rg\n", fmt_color(*color)));
                if *bold {
                    out.push_str(&format!("{} RG {:.2} w 2 Tr\n", fmt_color(*color), size * 0.035));
                }
                out.push_str(&format!("/F1 {:.2} Tf\n1 0 0 1 {:.2} {:.2} Tm\n<{}> Tj\n", size, x, y, hex));
                if *bold {
                    out.push_str("0 Tr\n");
                }
                out.push_str("ET\n");
            }
            Op::Image { x, y, w, h, data } => {
                let name_idx = page
                    .images
                    .iter()
                    .position(|im| Arc::ptr_eq(im, data))
                    .map(|i| i + 1)
                    .unwrap_or(1);
                out.push_str(&format!(
                    "q {:.2} 0 0 {:.2} {:.2} {:.2} cm /Im{} Do Q\n",
                    w, h, x, y, name_idx
                ));
            }
        }
    }
    out.into_bytes()
}

struct PdfWriter {
    objects: Vec<Vec<u8>>,
}

impl PdfWriter {
    fn new() -> Self {
        PdfWriter { objects: Vec::new() }
    }
    /// 返回对象编号（从 1 开始）
    fn alloc(&mut self) -> usize {
        self.objects.push(Vec::new());
        self.objects.len()
    }
    fn set(&mut self, id: usize, content: Vec<u8>) {
        self.objects[id - 1] = content;
    }
    fn add(&mut self, content: Vec<u8>) -> usize {
        self.objects.push(content);
        self.objects.len()
    }
    fn set_stream(&mut self, id: usize, dict_extra: &str, data: &[u8]) {
        let mut content = Vec::new();
        content.extend_from_slice(
            format!("<< {} /Length {} >>\nstream\n", dict_extra, data.len()).as_bytes(),
        );
        content.extend_from_slice(data);
        content.extend_from_slice(b"\nendstream");
        self.set(id, content);
    }

    fn finish(&self, root_id: usize) -> Vec<u8> {
        let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = vec![0usize; self.objects.len() + 1];
        for (i, obj) in self.objects.iter().enumerate() {
            offsets[i + 1] = out.len();
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(obj);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref_pos = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n", self.objects.len() + 1).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for i in 1..=self.objects.len() {
            out.extend_from_slice(format!("{:010} 00000 n \n", offsets[i]).as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root {} 0 R >>\nstartxref\n{}\n%%EOF\n",
                self.objects.len() + 1,
                root_id,
                xref_pos
            )
            .as_bytes(),
        );
        out
    }
}

fn zlib_compress(data: &[u8]) -> Vec<u8> {
    use flate2::write::ZlibEncoder;
    use std::io::Write;
    let mut enc = ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = enc.write_all(data);
    enc.finish().unwrap_or_default()
}

fn print_hex_to_unicode(cid_unicode: &HashMap<u16, char>) -> String {
    let mut map: BTreeMap<u16, String> = BTreeMap::new();
    for (cid, ch) in cid_unicode {
        let mut units = [0u16; 2];
        for u in ch.encode_utf16(&mut units) {
            map.entry(*cid).or_default().push_str(&format!("{:04X}", u));
        }
    }
    let mut cmap = String::new();
    cmap.push_str("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n");
    cmap.push_str("/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n");
    cmap.push_str("/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n");
    cmap.push_str("1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
    let entries: Vec<(u16, String)> = map.into_iter().collect();
    for chunk in entries.chunks(100) {
        cmap.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for (cid, uni) in chunk {
            cmap.push_str(&format!("<{:04X}> <{}>\n", cid, uni));
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    cmap
}

fn serialize_pdf(layout: &Layout) -> Result<Vec<u8>, String> {
    let font = &layout.font;
    let map = &layout.map;
    let mut w = PdfWriter::new();

    let catalog_id = w.alloc();
    let pages_id = w.alloc();
    let font_id = w.alloc();
    let cidfont_id = w.alloc();
    let descriptor_id = w.alloc();
    let fontfile_id = w.alloc();
    let tounicode_id = w.alloc();

    // 子集化字体
    let subset = subsetter::subset(&font.data, font.index, &map.remapper)
        .map_err(|e| format!("字体子集化失败: {:?}", e))?;
    let font_stream = zlib_compress(&subset);
    w.set_stream(
        fontfile_id,
        &format!("/Filter /FlateDecode /Length1 {}", subset.len()),
        &font_stream,
    );

    let (asc, desc, cap, bbox) = font.metrics();
    let ps = format!("EXAM{}", font.ps_name);
    let descriptor = format!(
        "<< /Type /FontDescriptor /FontName /{} /Flags 4 /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {:.0} /Descent {:.0} /CapHeight {:.0} /StemV 80 /FontFile2 {} 0 R >>",
        ps, bbox[0], bbox[1], bbox[2], bbox[3], asc, desc, cap, fontfile_id
    );
    w.set(descriptor_id, descriptor.into_bytes());

    // W 数组
    let mut w_arr = String::from("[");
    for (cid, width) in &map.cid_widths {
        w_arr.push_str(&format!("{} [{}] ", cid, (*width).round() as i64));
    }
    w_arr.push(']');
    let cidfont = format!(
        "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {} 0 R /DW 1000 /W {} /CIDToGIDMap /Identity >>",
        ps, descriptor_id, w_arr
    );
    w.set(cidfont_id, cidfont.into_bytes());

    let type0 = format!(
        "<< /Type /Font /Subtype /Type0 /BaseFont /{} /Encoding /Identity-H /DescendantFonts [{} 0 R] /ToUnicode {} 0 R >>",
        ps, cidfont_id, tounicode_id
    );
    w.set(font_id, type0.into_bytes());

    let cmap = print_hex_to_unicode(&map.cid_unicode);
    let cmap_z = zlib_compress(cmap.as_bytes());
    w.set_stream(tounicode_id, "/Filter /FlateDecode", &cmap_z);

    // 页面
    let mut page_ids = Vec::new();
    for page in &layout.pages {
        let content = build_content_stream(page);
        let content_z = zlib_compress(&content);
        let content_id = w.add(Vec::new());
        w.set_stream(content_id, "/Filter /FlateDecode", &content_z);

        let mut image_ids = Vec::new();
        for (i, img) in page.images.iter().enumerate() {
            let img_id = w.add(Vec::new());
            w.set_stream(
                img_id,
                &format!(
                    "/Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode",
                    img.width, img.height
                ),
                &img.data,
            );
            image_ids.push((format!("Im{}", i + 1), img_id));
        }
        let xobjects = if image_ids.is_empty() {
            String::new()
        } else {
            let mut s = String::from("/XObject << ");
            for (name, id) in &image_ids {
                s.push_str(&format!("/{} {} 0 R ", name, id));
            }
            s.push_str(">> ");
            s
        };
        let page_dict = format!(
            "<< /Type /Page /Parent {} 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font << /F1 {} 0 R >> {}>> /Contents {} 0 R >>",
            pages_id, PAGE_W, PAGE_H, font_id, xobjects, content_id
        );
        let page_id = w.add(page_dict.into_bytes());
        page_ids.push(page_id);
    }

    let kids: String = page_ids.iter().map(|id| format!("{} 0 R ", id)).collect();
    w.set(
        pages_id,
        format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids, page_ids.len()).into_bytes(),
    );
    w.set(catalog_id, format!("<< /Type /Catalog /Pages {} 0 R >>", pages_id).into_bytes());

    Ok(w.finish(catalog_id))
}

// ==================== 业务入口 ====================

pub fn render_exam_report(state: &AppState, students: &[Value]) -> Result<Vec<u8>, String> {
    let font = Font::load().ok_or_else(|| {
        "未找到可用的中文字体（Windows 需要 simhei.ttf 或 msyh.ttc）".to_string()
    })?;
    let mut l = Layout::new(font);
    let now = chrono::Local::now();

    l.title("研究生复试考试记录");
    l.space(12.0);
    l.para(&format!("导出时间: {}", now.format("%Y年%m月%d日 %H:%M:%S")), 11.0, C_TEXT, false, MARGIN, CONTENT_W, 1.3);
    l.space(10.0);

    let total = students.len();
    let completed = students
        .iter()
        .filter(|s| s.get("isCompleted").and_then(|v| v.as_bool()) == Some(true))
        .count();
    let rate = if total > 0 {
        ((completed as f64 / total as f64 * 1000.0).round()) / 10.0
    } else {
        0.0
    };
    l.para(
        &format!("总计学生数: {} 人 | 已完成考试: {} 人 | 完成率: {}%", total, completed, rate),
        11.0,
        C_TEXT,
        false,
        MARGIN,
        CONTENT_W,
        1.3,
    );
    l.space(12.0);

    // 专业科目分布
    let mut subject_counts: Vec<(String, i64)> = Vec::new();
    for s in students {
        if let Some(subj) = s.get("professionalSubject").and_then(|v| v.as_str()) {
            if subj.is_empty() {
                continue;
            }
            if let Some(e) = subject_counts.iter_mut().find(|(k, _)| k == subj) {
                e.1 += 1;
            } else {
                subject_counts.push((subj.to_string(), 1));
            }
        }
    }
    if !subject_counts.is_empty() {
        l.heading("专业科目分布:");
        let header = vec!["专业科目".to_string(), "学生数量".to_string()];
        let rows: Vec<Vec<String>> = subject_counts
            .iter()
            .map(|(name, cnt)| vec![name.clone(), format!("{}人", cnt)])
            .collect();
        l.grid_table(&header, &rows, &[226.77, 113.39], 10.0);
        l.space(18.0);
    }

    for (i, s) in students.iter().enumerate() {
        if i > 0 {
            l.space(14.0);
        }
        let num = s.get("studentNumber").and_then(|v| v.as_str()).unwrap_or("");
        let name = s.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let is_completed = s.get("isCompleted").and_then(|v| v.as_bool()).unwrap_or(false);
        let mut title = format!("学生编号: {}", num);
        if !name.is_empty() {
            title.push_str(&format!(" - {}", name));
        }
        title.push_str(if is_completed { " (已完成)" } else { " (未完成)" });
        l.heading(&title);
        l.space(2.0);

        let duration = s
            .get("durationMinutes")
            .and_then(|v| v.as_f64())
            .map(|d| format!("{}分钟", d))
            .unwrap_or_else(|| "未计时".into());
        let rows = vec![
            ("当前步骤".to_string(), s.get("currentStep").and_then(|v| v.as_str()).unwrap_or("").to_string()),
            ("考试状态".to_string(), s.get("examStatus").and_then(|v| v.as_str()).unwrap_or("").to_string()),
            ("开始时间".to_string(), s.get("startTime").and_then(|v| v.as_str()).unwrap_or("未开始").to_string()),
            ("结束时间".to_string(), s.get("endTime").and_then(|v| v.as_str()).unwrap_or("未结束").to_string()),
            ("考试时长".to_string(), duration),
            ("专业科目".to_string(), s.get("professionalSubject").and_then(|v| v.as_str()).unwrap_or("未选择").to_string()),
        ];
        l.info_table(&rows, [113.39, 226.77], 10.0);
        l.space(8.0);

        for (key, label) in [("translationInfo", "英文翻译题目"), ("professionalInfo", "专业问题")] {
            if let Some(info) = s.get(key).filter(|v| v.is_object()) {
                let qnum = info.get("questionNumber").and_then(|v| v.as_i64()).unwrap_or(0);
                l.heading(&format!("{} (题目编号: {})", label, qnum));
                l.space(2.0);
                let content = info.get("questionContent").cloned().unwrap_or(Value::Null);
                let (is_set, sets) = crate::api::export::parse_question_content(&content);
                l.question_box(state, sets, is_set);
                l.space(10.0);
            }
        }
    }

    l.space(18.0);
    l.para(
        &format!(
            "北京石油化工学院 | 研究生复试管理系统 V1.0 | 软著登记号：2026SR1230722 | 生成时间: {}",
            now.format("%Y-%m-%d %H:%M:%S")
        ),
        11.0,
        C_TEXT,
        false,
        MARGIN,
        CONTENT_W,
        1.3,
    );

    serialize_pdf(&l)
}