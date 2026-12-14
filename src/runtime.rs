//! 原生运行库：ORT / PDFium / GEOS 的定位、下载、校验与安装。
//!
//! 这些库不从 crates.io 来，而是 RapidDoc 官方发布的多平台 ZIP。
//! 构建期 `bundled-runtime` 会把它们下到 `OUT_DIR`（构建机绝对路径），
//! 分发到别的机器必须把内容拷到 `<exe>/runtime/`，本模块负责这件事。

use crate::engine::{exe_dir, runtime_dir};
use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const NATIVE_VERSION: &str = "0.1.2";
const USER_AGENT: &str = "suizhi-rapiddoc-ocr";
const RELEASE_BASE: &str = "https://github.com/RapidAI/RapidDoc/releases/download";

/// 官方发布包的 SHA-256（来源：RapidDoc `rust/rapiddoc/build/native.sha256`）。
const CHECKSUMS: &[(&str, &str)] = &[
    (
        "windows-x86_64",
        "9f7d0fc1b2677b4916848a5eb58af1ea6274925d4cacc82b25b19e4f5a97a348",
    ),
    (
        "windows-aarch64",
        "044b84f87a6323406a0b0a9ed5bf86ba8895ec2ab207e65418348b2ccef4e027",
    ),
    (
        "linux-x86_64",
        "35209208e9465c3c3933c8cc431f77d062355187b293bdf75245d66ec0a38e99",
    ),
    (
        "linux-aarch64",
        "a7bcc72d73d426c9038fcefe298c9cf6b8967b38b58f0c01f65136d72f081a58",
    ),
    (
        "macos-x86_64",
        "6a407e28f5c9857bb8921e351f614e7ce5b50553e7ba9bc266897752ca5164df",
    ),
    (
        "macos-aarch64",
        "ae62d24a5216be20a9f0d50fb64a09345c2f318484e495f02239b8a3fdb7c289",
    ),
];

/// GitHub 直连在部分网络下不可用，按顺序尝试加速前缀。
const MIRRORS: &[&str] = &["https://ghfast.top/", "https://hk.gh-proxy.com/", ""];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibKind {
    Ort,
    Pdfium,
    Geos,
}

impl LibKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Ort => "ONNX Runtime",
            Self::Pdfium => "PDFium",
            Self::Geos => "GEOS",
        }
    }
}

const KINDS: &[LibKind] = &[LibKind::Ort, LibKind::Pdfium, LibKind::Geos];

pub fn platform() -> Option<&'static str> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("windows-x86_64")
    } else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
        Some("windows-aarch64")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux-x86_64")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some("linux-aarch64")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("macos-x86_64")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("macos-aarch64")
    } else {
        None
    }
}

fn sha256_for(platform: &str) -> Option<&'static str> {
    CHECKSUMS
        .iter()
        .find(|(name, _)| *name == platform)
        .map(|(_, hash)| *hash)
}

pub fn archive_name(platform: &str) -> String {
    format!("rapiddoc-native-{NATIVE_VERSION}-{platform}.zip")
}

/// 与 SDK 的匹配规则保持一致，避免"我们找得到、SDK 找不到"。
fn matches(kind: LibKind, name: &str) -> bool {
    if cfg!(windows) {
        match kind {
            LibKind::Ort => name == "onnxruntime.dll",
            LibKind::Pdfium => name == "rapiddoc_pdfium.dll",
            LibKind::Geos => name.starts_with("geos_c") && name.ends_with(".dll"),
        }
    } else if cfg!(target_os = "macos") {
        match kind {
            LibKind::Ort => name.starts_with("libonnxruntime.") && name.ends_with(".dylib"),
            LibKind::Pdfium => name == "librapiddoc_pdfium.dylib",
            LibKind::Geos => name.starts_with("libgeos_c") && name.ends_with(".dylib"),
        }
    } else {
        match kind {
            LibKind::Ort => name == "libonnxruntime.so" || name.starts_with("libonnxruntime.so."),
            LibKind::Pdfium => name == "librapiddoc_pdfium.so",
            LibKind::Geos => name.starts_with("libgeos_c") && name.contains(".so"),
        }
    }
}

