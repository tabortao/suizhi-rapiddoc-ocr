# suizhi-rapiddoc-ocr 技术方案

> 版本 1.0 · 状态:**待确认** · 日期 2026-12-14
> 参考实现：[`D:\Code\Rust\oar-ocr-cli`](../../../../Rust/oar-ocr-cli)（工程结构、CLI 习惯、打包/脚本）
> 解析内核：[RapidDoc Rust SDK 0.1.2](docs/Reference/RapidDoc/rust/rapiddoc/README.md)（本地源码，path 依赖）

## 一、目标

一个 Windows 优先的 Rust 命令行工具 **`suizhi-rapiddoc-ocr`**，把 **图片 / PDF / Office 文档**（重点：扫描版）转成：

1. **Markdown**：无标题内联 LaTeX（`$...$` / `$$...$$`）、HTML 表格、`![](images/xx.jpg)` 图片引用；
2. **MinerU 兼容 JSON**：`*.middle.json`（MinerU middle.json 结构，`pdf_info → para_blocks`）+ `*.content_list.json`（MinerU content_list 扁平数组）；
3. **图片资源**：按版面裁切/抽取的图片落到 `images/`。

面向插件化调用（SuiZhi-plugins 家族），也面向人手动用；模型与原生运行库与 exe 同级，可整目录拷贝离线使用。

**非目标**：不做 PDF 编辑/合并、不做 HTTP 服务、不训练模型、不实现 CUDA 路线。

## 二、实测约束（已在本机验证，决定了方案形态）

| 项 | 实测结果 | 对方案的影响 |
| --- | --- | --- |
| 工具链 | cargo/rustc **1.96.0**，`CARGO_HOME=D:\Code-E\Rust\.cargo` | 可用 edition 2021，MSVC target |
| crates 网络 | `index.crates.io` 时通时不通；`static.crates.io` **不可解析**；缓存 1531 个 crate | 必须配 **USTC sparse 镜像**（已实测可拉 `pdfium-render` / `printpdf`） |
| GitHub | `github.com` **不可解析**；`ghfast.top` 加速可用（实测 206） | 原生包下载需镜像 + 重试；`native.sha256` 已内置，可校验 |
| ModelScope | `www.modelscope.cn` 301/302 正常 | 模型可自动下载，无需换源 |
| SDK 输入能力 | `parse_inner` 只分 **Office(ZIP/OLE)** 与 **PDF**，**不支持裸图片**（Python 端是先转 PDF 再进管线） | 必须自建 **图片 → PDF** 前置步骤 |
| SDK DPI | `config.rs` 中 `request["dpi"] = 200.0` **硬编码** | 不提供 `--dpi`，按 200 DPI 设计图片页尺寸 |
| 原生运行库 | `native.sha256` 已写入 0.1.2 六平台哈希（win-x64 = `9f7d0fc1…`），`bundled-runtime` 构建期下载并校验 | 编译即可自带 ORT/PDFium/GEOS；分发时需随身带 `runtime/` |
| Windows ORT | win-x64 原生包含 **DirectML 1.24.4** | GTX 1650 SUPER 可走 `--device dml`，不像 oar-ocr 的 VL 路线被算力卡死 |
| 参考源码体积 | `docs/Reference/RapidDoc` 256 MB（`rust/` 仅 22 MB） | path 依赖只指向 `rust/rapiddoc`，不打包 demo/tests |

> 结论：**内核用 RapidDoc Rust SDK 的 path 依赖**（版本 0.1.2 与本地源码一致，避开 crates.io 不可达与版本漂移），**图片输入由本工具补齐**，其余全部复用 SDK 的版面/OCR/公式/表格/阅读顺序与 MinerU 输出。

## 三、技术路线

