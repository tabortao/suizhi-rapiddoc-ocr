//! 输出侧：把 SDK 的 Document 落成 md / middle.json / content_list.json / images。

use anyhow::{bail, Context, Result};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use rapiddoc::RapidDocDocument;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Md,
    Middle,
    ContentList,
    All,
}

impl Format {
    pub fn parse(text: &str) -> Result<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "md" | "markdown" => Ok(Self::Md),
            "middle" | "middle_json" => Ok(Self::Middle),
            "content_list" | "content-list" | "list" => Ok(Self::ContentList),
            "all" => Ok(Self::All),
            other => bail!("未知输出格式: {other}（可选 md / middle / content_list / all）"),
        }
    }

    fn wants_md(self) -> bool {
        matches!(self, Self::Md | Self::All)
    }

    fn wants_middle(self) -> bool {
        matches!(self, Self::Middle | Self::All)
    }

    fn wants_content_list(self) -> bool {
        matches!(self, Self::ContentList | Self::All)
    }
}

/// 一次解析的完整产物，尚未落盘。
pub struct Product {
    pub stem: String,
    pub markdown: String,
    pub middle: Value,
    pub content_list: Value,
    pub images: BTreeMap<String, Vec<u8>>,
    /// 实际处理的页数（受 `--pages` 影响）。
    pub pages: usize,
    /// 源文档总页数。
    pub source_pages: usize,
    pub diagnostics: Vec<String>,
    pub elapsed_ms: u128,
}

impl Product {
    pub fn from_document(
        document: RapidDocDocument,
        stem: String,
        elapsed_ms: u128,
    ) -> Result<Self> {
        let markdown = match &document.markdown {
            Value::String(text) => text.clone(),
            other => serde_json::to_string(other).context("Markdown 结构不是字符串")?,
        };
        let middle =
            serde_json::to_value(&document.middle_json).context("序列化 middle_json 失败")?;
        let content_list = prune_discarded(document.content_list_json);
        let pages = handled_pages(&middle, &content_list);
        let images = document
            .images
            .into_iter()
            .map(|(name, data)| (name, data.as_ref().to_vec()))
            .collect();
        Ok(Self {
            stem,
            markdown,
            middle,
            content_list,
            images,
            pages,
            source_pages: document.source_page_count.max(pages),
            diagnostics: document.diagnostics,
            elapsed_ms,
        })
    }

    /// 多页码区间解析后合并：正文顺序拼接，`page_idx` 顺延，图片合并。
    pub fn concat(parts: Vec<Self>) -> Self {
        let mut iter = parts.into_iter();
        let Some(mut base) = iter.next() else {
            return Self {
                stem: "output".into(),
                markdown: String::new(),
                middle: json!({ "pdf_info": [] }),
                content_list: json!([]),
                images: BTreeMap::new(),
                pages: 0,
                source_pages: 0,
                diagnostics: Vec::new(),
                elapsed_ms: 0,
            };
        };
        for part in iter {
            let offset = base.pages;
            if !base.markdown.is_empty() && !part.markdown.is_empty() {
                base.markdown.push_str("\n\n");
            }
            base.markdown.push_str(&part.markdown);
            // 偏移量只作用于新并入的那段，已合并的部分不能被二次平移。
            let mut content = part.content_list;
            shift_page_idx(&mut content, offset);
            merge_array_field(&mut base.content_list, content);
            let mut middle = part.middle;
            shift_pdf_info(&mut middle, offset);
            merge_pdf_info(&mut base.middle, middle);
            base.images.extend(part.images);
            base.pages += part.pages;
            base.source_pages = base.source_pages.max(part.source_pages);
            base.diagnostics.extend(part.diagnostics);
            base.elapsed_ms += part.elapsed_ms;
        }
        base
    }

