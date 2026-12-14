//! 输入侧：类型判别、页码范围、图片 → PDF。
//!
//! RapidDoc 的 Rust 入口只接受 PDF 与 Office（内含 ZIP/OLE 嗅探），
//! 图片必须先包成 PDF；页面尺寸按渲染 DPI 换算，保证 1 像素 = 1 像素进入管线。

use anyhow::{bail, Context, Result};
use printpdf::{ColorBits, ColorSpace, Image, ImageTransform, ImageXObject, Mm, PdfDocument, Px};
use std::path::{Path, PathBuf};

/// 与 SDK 内部渲染分辨率一致（`Config::request` 里写死 200），图片页据此换算物理尺寸。
pub const RENDER_DPI: f32 = 200.0;

const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"];
const OFFICE_EXT: &[&str] = &["doc", "docx", "xls", "xlsx", "ppt", "pptx"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Image,
    Pdf,
    Office,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "图片",
            Self::Pdf => "PDF",
            Self::Office => "Office",
        }
    }
}

/// 一次性输入：本地文件，或从 stdin 读到的字节（带虚拟文件名）。
pub enum Source {
    Path(PathBuf),
    Bytes { name: String, data: Vec<u8> },
}

impl Source {
    pub fn name(&self) -> String {
        match self {
            Self::Path(path) => path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("input")
                .to_string(),
            Self::Bytes { name, .. } => name.clone(),
        }
    }

    /// 产物文件名主干（不含扩展名）。
    pub fn stem(&self) -> String {
        match self {
            Self::Path(path) => path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("output")
                .to_string(),
            Self::Bytes { name, .. } => Path::new(name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("output")
                .to_string(),
        }
    }

    pub fn kind(&self) -> Kind {
        classify_name(&self.name())
    }

    /// 读取字节；HTTP(S) 输入由 SDK 自己下载，这里返回 None。
    pub fn read(&self) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Bytes { data, .. } => Ok(Some(data.clone())),
            Self::Path(path) => {
                if is_url(&path.to_string_lossy()) {
                    return Ok(None);
                }
                let data =
                    std::fs::read(path).with_context(|| format!("读取失败: {}", path.display()))?;
                if data.is_empty() {
                    bail!("文件为空: {}", path.display());
                }
                Ok(Some(data))
            }
        }
    }
}

pub fn is_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

pub fn classify_name(name: &str) -> Kind {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if IMAGE_EXT.contains(&ext.as_str()) {
        Kind::Image
    } else if OFFICE_EXT.contains(&ext.as_str()) {
        Kind::Office
    } else {
        Kind::Pdf
    }
}

/// 页码范围（1-based 输入，内部 0-based、右开区间）。
#[derive(Clone, Debug, Default)]
pub struct PageRanges(Vec<(usize, usize)>);

impl PageRanges {
    /// 解析 `1-3,5` 形式；空串或 None 表示全部。
    pub fn parse(text: Option<&str>) -> Result<Self> {
        let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else {
            return Ok(Self::default());
        };
        let mut out = Vec::new();
        for part in text.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let bounds: Vec<&str> = part.split('-').map(str::trim).collect();
            let (start, end) = match bounds.as_slice() {
                [one] => {
                    let page = parse_page(one, part)?;
                    (page, page)
                }
                [from, to] => {
                    let start = if from.is_empty() {
                        1
                    } else {
                        parse_page(from, part)?
                    };
                    let end = if to.is_empty() {
                        usize::MAX
                    } else {
                        parse_page(to, part)?
                    };
                    (start, end)
                }
                _ => bail!("页码范围写法错误: {part}"),
            };
            if end < start {
                bail!("页码范围起止颠倒: {part}");
            }
            // 1-based 含尾区间正好等于 0-based 右开区间，无需换算尾端。
            out.push((start - 1, end));
        }
        if out.is_empty() {
            bail!("页码范围为空: {text}");
        }
        out.sort_unstable();
        Ok(Self(out))
    }

    pub fn is_all(&self) -> bool {
        self.0.is_empty()
    }

    /// 段的 (start, end) 列表，0-based 右开区间；`usize::MAX` 表示到文档末尾。
    pub fn segments(&self) -> &[(usize, usize)] {
        &self.0
    }
}