```
图片 (png/jpg/webp/bmp/tiff)
        │  image 解码 → printpdf 写单页/多页 PDF
        │  页面尺寸 = 像素 × 72/200 pt（与 SDK 200 DPI 渲染 1:1，无重采样损失）
        ▼
PDF ───┐
       ├─→ rapiddoc::RapidDoc::parse()   ← 版面(v4) · OCR(v6 small) · 公式(S/M/L) · 表格(LynxTSR/SLANet+) · 阅读顺序
Office ─┘         │
(docx/xlsx/pptx 原生解析，不加载模型)
                  ▼
        Document { markdown: Value(String)
                   middle_json: MinerU middle
                   content_list_json: MinerU content_list
                   images: BTreeMap<String, Vec<u8>>
                   metadata / diagnostics }
                  ▼
        out/<stem>.md  ·  <stem>.middle.json  ·  <stem>.content_list.json  ·  images/*
```

### 关键决策

1. **依赖方式**：`rapiddoc = { path = "docs/Reference/RapidDoc/rust/rapiddoc" }`，`features = ["bundled-runtime"]`。
   好处：版本锁定、可本地打补丁、不依赖 crates.io 可达。代价：首次 `cargo build` 需编译 9 个 workspace crate（含 `rapiddoc-inference` / `rapiddoc-pdf`），release 预估 10–25 分钟。
2. **图片转 PDF 用 `printpdf`**（纯 Rust，无需额外运行库）。不选 pdfium-render 建 PDF：其取图/资源 API 繁琐且与运行时版本强耦合，省不下体积反而增加风险。
   切页规则参照 RapidDoc Python 的 `prepare_image_pdf`：默认整图单页；`--split-long-image` 时对 `height > 1.5 × width × √2` 的超长图，沿**全宽近白行**切开（上限 128 页/图）。
3. **不修改参考源码**。若确需补丁，用 Cargo `[patch]` 或副本，保持 `docs/Reference` 只读可比对。
4. **页码**：SDK 只接受 `start_page` / `end_page`（0-based，end 开区间）。CLI 收 1-based `--pages 1-3,5`，多区间时**按区间分段调用**再合并，`page_idx` 顺延重映射。

## 四、工程结构

```
suizhi-rapiddoc-ocr/
├── Cargo.toml                  # rapiddoc(path) + clap/serde/serde_json/anyhow/printpdf/image/rayon/sha2/ureq
├── README.md  CHANGELOG.md  docs/{PLAN.md,MODELS.md}
├── 识别.bat                    # 双击即用：先补模型再识别，输出到同目录 output/
├── src/
│   ├── main.rs                 # 入口：目录注入、日志、退出码（0 成功 / 2 参数或运行错误）
│   ├── cli.rs                  # clap：parse / runtime / models / doctor
│   ├── engine.rs               # 档位→Config/Resources 组装、Arc<RapidDoc>、并发
│   ├── input.rs                # 输入分类、页码区间解析、图片→PDF（含超长图切页）
│   ├── output.rs               # Format、命名、落盘（md/middle/content_list/images/meta）
│   ├── runtime.rs              # 原生库定位 / install（下载→SHA256→解压→扁平化到 runtime/）
│   ├── models.rs               # 模型清单/校验/预下载（warmup 驱动）
│   ├── report.rs               # Progress 事件 → stderr 进度；--json-report 汇总
│   └── doctor.rs               # 三件套 + 模型 + 设备自检
└── .github/workflows/build.yml # fmt/clippy + win/linux 构建 + tag 发版
```

## 五、CLI 设计

```bash
suizhi-rapiddoc-ocr parse <INPUT...> [-o DIR] [选项]
suizhi-rapiddoc-ocr runtime <status|install>
suizhi-rapiddoc-ocr models  <list|check|fetch>
suizhi-rapiddoc-ocr doctor
```

### parse

