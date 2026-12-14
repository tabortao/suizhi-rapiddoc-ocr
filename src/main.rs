//! suizhi-rapiddoc-ocr：图片 / PDF / Office → Markdown + MinerU 兼容 JSON。

mod cli;
mod doctor;
mod engine;
mod input;
mod models;
mod output;
mod runtime;

use anyhow::{bail, Context, Result};
use clap::Parser;
use cli::{
    CheckArgs, Cli, Command, DoctorArgs, FetchArgs, InstallArgs, ModelsAction, ModelsArgs,
    ParseArgs, RuntimeAction, RuntimeArgs,
};
use engine::Settings;
use input::{PageRanges, Source};
use output::{Format, Product};
use rapiddoc::RapidDoc;
use serde_json::{json, Value};
use std::io::Read;
use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let cli = Cli::parse();
    if let Err(error) = run(&cli) {
        eprintln!(
            "{}",
            json!({
                "code": "failed",
                "message": format!("{error:#}"),
            })
        );
        std::process::exit(2);
    }
}

fn run(cli: &Cli) -> Result<()> {
    engine::export_env()?;
    match &cli.command {
        Command::Parse(args) => run_parse(args.as_ref(), cli.verbose),
        Command::Runtime(RuntimeArgs { action }) => match action {
            RuntimeAction::Status => runtime::status(),
            RuntimeAction::Install(options) => install_runtime(options),
        },
        Command::Models(ModelsArgs { action }) => match action {
            ModelsAction::List => models::list(),
            ModelsAction::Check(CheckArgs { verify }) => models::check(*verify),
            ModelsAction::Fetch(FetchArgs { profile, lang }) => models::fetch(*profile, lang),
        },
        Command::Doctor(DoctorArgs { profile }) => doctor::run(*profile),
    }
}

fn install_runtime(options: &InstallArgs) -> Result<()> {
    runtime::install(
        options.from.as_deref(),
        options.mirror.as_deref(),
        options.force,
    )
}

fn run_parse(args: &ParseArgs, verbose: bool) -> Result<()> {
    let format = Format::parse(&args.format)?;
    let ranges = PageRanges::parse(args.pages.as_deref())?;
    if !matches!(args.mode.as_str(), "auto" | "txt" | "ocr") {
        bail!("--mode 只能是 auto / txt / ocr");
    }
    let docvortex_rule = match args.docvortex.as_str() {
        "off" => false,
        "rule" => true,
        other => bail!("--docvortex 只能是 off / rule，收到 {other}"),
    };
    if args.jobs == 0 {
        bail!("--jobs 至少为 1");
    }
    if args
        .inputs
        .iter()
        .filter(|item| item.as_str() == "-")
        .count()
        > 1
    {
        bail!("stdin 输入（-）只能出现一次");
    }

    let settings = Settings {
        profile: args.profile,
        device: args.device.clone(),
        mode: args.mode.clone(),
        lang: args.lang.clone(),
        formula: !args.no_formula,
        table: !args.no_table,
        docvortex_rule,
        layout_model: args.layout_model.clone(),
        formula_model: args.formula_model.clone(),
        table_model: args.table_model.clone(),
        image_dir: args.image_dir.clone(),
    };
    if verbose {
        eprintln!("{}", settings.describe());
        eprintln!("模型目录: {}", engine::model_dir().display());
        eprintln!("运行库:   {}", engine::runtime_dir().display());
    }

    let sources = collect_sources(args)?;
    let engine = settings.build();

    let started = Instant::now();
    let outcomes: Vec<Result<Product>> = if args.jobs > 1 && sources.len() > 1 {
        process_parallel(&engine, &settings, &sources, &ranges, args, verbose)
    } else {
        sources
            .iter()
            .map(|source| process(&engine, &settings, source, &ranges, args, verbose))
            .collect()
    };

    let mut products = Vec::new();
    let mut failures = Vec::new();
    for (source, outcome) in sources.iter().zip(outcomes) {
        match outcome {
            Ok(product) => products.push(product),
            Err(error) => failures.push((source.name(), format!("{error:#}"))),
        }
    }
    if !failures.is_empty() {
        for (name, error) in &failures {
            eprintln!("[失败] {name}: {error}");
        }
        if products.is_empty() {
            bail!("全部输入解析失败");
        }
    }
    if products.is_empty() {
        bail!("没有产出任何结果");
    }

    let total_ms = started.elapsed().as_millis();
    emit(&products, args, format, total_ms, verbose)?;
    if !failures.is_empty() {
        std::process::exit(2);
    }
    Ok(())
}