    /// 供 `--json-report` / `--base64-out` 使用的机器可读结构。
    pub fn to_json(&self, with_payload: bool) -> Value {
        let mut map = Map::new();
        map.insert("stem".into(), json!(self.stem));
        map.insert("pages".into(), json!(self.pages));
        map.insert("source_pages".into(), json!(self.source_pages));
        map.insert("elapsed_ms".into(), json!(self.elapsed_ms));
        map.insert("diagnostics".into(), json!(self.diagnostics));
        map.insert("image_count".into(), json!(self.images.len()));
        if with_payload {
            map.insert("markdown".into(), json!(self.markdown));
            map.insert("middle_json".into(), self.middle.clone());
            map.insert("content_list".into(), self.content_list.clone());
            let images: Map<String, Value> = self
                .images
                .iter()
                .map(|(name, data)| (name.clone(), json!(BASE64.encode(data))))
                .collect();
            map.insert("images".into(), Value::Object(images));
        }
        Value::Object(map)
    }

    /// 写盘，返回实际写出的文件列表。
    pub fn write(
        &self,
        dir: &Path,
        format: Format,
        image_dir: &str,
        meta: bool,
    ) -> Result<Vec<PathBuf>> {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("创建输出目录失败: {}", dir.display()))?;
        let stem = claim_stem(dir, &self.stem);
        let mut written = Vec::new();

        if format.wants_md() {
            let path = dir.join(format!("{stem}.md"));
            std::fs::write(&path, &self.markdown)
                .with_context(|| format!("写 {}", path.display()))?;
            written.push(path);
        }
        if format.wants_middle() {
            let path = dir.join(format!("{stem}.middle.json"));
            std::fs::write(&path, pretty(&self.middle)?)
                .with_context(|| format!("写 {}", path.display()))?;
            written.push(path);
        }
        if format.wants_content_list() {
            let path = dir.join(format!("{stem}.content_list.json"));
            std::fs::write(&path, pretty(&self.content_list)?)
                .with_context(|| format!("写 {}", path.display()))?;
            written.push(path);
        }
        if !self.images.is_empty() && (format.wants_md() || format.wants_content_list()) {
            let image_root = dir.join(image_dir);
            std::fs::create_dir_all(&image_root)
                .with_context(|| format!("创建图片目录失败: {}", image_root.display()))?;
            for (name, data) in &self.images {
                let path = image_root.join(file_name_of(name));
                std::fs::write(&path, data)
                    .with_context(|| format!("写图片失败: {}", path.display()))?;
            }
            written.push(image_root);
        }
        if meta {
            let path = dir.join(format!("{stem}.meta.json"));
            std::fs::write(&path, pretty(&self.to_json(false))?)
                .with_context(|| format!("写 {}", path.display()))?;
            written.push(path);
        }
        Ok(written)
    }
}

fn pretty(value: &Value) -> Result<String> {
    serde_json::to_string_pretty(value).context("序列化 JSON 失败")
}

/// SDK 会在 content_list 里带内部标记 `discarded`（页眉/页脚/判为噪声的块）。
/// MinerU 原生 content_list 没有这个类型，这里过滤掉以保持下游兼容。
fn prune_discarded(value: Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .filter(|item| item.get("type").and_then(Value::as_str) != Some("discarded"))
                .collect(),
        ),
        other => other,
    }
}

/// 实际处理页数：优先数 middle 的 pdf_info，退化为 content_list 的最大 page_idx + 1。
fn handled_pages(middle: &Value, content_list: &Value) -> usize {
    if let Some(pages) = middle.get("pdf_info").and_then(Value::as_array) {
        if !pages.is_empty() {
            return pages.len();
        }
    }
    content_list
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .filter_map(|item| item.get("page_idx").and_then(Value::as_u64))
                .max()
        })
        .map(|max| max as usize + 1)
        .unwrap_or(0)
}