| 参数 | 默认 | 说明 |
| --- | --- | --- |
| `<INPUT...>` | 必填 | 图片 / PDF / docx|xlsx|pptx / http(s) URL，可多个 |
| `-o, --output DIR` | 无 | 输出目录；不给则 markdown 打到 stdout（图片无法落盘，会提示） |
| `--format` | `all` | `md` / `middle` / `content_list` / `all` |
| `--profile` | `balanced` | `fast` / `balanced` / `accurate`（见模型档位） |
| `--mode` | `auto` | `auto`（自动判别电子版/扫描版）/ `txt` / `ocr` |
| `--pages` | 全部 | PDF 页码范围，1-based，如 `1-3,5`；多区间分段合并 |
| `--lang` | `ch` | 识别语种 `ch` / `en` |
| `--no-formula` / `--no-table` | — | 关公式 / 关表格（各自省一次模型加载） |
| `--device` | `cpu` | `cpu` / `dml`（DirectML，GTX1650S 可用）/ `auto` |
| `--docvortex` | `off` | `rule` = 电子版 PDF 走原生规则版面，显著提速 |
| `--image-dir` | `images` | 输出图片目录名（写入 md / content_list 的引用路径） |
| `--layout-model` `--formula-model` `--table-model` | 随档位 | 细调，取值见 `models list` |
| `--split-long-image` | 关 | 超长图按近白间隙切页 |
| `--meta` | 关 | 额外写 `<stem>.meta.json`（页数/耗时/诊断/参数快照） |
| `--json-report` | 关 | stdout 输出机器可读汇总（供插件解析），markdown 仍写盘 |
| `<INPUT>` = `-` | — | 从 stdin 读文档字节，配合 `--stdin-name` 判定格式 |
| `--stdin-name` | `stdin` | stdin 输入的虚拟文件名，决定格式判定与产物命名 |
| `--base64-out` | 关 | 产物（md + 两份 json + images）打成单个 JSON 走 stdout，**不落盘**，供宿主进程直读 |
| `--jobs N` | 1 | 多输入并发（`Arc<RapidDoc>` + rayon；同进程共享模型会话） |
| `-v, --verbose` | 关 | 模型加载/推理进度到 stderr |

### runtime / models / doctor

- `runtime status`：列出 ORT / PDFium / GEOS 实际命中路径。
- `runtime install [--from ZIP|DIR] [--mirror URL] [--force]`：下载官方 `rapiddoc-native-0.1.2-windows-x86_64.zip` → **SHA256 对 `native.sha256` 校验** → 解压并扁平化到 `<exe>/runtime/`。镜像候选 `ghfast.top` → `hk.gh-proxy.com` → 直连，失败重试退避。
- `models list`：角色/模型 ID/文件名/大小/URL（内嵌 `models.json` 快照）。
- `models check`：只校验本地 SHA256，不联网；`models fetch --profile`：用 `warmup()` 触达下载（SDK 负责流式下载+校验+失败清理）。
- `doctor`：`runtime 三件套` / `模型目录可写` / `目标档位模型齐备` / `设备可用性`，逐项 ✅/❌ + 修复建议。

## 六、输出契约

```
out/
├── <stem>.md                   # 正文；图片引用 images/xxx.jpg
├── <stem>.middle.json          # MinerU middle.json：{"pdf_info":[{"page_idx":0,"page_size":[w,h],"para_blocks":[...]}]}
├── <stem>.content_list.json    # MinerU content_list：
│                               #   [{"type":"text","text":"…","page_idx":0},
│                               #    {"type":"equation","text":"$$E=mc^2$$","page_idx":0},
│                               #    {"type":"table","table_body":"<table>…</table>","page_idx":0},
│                               #    {"type":"image","img_path":"images/a1b2.jpg","page_idx":0}]
├── <stem>.meta.json            # 仅 --meta
└── images/a1b2.jpg …           # 与 md / content_list 引用一一对应
```

- 一次输入一份产物，多输入按 `<stem>` 分文件；同名冲突时 `<stem>-2`。
- stdout 只放业务结果（markdown 或 `--json-report` 的 JSON），进度与日志一律 stderr（便于管道/插件调用）。
- `--base64-out` 时改为输出单个 JSON，不写任何文件：

