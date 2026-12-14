//! 模型：清单展示、本地齐备性校验、按档位预下载。

use crate::engine::{model_dir, Profile, Settings};
use anyhow::{Context, Result};
use rapiddoc_inference::model_store::{Catalog, Model, CATALOG_JSON};
use std::path::{Path, PathBuf};

/// 档位实际会加载的模型。RapidDoc 的 OCR 只有 v6 small 一档，
/// 版面/公式/表格按档位切换，其余（方向、印章、表格分类器、wired 表结构）固定。
pub fn required_ids(profile: Profile) -> Vec<&'static str> {
    let mut ids = vec![
        "pp_ocrv6_det_small",
        "pp_ocrv6_rec_small",
        "rapid_orientation",
        "pp_ocrv4_mobile_seal_det",
        "paddle_cls",
        "q_cls",
        "unet",
    ];
    ids.push(match profile.layout() {
        "pp_doclayoutv3" => "pp_doclayoutv3",
        "pp_doclayoutv2" => "pp_doclayoutv2",
        "pp_doclayout_plus_l" => "pp_doclayout_plus_l",
        _ => "pp_doclayoutv4",
    });
    ids.push(match profile.formula() {
        "pp_formulanet_plus_s" => "pp_formulanet_plus_s",
        "pp_formulanet_plus_l" => "pp_formulanet_plus_l",
        _ => "pp_formulanet_plus_m",
    });
    match profile.table() {
        "slanet_plus" => ids.push("slanet_plus"),
        "table_transformer" => ids.push("table_transformer_v1_1_all"),
        _ => {
            ids.push("lynxtsr_splitter");
            ids.push("lynxtsr_head");
        }
    }
    ids
}

/// 该档位缺哪些模型（id, 文件名），供 doctor 使用。
pub fn missing_for(profile: Profile) -> Result<Vec<(String, String)>> {
    let catalog = catalog()?;
    let dir = model_dir();
    let mut missing = Vec::new();
    for id in required_ids(profile) {
        let Some(model) = catalog.models.get(id) else {
            missing.push((id.to_string(), "清单中没有该模型".into()));
            continue;
        };
        if find_file(&dir, &model.filename).is_none() {
            missing.push((id.to_string(), model.filename.clone()));
        }
    }
    Ok(missing)
}

fn catalog() -> Result<Catalog> {
    Catalog::from_json(CATALOG_JSON).context("内置模型清单损坏")
}

pub fn list() -> Result<()> {
    let catalog = catalog()?;
    println!("模型目录: {}\n", model_dir().display());
    println!("角色默认映射:");
    for (role, id) in &catalog.defaults {
        println!("  {:<20} → {}", role, id);
    }
    println!("\n可用模型 ({} 个):", catalog.models.len());
    for (id, model) in &catalog.models {
        println!("  {:<30} {:<40} {}", id, model.filename, model.url);
    }
    println!(
        "\n提示: 解析时表格默认用 lynxtsr（SDK 行为），清单 defaults 里的 table 仅表示下载回退项。"
    );
    Ok(())
}

struct Found {
    id: String,
    filename: String,
    path: Option<PathBuf>,
    verified: Option<bool>,
}

pub fn check(verify: bool) -> Result<()> {
    let catalog = catalog()?;
    let dir = model_dir();
    println!("模型目录: {}", dir.display());
    if !dir.is_dir() {
        println!("  目录不存在，首次解析会自动创建并下载");
    }
    let mut found = Vec::new();
    for (id, model) in &catalog.models {
        found.push(locate(&dir, id, model, verify));
    }
    let missing: Vec<&Found> = found.iter().filter(|item| item.path.is_none()).collect();
    let broken: Vec<&Found> = found
        .iter()
        .filter(|item| item.verified == Some(false))
        .collect();
    for item in &found {
        let mark = match (&item.path, item.verified) {
            (None, _) => "缺失",
            (Some(_), Some(false)) => "校验失败",
            (Some(_), Some(true)) => "就绪",
            (Some(_), None) => "存在",
        };
        let path = item
            .path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "-".into());
        println!(
            "  {:<30} {:<38} {:<10} {}",
            item.id, item.filename, mark, path
        );
    }
    println!(
        "\n合计 {}，就绪 {}，缺失 {}，校验失败 {}",
        found.len(),
        found.len() - missing.len(),
        missing.len(),
        broken.len()
    );
    if !missing.is_empty() {
        println!("补齐缺失模型: suizhi-rapiddoc-ocr models fetch --profile balanced");
    }
    Ok(())
}

fn locate(dir: &Path, id: &str, model: &Model, verify: bool) -> Found {
    let path = find_file(dir, &model.filename);
    let verified = match (&path, verify) {
        (Some(path), true) => Some(
            rapiddoc_inference::model_store::digest(path)
                .map(|sha| sha.eq_ignore_ascii_case(&model.sha256))
                .unwrap_or(false),
        ),
        _ => None,
    };
    Found {
        id: id.to_string(),
        filename: model.filename.clone(),
        path,
        verified,
    }
}

/// 只允许在模型目录之内递归查找，避免跟着链接跑到源码树里。
fn find_file(dir: &Path, filename: &str) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    let mut pending = vec![dir.to_path_buf()];
    let mut found = Vec::new();
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(folder).ok()?.flatten() {
            let path = entry.path();
            let file_type = entry.file_type().ok()?;
            if file_type.is_dir() && !file_type.is_symlink() {
                pending.push(path);
            } else if file_type.is_file()
                && path.file_name().and_then(|name| name.to_str()) == Some(filename)
            {
                found.push(path);
            }
        }
    }
    found.sort();
    found.into_iter().next()
}

/// 用 SDK 的 warmup 走一遍：缺什么下什么，下载进度与校验都在 SDK 内完成。
pub fn fetch(profile: Profile, lang: &str) -> Result<()> {
    let settings = Settings {
        profile,
        device: "cpu".into(),
        mode: "auto".into(),
        lang: lang.to_string(),
        formula: true,
        table: true,
        docvortex_rule: false,
        layout_model: None,
        formula_model: None,
        table_model: None,
        image_dir: "images".into(),
    };
    let engine = settings.build();
    let options = settings.options(0, None);
    let roles = engine
        .warmup(&options)
        .map_err(|error| anyhow::anyhow!("{error}"))
        .context("模型准备失败（保持网络畅通，或设置 RAPID_MODELS_DIR 指向已有模型目录）")?;
    println!("已加载模型角色: {}", roles.join(", "));
    println!("模型目录: {}", model_dir().display());
    Ok(())
}