fn collect_sources(args: &ParseArgs) -> Result<Vec<Source>> {
    let mut sources = Vec::with_capacity(args.inputs.len());
    for item in &args.inputs {
        if item.as_str() == "-" {
            let mut buffer = Vec::new();
            std::io::stdin()
                .read_to_end(&mut buffer)
                .context("读取 stdin 失败")?;
            if buffer.is_empty() {
                bail!("stdin 没有内容");
            }
            sources.push(Source::Bytes {
                name: args.stdin_name.clone(),
                data: buffer,
            });
        } else {
            sources.push(Source::Path(PathBuf::from(item)));
        }
    }
    Ok(sources)
}

fn process_parallel(
    engine: &RapidDoc,
    settings: &Settings,
    sources: &[Source],
    ranges: &PageRanges,
    args: &ParseArgs,
    verbose: bool,
) -> Vec<Result<Product>> {
    let mut outcomes: Vec<Option<Result<Product>>> = (0..sources.len()).map(|_| None).collect();
    std::thread::scope(|scope| {
        let handles: Vec<_> = sources
            .iter()
            .enumerate()
            .map(|(index, source)| {
                scope.spawn(move || {
                    (
                        index,
                        process(engine, settings, source, ranges, args, verbose),
                    )
                })
            })
            .collect();
        for handle in handles {
            if let Ok((index, outcome)) = handle.join() {
                outcomes[index] = Some(outcome);
            }
        }
    });
    outcomes
        .into_iter()
        .map(|item| item.unwrap_or_else(|| bail!("工作线程异常退出")))
        .collect()
}

fn process(
    engine: &RapidDoc,
    settings: &Settings,
    source: &Source,
    ranges: &PageRanges,
    args: &ParseArgs,
    verbose: bool,
) -> Result<Product> {
    let kind = source.kind();
    let stem = source.stem();
    let started = Instant::now();
    if verbose {
        eprintln!("== {} ({}) ==", source.name(), kind.label());
    }

    match kind {
        input::Kind::Image => {
            let bytes = source
                .read()?
                .context("远程图片请先下载到本地，或直接改用 PDF")?;
            if !ranges.is_all() {
                eprintln!("[提示] 图片输入不支持 --pages，已忽略");
            }
            let pdf = input::image_to_pdf(&bytes, args.split_long_image)
                .with_context(|| format!("图片转 PDF 失败: {}", source.name()))?;
            let options = settings.options(0, None);
            let document = parse_bytes(engine, &pdf, &options, verbose, &source.name())?;
            Product::from_document(document, stem, started.elapsed().as_millis())
        }
        input::Kind::Pdf | input::Kind::Office => match source {
            Source::Path(path) if input::is_url(&path.to_string_lossy()) => {
                if !ranges.is_all() {
                    eprintln!("[提示] URL 输入不支持 --pages，已忽略");
                }
                let options = settings.options(0, None);
                let document = engine
                    .parse(path, &options)
                    .map_err(|error| anyhow::anyhow!("{error}"))
                    .with_context(|| format!("解析失败: {}", path.display()))?;
                Product::from_document(document, stem, started.elapsed().as_millis())
            }
            _ if !ranges.is_all() && kind == input::Kind::Pdf => {
                let bytes = source.read()?.context("输入不可读")?;
                let mut parts = Vec::new();
                for &(start, end) in ranges.segments() {
                    let end_page = if end == usize::MAX { None } else { Some(end) };
                    let options = settings.options(start, end_page);
                    let document = parse_bytes(engine, &bytes, &options, verbose, &source.name())?;
                    parts.push(Product::from_document(document, stem.clone(), 0)?);
                }
                if parts.is_empty() {
                    bail!("页码范围没有命中任何页");
                }
                let mut merged = Product::concat(parts);
                merged.stem = stem;
                merged.elapsed_ms = started.elapsed().as_millis();
                if verbose {
                    eprintln!("  页段合并完成，共 {} 页", merged.pages);
                }
                Ok(merged)
            }
            _ => {
                if kind == input::Kind::Office {
                    if settings.mode == "ocr" {
                        eprintln!("[提示] Office 走原生解析，--mode 不生效");
                    }
                    if !ranges.is_all() {
                        eprintln!("[提示] Office 输入不支持 --pages，已忽略");
                    }
                }
                let bytes = source.read()?.context("输入不可读")?;
                let options = settings.options(0, None);
                let document = parse_bytes(engine, &bytes, &options, verbose, &source.name())?;
                Product::from_document(document, stem, started.elapsed().as_millis())
            }
        },
    }
}