```json
{"stem":"report","markdown":"# …","middle_json":{…},"content_list":[…],
 "images":{"a1b2.jpg":"<base64>"},"pages":12,"elapsed_ms":8421,"diagnostics":[]}
```

- 退出码：`0` 成功；`2` 参数错误或运行库/模型/解析失败；错误以 `{"code":…,"message":…}` 写 stderr。

## 七、模型与运行库

### 目录约定（与 oar-ocr-cli 一致，插件化友好）

| 资源 | 默认位置 | 覆盖环境变量 |
| --- | --- | --- |
| 原生库 | `<exe>/runtime/` | `SUIZHI_RAPIDDOC_RUNTIME_DIR` → `RAPIDDOC_RUNTIME_DIR` |
| ONNX 模型 | `<exe>/model/` | `SUIZHI_RAPIDDOC_MODEL_DIR` → `RAPID_MODELS_DIR` / `RAPIDDOC_MODEL_DIR` |

启动时若未显式设置，`main` 在创建任何线程前把默认路径写入上述标准变量，SDK 自动按此查找；升级插件时把模型放版本无关目录即可复用，不必重下。

### 档位（模型名取自 `rapiddoc-inference/models.json`，OCR 只有 v6 small 一档）

| 档位 | 版面 | 公式 | 表格 | 适用 |
| --- | --- | --- | --- | --- |
| `fast` | `pp_doclayoutv4` | `pp_formulanet_plus_s` | `slanet_plus` | 批量、无复杂公式 |
| `balanced`（默认） | `pp_doclayoutv4` | `pp_formulanet_plus_m` | `lynxtsr` | RapidDoc 官方默认，质量/速度均衡 |
| `accurate` | `pp_doclayoutv4` | `pp_formulanet_plus_l` | `lynxtsr` | 复杂公式/密集表格 |

OCR 固定 `pp_ocrv6_det_small` + `pp_ocrv6_rec_small`（清单里没有 medium 档），不再造档位假象。首次运行按档位下载缺失模型（estimated 300 MB–1.2 GB），之后离线复用；模型目录内已有文件必须通过 SHA256 才复用。

### 设备

`cpu`（默认）/ `dml`（Windows DirectML，GTX 1650 SUPER 可用）/ `auto`（SDK 自校准，选型缓存 30 天于 `~/.cache/rapid_doc/calibration`）。CUDA 不实现。

## 八、依赖与构建

```toml
rapiddoc     = { path = "docs/Reference/RapidDoc/rust/rapiddoc", default-features = false, features = ["bundled-runtime"] }
anyhow, clap(derive), serde, serde_json
image        = { features = ["png","jpeg","webp","bmp","tiff"] }
printpdf     = "0.7"          # 图片 → PDF
rayon        # 多输入
sha2, ureq   # runtime 下载与校验（与 SDK 传递依赖同版本，不额外膨胀）
```

- **crates 镜像写在本机 `CARGO_HOME/config.toml`**（USTC sparse），不放进仓库 `.cargo/config.toml`，避免污染 CI 与协作者环境。
- 离线构建：`RAPIDDOC_NATIVE_ARCHIVE=<zip>` 指向已下载原生包，构建期仍校验哈希。
- `[profile.release]`：`opt-level=3`、`lto="thin"`；可选 `mimalloc`（沿用 rapiddoc-cli 做法，长文档更省）。

## 九、打包与脚本

- 产物：`target/release/suizhi-rapiddoc-ocr.exe` + `runtime/`（从构建期 `OUT_DIR/native-<hash>` 拷贝）+ `识别.bat` + README/CHANGELOG/MODELS.md。
- `识别.bat`：改顶部 `set "INPUT=..."` 一行即可，先 `models check` 补齐再 `parse -o output`（沿用 oar-ocr-cli 使用体验）。
- CI：push/PR 跑 `fmt --check` + `clippy -D warnings` + win/linux `build/test`；tag `v*` 发 Release zip。

## 十、验收标准

用 `docs/Reference/RapidDoc/demo/` 的真实样张，逐项通过才算完成：

