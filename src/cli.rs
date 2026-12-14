//! CLI 定义（clap）。

use crate::engine::Profile;
use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "suizhi-rapiddoc-ocr",
    version,
    about = "图片/PDF/Office 文档解析，输出 Markdown 与 MinerU 兼容 JSON（RapidDoc 引擎）",
    after_help = "示例:\n  suizhi-rapiddoc-ocr parse scan.pdf -o out\n  suizhi-rapiddoc-ocr parse page.png --profile accurate --json-report\n  suizhi-rapiddoc-ocr runtime install\n  suizhi-rapiddoc-ocr doctor"
)]
pub struct Cli {
    /// 显示模型加载与推理进度
    #[arg(short, long, global = true)]
    pub verbose: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// 解析文档：图片、PDF、Office（docx/xlsx/pptx）
    Parse(Box<ParseArgs>),
    /// 原生运行库（ORT / PDFium / GEOS）状态与安装
    Runtime(RuntimeArgs),
    /// ONNX 模型清单、校验与预下载
    Models(ModelsArgs),
    /// 环境自检：运行库、模型目录、档位模型齐备情况
    Doctor(DoctorArgs),
}

#[derive(Args)]
pub struct ParseArgs {
    /// 输入文件（图片/PDF/Office），可用 `-` 从 stdin 读，可多个
    #[arg(required = true, value_name = "INPUT", num_args = 1..)]
    pub inputs: Vec<String>,

    /// 输出目录；不给则 Markdown 打到 stdout
    #[arg(short, long, value_name = "DIR")]
    pub output: Option<PathBuf>,

    /// 输出格式: md / middle / content_list / all
    #[arg(long, default_value = "all", value_name = "FMT")]
    pub format: String,

    /// 模型档位
    #[arg(long, value_enum, default_value = "balanced", value_name = "PROFILE")]
    pub profile: Profile,

    /// 解析方式: auto（自动判别电子版/扫描版）/ txt / ocr
    #[arg(long, default_value = "auto", value_name = "MODE")]
    pub mode: String,

    /// PDF 页码范围，如 1-3,5（1-based，默认全部）
    #[arg(long, value_name = "RANGES")]
    pub pages: Option<String>,

    /// 识别语种: ch / en
    #[arg(long, default_value = "ch", value_name = "LANG")]
    pub lang: String,

    /// 关闭公式识别
    #[arg(long = "no-formula")]
    pub no_formula: bool,

    /// 关闭表格识别
    #[arg(long = "no-table")]
    pub no_table: bool,

    /// 推理设备: cpu / dml（Windows DirectML）/ auto
    #[arg(long, default_value = "cpu", value_name = "DEVICE")]
    pub device: String,

    /// 电子版 PDF 走原生规则版面: off / rule
    #[arg(long, default_value = "off", value_name = "MODE")]
    pub docvortex: String,

    /// 输出图片目录名（写入 Markdown 与 content_list 的引用路径）
    #[arg(long = "image-dir", default_value = "images", value_name = "NAME")]
    pub image_dir: String,

    /// 覆盖版面模型，如 pp_doclayoutv3
    #[arg(long = "layout-model", value_name = "ID")]
    pub layout_model: Option<String>,

    /// 覆盖公式模型，如 pp_formulanet_plus_l
    #[arg(long = "formula-model", value_name = "ID")]
    pub formula_model: Option<String>,

    /// 覆盖表格模型，如 lynxtsr / slanet_plus / unet_slanet_plus
    #[arg(long = "table-model", value_name = "ID")]
    pub table_model: Option<String>,

    /// 超长图片沿空白行切页后解析
    #[arg(long = "split-long-image")]
    pub split_long_image: bool,

    /// 额外输出 <stem>.meta.json（参数快照、耗时、诊断）
    #[arg(long)]
    pub meta: bool,

    /// stdout 输出机器可读汇总（供宿主进程解析）
    #[arg(long = "json-report")]
    pub json_report: bool,

    /// 产物打成单个 JSON（含 base64 图片）走 stdout，不落盘
    #[arg(long = "base64-out")]
    pub base64_out: bool,

    /// stdin 输入的虚拟文件名，决定格式判定与产物命名
    #[arg(long = "stdin-name", default_value = "stdin", value_name = "NAME")]
    pub stdin_name: String,

    /// 多输入并发数
    #[arg(short = 'j', long, default_value_t = 1, value_name = "N")]
    pub jobs: usize,
}

#[derive(Args)]
pub struct RuntimeArgs {
    #[command(subcommand)]
    pub action: RuntimeAction,
}

#[derive(Subcommand)]
pub enum RuntimeAction {
    /// 打印 ORT / PDFium / GEOS 的实际命中路径
    Status,
    /// 下载并安装原生运行库到 <exe>/runtime/
    Install(InstallArgs),
}

#[derive(Args)]
pub struct InstallArgs {
    /// 从本地 ZIP 或已解压目录安装，不联网
    #[arg(long, value_name = "PATH")]
    pub from: Option<PathBuf>,

    /// 覆盖下载镜像前缀，如 https://ghfast.top；传 official 表示直连 GitHub
    #[arg(long, value_name = "URL")]
    pub mirror: Option<String>,

    /// 已存在也重新安装
    #[arg(long)]
    pub force: bool,
}

#[derive(Args)]
pub struct ModelsArgs {
    #[command(subcommand)]
    pub action: ModelsAction,
}

#[derive(Subcommand)]
pub enum ModelsAction {
    /// 打印模型清单（ID / 文件名 / 下载地址）
    List,
    /// 校验本地模型是否齐备
    Check(CheckArgs),
    /// 预下载指定档位所需模型（走 SDK 的流式下载与校验）
    Fetch(FetchArgs),
}

#[derive(Args)]
pub struct CheckArgs {
    /// 同时校验 SHA-256（慢，需读取整文件）
    #[arg(long)]
    pub verify: bool,
}

#[derive(Args)]
pub struct FetchArgs {
    /// 档位
    #[arg(long, value_enum, default_value = "balanced", value_name = "PROFILE")]
    pub profile: Profile,

    /// 识别语种，影响 OCR 字典选择
    #[arg(long, default_value = "ch")]
    pub lang: String,
}

#[derive(Args)]
pub struct DoctorArgs {
    /// 检查该档位的模型齐备情况
    #[arg(long, value_enum, default_value = "balanced", value_name = "PROFILE")]
    pub profile: Profile,
}