fn parse_bytes(
    engine: &RapidDoc,
    data: &[u8],
    options: &rapiddoc::ParseOptions,
    verbose: bool,
    name: &str,
) -> Result<rapiddoc::RapidDocDocument> {
    // 进度事件的类型没有对外导出，闭包必须直接写在调用处，靠期望类型推断参数与返回类型。
    engine
        .parse_bytes(data, options, &mut |event| {
            if verbose {
                match (event.completed, event.total) {
                    (Some(done), Some(total)) => {
                        eprint!("\r  [{}] {done}/{total}", event.stage);
                        if done >= total {
                            eprintln!();
                        }
                    }
                    _ => match &event.detail {
                        Some(detail) => eprintln!("  [{}] {detail}", event.stage),
                        None => eprintln!("  [{}]", event.stage),
                    },
                }
            }
            Ok(())
        })
        .map_err(|error| anyhow::anyhow!("{error}"))
        .with_context(|| format!("解析失败: {name}"))
}

fn emit(
    products: &[Product],
    args: &ParseArgs,
    format: Format,
    total_ms: u128,
    verbose: bool,
) -> Result<()> {
    if args.base64_out {
        let payload: Vec<Value> = products.iter().map(|item| item.to_json(true)).collect();
        let body = if payload.len() == 1 {
            payload.into_iter().next().unwrap()
        } else {
            json!({ "ok": true, "elapsed_ms": total_ms, "results": payload })
        };
        println!("{}", serde_json::to_string(&body)?);
        return Ok(());
    }

    let Some(dir) = &args.output else {
        if args.json_report {
            let payload: Vec<Value> = products.iter().map(|item| item.to_json(false)).collect();
            println!(
                "{}",
                serde_json::to_string(&json!({
                    "ok": true,
                    "elapsed_ms": total_ms,
                    "results": payload,
                }))?
            );
            eprintln!("[提示] 未指定 -o，产物未落盘；图片资源已跳过");
            return Ok(());
        }
        if products.len() > 1 {
            bail!("多个输入时请用 -o 指定输出目录，或改用 --json-report / --base64-out");
        }
        print!("{}", products[0].markdown);
        if !products[0].markdown.ends_with('\n') {
            println!();
        }
        if !products[0].images.is_empty() {
            eprintln!(
                "[提示] 有 {} 张图片未落盘；加 -o 输出目录可一并保存",
                products[0].images.len()
            );
        }
        return Ok(());
    };

    let mut records = Vec::new();
    for product in products {
        let files = product.write(dir, format, &args.image_dir, args.meta)?;
        if verbose {
            for path in &files {
                eprintln!("  写出 {}", path.display());
            }
        }
        let mut record = product.to_json(false);
        record["outputs"] = json!(files
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>());
        records.push(record);
    }

    if args.json_report {
        println!(
            "{}",
            serde_json::to_string(&json!({
                "ok": true,
                "elapsed_ms": total_ms,
                "output_dir": dir.display().to_string(),
                "results": records,
            }))?
        );
    } else {
        for record in &records {
            let stem = record["stem"].as_str().unwrap_or("?");
            let pages = record["pages"].as_u64().unwrap_or(0);
            let source = record["source_pages"].as_u64().unwrap_or(pages);
            let images = record["image_count"].as_u64().unwrap_or(0);
            let ms = record["elapsed_ms"].as_u64().unwrap_or(0);
            let scope = if source > pages {
                format!("{pages}/{source} 页")
            } else {
                format!("{pages} 页")
            };
            println!(
                "{stem}: {scope}, {images} 张图, {ms} ms → {}",
                dir.display()
            );
        }
        println!("总耗时 {total_ms} ms");
    }
    Ok(())
}