fn parse_page(text: &str, whole: &str) -> Result<usize> {
    let page: usize = text
        .parse()
        .with_context(|| format!("页码不是数字: {whole}"))?;
    if page == 0 {
        bail!("页码从 1 开始: {whole}");
    }
    Ok(page)
}

/// 图片 → PDF（可多页）。返回 PDF 字节。
///
/// 页面尺寸 = 像素 × 72/200 pt（即 25.4/200 mm），与 SDK 的 200 DPI 渲染 1:1，
/// 不做任何缩放，避免小字被重采样。
pub fn image_to_pdf(bytes: &[u8], split_long: bool) -> Result<Vec<u8>> {
    let image = image::load_from_memory(bytes)
        .context("无法解码图片（支持 png/jpg/webp/bmp/tiff）")?;
    let (width, height) = (image.width() as usize, image.height() as usize);
    if width == 0 || height == 0 {
        bail!("图片尺寸为 0");
    }
    let rgb = to_rgb_on_white(&image);
    let bands = if split_long {
        plan_bands(&rgb, width, height)
    } else {
        vec![(0, height)]
    };
    write_pdf(&rgb, width, &bands)
}

/// 铺白底后取 RGB；扫描件与截图常见的 alpha 通道在此消掉，避免透明区变黑。
fn to_rgb_on_white(image: &image::DynamicImage) -> Vec<u8> {
    let rgba = image.to_rgba8();
    let mut out = Vec::with_capacity(rgba.len() / 4 * 3);
    for pixel in rgba.pixels() {
        let alpha = pixel[3] as u32;
        for channel in 0..3 {
            let value = pixel[channel] as u32;
            out.push(((value * alpha + 255 * (255 - alpha)) / 255) as u8);
        }
    }
    out
}

fn write_pdf(rgb: &[u8], width: usize, bands: &[(usize, usize)]) -> Result<Vec<u8>> {
    let mm = |px: usize| Mm(px as f32 * 25.4 / RENDER_DPI);
    let first = bands.first().context("图片没有可输出的页面")?;
    let (doc, first_page, first_layer) =
        PdfDocument::new("page", mm(width), mm(first.1 - first.0), "Layer");
    for (index, &(top, bottom)) in bands.iter().enumerate() {
        let band_height = bottom - top;
        let (page_index, layer_index) = if index == 0 {
            (first_page, first_layer)
        } else {
            doc.add_page(mm(width), mm(band_height), "Layer")
        };
        let layer = doc.get_page(page_index).get_layer(layer_index);
        let start = top * width * 3;
        let end = bottom * width * 3;
        let xobject = ImageXObject {
            width: Px(width),
            height: Px(band_height),
            color_space: ColorSpace::Rgb,
            bits_per_component: ColorBits::Bit8,
            interpolate: true,
            image_data: rgb[start..end].to_vec(),
            image_filter: None,
            smask: None,
            clipping_bbox: None,
        };
        Image::from(xobject).add_to_layer(
            layer,
            ImageTransform {
                dpi: Some(RENDER_DPI),
                ..Default::default()
            },
        );
    }
    doc.save_to_bytes().context("写出 PDF 失败")
}

