//! 解析引擎封装：档位 → RapidDoc 配置、资源定位、解析参数。
//!
//! 只做"把 CLI 参数翻成 SDK 结构"这一件事，不实现任何解析算法。

use anyhow::{Context, Result};
use clap::ValueEnum;
use rapiddoc::{ParseOptions, RapidDoc, RapidDocConfig, RuntimeResources};
use serde_json::json;
use std::path::{Path, PathBuf};

/// 可执行文件所在目录；定位模型与运行库的基准。
pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn env_path(keys: &[&str]) -> Option<PathBuf> {
    keys.iter().find_map(|key| {
        std::env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    })
}

/// ONNX 模型目录：`SUIZHI_RAPIDDOC_MODEL_DIR` → `RAPID_MODELS_DIR` → exe 同级 `model/`。
pub fn model_dir() -> PathBuf {
    env_path(&[
        "SUIZHI_RAPIDDOC_MODEL_DIR",
        "RAPID_MODELS_DIR",
        "RAPIDDOC_MODEL_DIR",
    ])
    .unwrap_or_else(|| exe_dir().join("model"))
}

/// 原生运行库目录（ORT / PDFium / GEOS）：`SUIZHI_RAPIDDOC_RUNTIME_DIR` → exe 同级 `runtime/`。
pub fn runtime_dir() -> PathBuf {
    env_path(&[
        "SUIZHI_RAPIDDOC_RUNTIME_DIR",
        "RAPIDDOC_RUNTIME_DIR",
    ])
    .unwrap_or_else(|| exe_dir().join("runtime"))
}

/// 把默认目录写进 SDK 认的标准变量，等价于"整个目录跟着 exe 走"。
///
/// 必须在创建任何线程之前调用（SDK 会在首次解析时读取）。
pub fn export_env() -> Result<()> {
    let model = model_dir();
    std::fs::create_dir_all(&model)
        .with_context(|| format!("创建模型目录失败: {}", model.display()))?;
    // SAFETY: 仅在 main 起始、线程创建之前设置进程级环境变量。
    if env_path(&["RAPID_MODELS_DIR", "RAPIDDOC_MODEL_DIR"]).is_none() {
        std::env::set_var("RAPID_MODELS_DIR", &model);
    }
    if std::env::var_os("SUIZHI_RAPIDDOC_RUNTIME_DIR").is_none() {
        let runtime = runtime_dir();
        if runtime.is_dir() {
            std::env::set_var("RAPIDDOC_RUNTIME_DIR", runtime);
        }
    }
    Ok(())
}

/// 模型档位。OCR 在 RapidDoc 只有 v6 small 一档，差异只体现在版面/公式/表格。
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Profile {
    /// PP-FormulaNet-S + SLANet+，启动快、模型小
    Fast,
    /// PP-FormulaNet-M + LynxTSR，RapidDoc 默认组合
    Balanced,
    /// PP-FormulaNet-L + LynxTSR，复杂公式优先
    Accurate,
}

impl Profile {
    pub fn layout(self) -> &'static str {
        "pp_doclayoutv4"
    }

    pub fn formula(self) -> &'static str {
        match self {
            Self::Fast => "pp_formulanet_plus_s",
            Self::Balanced => "pp_formulanet_plus_m",
            Self::Accurate => "pp_formulanet_plus_l",
        }
    }

    pub fn table(self) -> &'static str {
        match self {
            Self::Fast => "slanet_plus",
            Self::Balanced | Self::Accurate => "lynxtsr",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fast => "快速",
            Self::Balanced => "均衡",
            Self::Accurate => "精度",
        }
    }
}

/// 一次解析所需的全部引擎设置。
#[derive(Clone, Debug)]
pub struct Settings {
    pub profile: Profile,
    pub device: String,
    pub mode: String,
    pub lang: String,
    pub formula: bool,
    pub table: bool,
    pub docvortex_rule: bool,
    pub layout_model: Option<String>,
    pub formula_model: Option<String>,
    pub table_model: Option<String>,
    pub image_dir: String,
}

impl Settings {
    pub fn layout_model(&self) -> String {
        self.layout_model
            .clone()
            .unwrap_or_else(|| self.profile.layout().to_string())
    }

    pub fn formula_model(&self) -> String {
        self.formula_model
            .clone()
            .unwrap_or_else(|| self.profile.formula().to_string())
    }

    pub fn table_model(&self) -> String {
        self.table_model
            .clone()
            .unwrap_or_else(|| self.profile.table().to_string())
    }

    fn config(&self) -> RapidDocConfig {
        let mut config = RapidDocConfig::default();
        config.layout_config["model_type"] = json!(self.layout_model());
        if self.docvortex_rule {
            config.layout_config["docvortex_mode"] = json!("rule");
        }
        config.formula_config["model_type"] = json!(self.formula_model());
        config.table_config["model_type"] = json!(self.table_model());
        config.formula_enable = self.formula;
        config.table_enable = self.table;
        config.lang.clone_from(&self.lang);
        config.parse_method.clone_from(&self.mode);
        config.device.clone_from(&self.device);
        config.make_md_mode = "mm_markdown".into();
        config
    }

    fn resources(&self) -> RuntimeResources {
        let mut resources = RuntimeResources {
            model_directory: Some(model_dir()),
            // SUIZHI_RAPIDDOC_NO_DOWNLOAD=1 时完全不联网，只认本地已有模型。
            allow_download: std::env::var_os("SUIZHI_RAPIDDOC_NO_DOWNLOAD").is_none(),
            ..Default::default()
        };
        let runtime = runtime_dir();
        if runtime.is_dir() {
            resources.bundle_dirs.insert(0, runtime);
        }
        resources
    }

    /// 构建引擎。配置非法（模型名写错、设备不支持）会在首次解析或 warmup 时报错。
    pub fn build(&self) -> RapidDoc {
        RapidDoc::new(self.config(), self.resources())
    }

    /// 解析参数；页码范围用 SDK 的 0-based、右开区间。
    pub fn options(&self, start_page: usize, end_page: Option<usize>) -> ParseOptions {
        ParseOptions {
            start_page,
            end_page,
            parse_method: Some(self.mode.clone()),
            formula_enable: Some(self.formula),
            table_enable: Some(self.table),
            lang: Some(self.lang.clone()),
            image_dir_name: Some(self.image_dir.clone()),
            ..Default::default()
        }
    }

    /// 只用于打印"当前会加载哪些模型"。
    pub fn describe(&self) -> String {
        format!(
            "档位 {} | 版面 {} | 公式 {}{} | 表格 {}{} | 设备 {} | 模式 {} | 语种 {}",
            self.profile.label(),
            self.layout_model(),
            self.formula_model(),
            if self.formula { "" } else { "(关闭)" },
            self.table_model(),
            if self.table { "" } else { "(关闭)" },
            self.device,
            if self.docvortex_rule {
                format!("{}+docvortex", self.mode)
            } else {
                self.mode.clone()
            },
            self.lang
        )
    }
}
