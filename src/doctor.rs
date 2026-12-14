//! 环境自检：目录、原生运行库、模型齐备性、设备提示。

use crate::engine::{exe_dir, model_dir, runtime_dir, Profile, Settings};
use crate::models;
use crate::runtime::{self, LibKind};
use anyhow::Result;

pub fn run(profile: Profile) -> Result<()> {
    let mut problems: Vec<String> = Vec::new();
    println!("suizhi-rapiddoc-ocr {}\n", env!("CARGO_PKG_VERSION"));

    println!("目录");
    println!("  可执行文件  {}", exe_dir().display());
    println!("  运行库      {}", runtime_dir().display());
    println!("  模型        {}", model_dir().display());
    let model_writable = model_dir().is_dir() || std::fs::create_dir_all(model_dir()).is_ok();
    if !model_writable {
        problems.push(format!("模型目录不可写: {}", model_dir().display()));
    }
    println!();

    println!("原生运行库");
    for kind in [LibKind::Ort, LibKind::Pdfium, LibKind::Geos] {
        match runtime::find_library(kind) {
            Some(path) => println!("  [ok] {:<13} {}", kind.name(), path.display()),
            None => {
                println!("  [--] {:<13} 未找到", kind.name());
                problems.push(format!("缺少 {}", kind.name()));
            }
        }
    }
    println!();

    println!("模型（档位 {}）", profile.label());
    let missing = models::missing_for(profile)?;
    if missing.is_empty() {
        println!("  [ok] 该档位所需模型齐备");
    } else {
        for (id, filename) in &missing {
            println!("  [--] {:<30} {}", id, filename);
        }
        problems.push(format!("缺少 {} 个模型", missing.len()));
    }
    println!();

    println!("设备");
    let settings = Settings {
        profile,
        device: "cpu".into(),
        mode: "auto".into(),
        lang: "ch".into(),
        formula: true,
        table: true,
        docvortex_rule: false,
        layout_model: None,
        formula_model: None,
        table_model: None,
        image_dir: "images".into(),
    };
    println!("  {}", settings.describe());
    if cfg!(windows) {
        println!("  提示: `--device dml` 可用 DirectML 走 GPU（首次会自校准，缓存 30 天）");
    }
    println!();

    if problems.is_empty() {
        println!("结论: 环境就绪");
        Ok(())
    } else {
        println!("结论: 有 {} 项待处理", problems.len());
        for item in &problems {
            println!("  - {item}");
        }
        println!("\n修复:");
        if problems.iter().any(|item| {
            item.starts_with("缺少 ONNX")
                || item.starts_with("缺少 PDFium")
                || item.starts_with("缺少 GEOS")
        }) {
            println!("  {}", runtime::suggest_install_hint());
        }
        if problems.iter().any(|item| item.contains("模型")) {
            println!(
                "  suizhi-rapiddoc-ocr models fetch --profile {}",
                profile_name(profile)
            );
        }
        Ok(())
    }
}

fn profile_name(profile: Profile) -> &'static str {
    match profile {
        Profile::Fast => "fast",
        Profile::Balanced => "balanced",
        Profile::Accurate => "accurate",
    }
}