/// 超长图切页：目标页高 = 宽 × √2（A4 比例），切点吸附到附近的全宽近白行。
fn plan_bands(rgb: &[u8], width: usize, height: usize) -> Vec<(usize, usize)> {
    let target = (width as f32 * std::f32::consts::SQRT_2) as usize;
    if target == 0 || (height as f32) <= 1.5 * target as f32 {
        return vec![(0, height)];
    }
    let pages = (height.div_ceil(target)).clamp(2, 128);
    let search = (target / 3).max(1);
    let mut cuts = Vec::with_capacity(pages - 1);
    for index in 1..pages {
        let ideal = index * height / pages;
        let low = ideal.saturating_sub(search);
        let high = (ideal + search).min(height);
        let mut best = ideal;
        let mut best_gap = usize::MAX;
        let mut y = low;
        while y < high {
            if is_blank_row(rgb, width, y) {
                let start = y;
                while y < high && is_blank_row(rgb, width, y) {
                    y += 1;
                }
                let middle = start + (y - start) / 2;
                let gap = middle.abs_diff(ideal);
                if gap < best_gap {
                    best_gap = gap;
                    best = middle;
                }
            } else {
                y += 1;
            }
        }
        if cuts.last().is_some_and(|&last| best <= last) {
            best = ideal.max(cuts.last().unwrap() + 1);
        }
        if best < height {
            cuts.push(best);
        }
    }
    let mut bands = Vec::with_capacity(cuts.len() + 1);
    let mut top = 0;
    for cut in cuts {
        bands.push((top, cut));
        top = cut;
    }
    bands.push((top, height));
    bands.retain(|(a, b)| b > a);
    bands
}

fn is_blank_row(rgb: &[u8], width: usize, y: usize) -> bool {
    let start = y * width * 3;
    let row = &rgb[start..start + width * 3];
    row.chunks_exact(3)
        .all(|pixel| pixel[0] >= 245 && pixel[1] >= 245 && pixel[2] >= 245)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_page_ranges() {
        let ranges = PageRanges::parse(Some("1-3,5")).unwrap();
        assert_eq!(ranges.segments(), &[(0, 3), (4, 5)]);
        assert!(!ranges.is_all());
    }

    #[test]
    fn open_ended_range_reaches_document_end() {
        let ranges = PageRanges::parse(Some("2-")).unwrap();
        assert_eq!(ranges.segments(), &[(1, usize::MAX)]);
    }

    #[test]
    fn blank_ranges_mean_all() {
        assert!(PageRanges::parse(None).unwrap().is_all());
        assert!(PageRanges::parse(Some("  ")).unwrap().is_all());
    }

    #[test]
    fn rejects_zero_and_reversed() {
        assert!(PageRanges::parse(Some("0")).is_err());
        assert!(PageRanges::parse(Some("5-2")).is_err());
        assert!(PageRanges::parse(Some("abc")).is_err());
    }

    #[test]
    fn classifies_extensions() {
        assert_eq!(classify_name("a.PNG"), Kind::Image);
        assert_eq!(classify_name("b.pdf"), Kind::Pdf);
        assert_eq!(classify_name("c.DOCX"), Kind::Office);
        assert_eq!(classify_name("no-extension"), Kind::Pdf);
        assert!(is_url("https://example.com/a.pdf"));
    }

    #[test]
    fn stem_drops_extension() {
        let source = Source::Bytes {
            name: "report.pdf".into(),
            data: vec![1, 2, 3],
        };
        assert_eq!(source.stem(), "report");
        assert_eq!(source.kind(), Kind::Pdf);
    }

    #[test]
    fn makes_single_page_pdf() {
        let mut png = Vec::new();
        let image = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            8,
            12,
            image::Rgb([200, 30, 40]),
        ));
        image
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let pdf = image_to_pdf(&png, false).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
    }

    #[test]
    fn splits_long_image_into_bands() {
        // 宽 100 高 900：目标页高约 141，超过 1.5 倍，应切成多页。
        let rgb = vec![255u8; 100 * 900 * 3];
        let bands = plan_bands(&rgb, 100, 900);
        assert!(bands.len() > 1);
        assert_eq!(bands.first().unwrap().0, 0);
        assert_eq!(bands.last().unwrap().1, 900);
        for pair in bands.windows(2) {
            assert_eq!(pair[0].1, pair[1].0, "分页必须首尾相接");
        }
    }

    #[test]
    fn short_image_stays_single_page() {
        let rgb = vec![255u8; 100 * 100 * 3];
        assert_eq!(plan_bands(&rgb, 100, 100), vec![(0, 100)]);
    }
}