fn file_name_of(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

/// 同名产物已存在时改用 `<stem>-2`，保证一次运行不覆盖历史结果。
fn claim_stem(dir: &Path, stem: &str) -> String {
    let taken = |candidate: &str| {
        dir.join(format!("{candidate}.md")).exists()
            || dir.join(format!("{candidate}.middle.json")).exists()
            || dir.join(format!("{candidate}.content_list.json")).exists()
    };
    if !taken(stem) {
        return stem.to_string();
    }
    for index in 2..1000 {
        let candidate = format!("{stem}-{index}");
        if !taken(&candidate) {
            return candidate;
        }
    }
    stem.to_string()
}

fn shift_page_idx(value: &mut Value, offset: usize) {
    if offset == 0 {
        return;
    }
    let Some(items) = value.as_array_mut() else {
        return;
    };
    for item in items {
        if let Some(index) = item.get("page_idx").and_then(Value::as_u64) {
            item["page_idx"] = json!(index as usize + offset);
        }
    }
}

fn merge_array_field(target: &mut Value, extra: Value) {
    match (target.as_array_mut(), extra) {
        (Some(dst), Value::Array(items)) => dst.extend(items),
        (None, other) => *target = other,
        _ => {}
    }
}

fn shift_pdf_info(middle: &mut Value, offset: usize) {
    if offset == 0 {
        return;
    }
    let Some(pages) = middle.get_mut("pdf_info").and_then(Value::as_array_mut) else {
        return;
    };
    for page in pages {
        if let Some(index) = page.get("page_idx").and_then(Value::as_u64) {
            page["page_idx"] = json!(index as usize + offset);
        }
    }
}

fn merge_pdf_info(target: &mut Value, extra: Value) {
    let Some(extra_pages) = extra.get("pdf_info").and_then(Value::as_array).cloned() else {
        return;
    };
    if let Some(pages) = target.get_mut("pdf_info").and_then(Value::as_array_mut) {
        pages.extend(extra_pages);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn product(pages: usize, markdown: &str, page_idx: usize) -> Product {
        Product {
            stem: "x".into(),
            markdown: markdown.into(),
            middle: json!({ "pdf_info": [{ "page_idx": page_idx }] }),
            content_list: json!([{ "type": "text", "text": "t", "page_idx": page_idx }]),
            images: BTreeMap::new(),
            pages,
            source_pages: pages,
            diagnostics: Vec::new(),
            elapsed_ms: 1,
        }
    }

    #[test]
    fn concat_shifts_page_idx() {
        let merged = Product::concat(vec![product(2, "a", 0), product(1, "b", 0)]);
        assert_eq!(merged.pages, 3);
        assert_eq!(merged.markdown, "a\n\nb");
        assert_eq!(merged.content_list[1]["page_idx"], json!(2));
        assert_eq!(merged.middle["pdf_info"][1]["page_idx"], json!(2));
    }

    #[test]
    fn concat_of_single_part_is_identity() {
        let merged = Product::concat(vec![product(4, "only", 0)]);
        assert_eq!(merged.pages, 4);
        assert_eq!(merged.markdown, "only");
    }

    #[test]
    fn format_parsing() {
        assert_eq!(Format::parse("MD").unwrap(), Format::Md);
        assert_eq!(Format::parse("middle").unwrap(), Format::Middle);
        assert_eq!(Format::parse("content-list").unwrap(), Format::ContentList);
        assert_eq!(Format::parse("all").unwrap(), Format::All);
        assert!(Format::parse("docx").is_err());
    }

    #[test]
    fn base64_payload_embeds_images() {
        let mut item = product(1, "a", 0);
        item.images.insert("a.jpg".into(), vec![1, 2, 3]);
        let payload = item.to_json(true);
        assert_eq!(payload["images"]["a.jpg"], json!("AQID"));
        assert_eq!(payload["image_count"], json!(1));
        let light = item.to_json(false);
        assert!(light.get("images").is_none());
    }

    #[test]
    fn image_paths_are_flattened() {
        assert_eq!(file_name_of("images/a.jpg"), "a.jpg");
        assert_eq!(file_name_of("a.jpg"), "a.jpg");
    }
}