/// 在运行库目录、exe 目录及其常见子目录里查找指定库。
pub fn find_library(kind: LibKind) -> Option<PathBuf> {
    let mut roots = Vec::new();
    for base in [runtime_dir(), exe_dir()] {
        // 与 SDK 的搜索顺序保持一致：官方包里 ORT 放在 PrivateCRT 子目录，
        // PDFium 在顶层，GEOS 在 geos/。
        for suffix in [
            "RapidDoc.Runtime.PrivateCRT",
            "runtime/RapidDoc.Runtime.PrivateCRT",
            "",
            "runtime",
            "capi",
            "geos",
            "onnx_ops",
            "runtime/geos",
            "runtime/onnx_ops",
            "lib",
            "onnxruntime/capi",
            "runtime/onnxruntime/capi",
        ] {
            let path = base.join(suffix);
            if path.is_dir() && !roots.contains(&path) {
                roots.push(path);
            }
        }
    }
    for root in roots {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&root)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_file())
            .collect();
        files.sort();
        for path in files {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if matches(kind, &name) {
                return Some(path);
            }
        }
    }
    None
}

pub fn missing() -> Vec<LibKind> {
    KINDS
        .iter()
        .copied()
        .filter(|kind| find_library(*kind).is_none())
        .collect()
}

pub fn status() -> Result<()> {
    let dir = runtime_dir();
    println!("运行库目录: {}", dir.display());
    if !dir.is_dir() {
        println!("  （目录不存在，运行 `suizhi-rapiddoc-ocr runtime install` 安装）");
    }
    for kind in KINDS {
        match find_library(*kind) {
            Some(path) => println!("  [ok] {:<13} {}", kind.name(), path.display()),
            None => println!("  [--] {:<13} 未找到", kind.name()),
        }
    }
    Ok(())
}

/// 安装原生运行库到 `<exe>/runtime/`。
pub fn install(from: Option<&Path>, mirror: Option<&str>, force: bool) -> Result<()> {
    let dest = runtime_dir();
    if !force && missing().is_empty() {
        println!("运行库已就绪: {}", dest.display());
        return Ok(());
    }
    if let Some(source) = from {
        if source.is_dir() {
            std::fs::create_dir_all(&dest)?;
            copy_tree(source, &dest)?;
            return report(&dest);
        }
    }
    let platform =
        platform().context("当前平台没有官方原生包（仅 Windows/Linux/macOS 的 x64 与 ARM64）")?;
    let expected = sha256_for(platform).context("缺少该平台的原生包校验值")?;
    let bytes = match from {
        Some(path) => {
            std::fs::read(path).with_context(|| format!("读取失败: {}", path.display()))?
        }
        None => download(platform, mirror)?,
    };
    let actual = sha256_bytes(&bytes);
    if !actual.eq_ignore_ascii_case(expected) {
        bail!("原生包 SHA-256 不匹配（期望 {expected}，实际 {actual}）");
    }
    println!("校验通过，解压到 {}", dest.display());
    extract(&bytes, &dest)?;
    report(&dest)
}

fn report(dest: &Path) -> Result<()> {
    let lacking = missing();
    if lacking.is_empty() {
        println!("运行库就绪: {}", dest.display());
        Ok(())
    } else {
        let names: Vec<&str> = lacking.iter().map(|kind| kind.name()).collect();
        bail!(
            "安装后在 {} 仍未找到: {}",
            dest.display(),
            names.join(" / ")
        )
    }
}