| # | 用例 | 通过标准 |
| --- | --- | --- |
| 1 | `demo/images/img.png` | 产出 md + 两份 json + images/；Markdown 标题/正文/公式层次正确 |
| 2 | `demo/pdfs/small_ocr.pdf`（扫描件） | 正文可读，`--mode ocr` 与 `auto` 结果一致 |
| 3 | `demo/pdfs/GBT3620.1-2016.pdf`（电子版+表格） | `--docvortex rule` 提速且表格为 HTML；`content_list` 出现 `table` 项 |
| 4 | `demo/pdfs/含印章.pdf` | 印章不污染正文 |
| 5 | `demo/docx/equations.docx` | Office 原生解析（不加载模型），公式为 LaTeX |
| 6 | `--pages 1-3,5` | 只处理 1/2/3/5 页，`page_idx` 连续重映射 |
| 7 | 超长截图 + `--split-long-image` | 切成多页，切点落在空白行，无文字截断 |
| 8 | `--json-report` + 多输入 + `--jobs 2` | JSON 汇总字段完整，退出码 0，stdout 无杂讯 |
| 9 | `doctor` | runtime/模型/设备三项全绿；删一个 dll 后给出可执行修复建议 |
| 10 | `cat x.pdf \| … - --stdin-name x.pdf` + `--base64-out` | stdin 可解析；stdout JSON 里的 md 与 base64 图片可原样还原 |

## 十一、实施步骤

| 阶段 | 内容 | 产出 |
| --- | --- | --- |
| P1 | 骨架 + Cargo + 镜像 + path 依赖，`cargo build` 通过 | 能 import `rapiddoc` 的空壳 |
| P2 | `runtime install` + `models fetch`，首次真实解析一张图 | 打通原生库/模型/推理链路 |
| P3 | `parse` 三格式输出 + 图片落盘 + 进度 | 用例 1、2 过 |
| P4 | PDF 页码多区间、Office、`--mode`/`--docvortex` | 用例 3、4、5、6 过 |
| P5 | 长图切页、`--json-report`、并发、`doctor` | 用例 7、8、9 过 |
| P6 | README/MODELS.md、`识别.bat`、Release 打包、CI | 可分发包 |

## 十二、风险与对策

| 风险 | 影响 | 对策 |
| --- | --- | --- |
| 网络抖动（DNS 时通时不通） | 首次构建/下载失败 | 镜像 + 退避重试；`runtime install --from` 支持手工放置；离线变量覆盖 |
| 首次编译 10–25 min | 开发节奏慢 | 增量编译；debug 用于联调，release 只在出包时跑 |
| 图片转 PDF 的字符锐度 | 小字识别率 | 页面尺寸严格按 72/200 pt，1:1 无重采样；必要时用 `--split-long-image` 降低单页像素高度 |
| SDK 内部固定 200 DPI | 无法调分辨率 | 已知限制写进 README；若确需更高，二期改用 `parse_bytes` + 预处理放大，不做假参数 |
| DirectML 在旧驱动下不稳定 | 崩溃 | 默认 cpu；`dml` 显式指定；`doctor` 做可用性探测，`RAPID_DOC_CALIBRATION=0` 可关自校准 |
| path 依赖随参考源码变动 | 构建漂移 | `Cargo.lock` 入库锁定；参考源码改动需同步评审 |

## 十三、已确认决策（2026-12-14）

1. **默认档位 `balanced`**（FormulaNet-M + LynxTSR），`fast` / `accurate` 作为可选项。
2. **不产出 `raw.md`**：只给带图片引用的 markdown，下游自行剥离图片引用。
3. **管道能力要齐**：支持 `<INPUT> = -` 读 stdin（配 `--stdin-name` 判格式与命名），支持 `--base64-out` 把 md + 两份 json + images 打成单 JSON 走 stdout、不落盘，供插件宿主进程直接消费。

> 方案确认后按第十一节 P1 → P6 推进；每阶段完成后跑第十节对应用例再进入下一阶段。