fn download(platform: &str, mirror: Option<&str>) -> Result<Vec<u8>> {
    let file = archive_name(platform);
    let url = format!("{RELEASE_BASE}/sdk-v{NATIVE_VERSION}/{file}");
    let prefixes: Vec<String> = match mirror {
        Some(value) if value.contains("://") && value.ends_with(".zip") => return fetch(value),
        // `--mirror official`：跳过镜像直连 GitHub，CI 等境外网络下更快也更稳。
        Some(value)
            if value.eq_ignore_ascii_case("official") || value.eq_ignore_ascii_case("github") =>
        {
            vec![String::new()]
        }
        Some(value) => vec![if value.ends_with('/') {
            value.to_string()
        } else {
            format!("{value}/")
        }],
        None => MIRRORS.iter().map(|item| item.to_string()).collect(),
    };
    let mut errors = Vec::new();
    for prefix in prefixes {
        let candidate = format!("{prefix}{url}");
        for attempt in 1..=2 {
            eprintln!("下载 {candidate}（第 {attempt} 次）");
            match fetch(&candidate) {
                Ok(bytes) => return Ok(bytes),
                Err(error) => errors.push(format!("{candidate}: {error:#}")),
            }
        }
    }
    bail!(
        "下载原生包失败，可手工下载后用 `runtime install --from <zip>` 安装：\n{}",
        errors.join("\n")
    )
}

fn fetch(url: &str) -> Result<Vec<u8>> {
    let mut response = ureq::get(url)
        .header("User-Agent", USER_AGENT)
        .config()
        // 原生包上百 MB，禁用全局超时，避免慢网直接失败。
        .timeout_global(None)
        .build()
        .call()
        .with_context(|| format!("请求失败: {url}"))?;
    let status = response.status();
    if !status.is_success() {
        bail!("HTTP {}", status.as_u16());
    }
    let total = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    let mut reader = response.body_mut().as_reader();
    let mut out = Vec::with_capacity(total.unwrap_or(64 * 1024 * 1024) as usize);
    let mut buffer = vec![0u8; 256 * 1024];
    let mut last_report = 0u64;
    loop {
        let read = reader.read(&mut buffer).context("读取响应失败")?;
        if read == 0 {
            break;
        }
        out.extend_from_slice(&buffer[..read]);
        let done = out.len() as u64;
        if done - last_report >= 8 * 1024 * 1024 {
            last_report = done;
            match total {
                Some(total) if total > 0 => {
                    eprint!(
                        "\r  {:.1} MB / {:.1} MB",
                        done as f64 / 1e6,
                        total as f64 / 1e6
                    )
                }
                _ => eprint!("\r  {:.1} MB", done as f64 / 1e6),
            }
        }
    }
    eprintln!();
    Ok(out)
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

fn extract(bytes: &[u8], dest: &Path) -> Result<()> {
    let staging = dest.with_file_name(".runtime-staging");
    if staging.exists() {
        std::fs::remove_dir_all(&staging)?;
    }
    std::fs::create_dir_all(&staging)?;
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).context("原生包不是合法 ZIP")?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let Some(relative) = entry.enclosed_name() else {
            continue;
        };
        let target = staging.join(&relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = File::create(&target)?;
        std::io::copy(&mut entry, &mut file)?;
    }
    // 官方包可能带一层版本目录，剥掉后统一铺平到 runtime/。
    let root = single_root(&staging).unwrap_or_else(|| staging.clone());
    let licenses = root.join("licenses");
    let source = if root.join("runtime").is_dir() {
        root.join("runtime")
    } else {
        root.clone()
    };
    std::fs::create_dir_all(dest)?;
    copy_tree(&source, dest)?;
    if licenses.is_dir() {
        copy_tree(&licenses, &dest.join("licenses"))?;
    }
    let _ = std::fs::remove_dir_all(&staging);
    Ok(())
}

fn single_root(dir: &Path) -> Option<PathBuf> {
    let mut children = std::fs::read_dir(dir).ok()?.flatten();
    let first = children.next()?;
    if children.next().is_some() {
        return None;
    }
    if first.path().is_dir() {
        Some(first.path())
    } else {
        None
    }
}

fn copy_tree(source: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(source)?.flatten() {
        let path = entry.path();
        let target = dest.join(entry.file_name());
        if path.is_dir() {
            copy_tree(&path, &target)?;
        } else {
            std::fs::copy(&path, &target)
                .with_context(|| format!("复制失败: {}", path.display()))?;
        }
    }
    Ok(())
}

/// 供 `doctor` 使用：把构建期随包目录也算进候选（开发机无需手工安装）。
pub fn suggest_install_hint() -> String {
    "suizhi-rapiddoc-ocr runtime install".to_string()
}
