# suizhi-rapiddoc-ocr

用 [RapidDoc](https://github.com/RapidAI/RapidDoc) 的 Rust SDK 做的文档解析命令行工具：把**图片、PDF（含扫描版）、Office 文档**转成 **Markdown** 与 **MinerU 兼容 JSON**。

- **Markdown**：无标题内联 LaTeX（`$...$` / `$$...$$`）、HTML 表格、`![](images/xxx.jpg)` 图片引用
- **MinerU JSON**：`*.middle.json`（`pdf_info → para_blocks`）与 `*.content_list.json`（扁平内容数组）
- **图片资源**：版面裁切/抽取的图片落到 `images/`

纯 Rust，运行时不需要 Python。模型与原生运行库放在 exe 同级目录，整个文件夹可拷贝到离线机器使用。

## 下载

不想自己编译就用 [Releases](https://github.com/tabortao/suizhi-rapiddoc-ocr/releases) 里的预编译包：

| 资产 | 说明 |
| --- | --- |
| `suizhi-rapiddoc-ocr-windows-x86_64.zip` | Windows x64 免安装包，内置 ORT / PDFium / GEOS，解压即用 |
| `SHA256SUMS.txt` | 上面 zip 的 SHA-256，校验用 |
| `latest`（预发布） | `main` 每次提交自动构建，仅供试用，资产会被覆盖 |

包内**不含模型**：首次解析会按档位自动下载（`balanced` 约 811 MB），也可先执行 `suizhi-rapiddoc-ocr.exe models fetch --profile balanced`。

## 与 suizhi-oar-ocr 的区别

| | suizhi-oar-ocr | 本项目 |
| --- | --- | --- |
| 内核 | oar-ocr（传统 ONNX 流水线，自己拼版面/公式/表格） | RapidDoc Rust SDK（MinerU 血统，含阅读顺序恢复、原生表格结构） |
| 输入 | 图片、PDF | 图片、PDF、**docx/xlsx/pptx 原生解析** |
| 输出 | md + 自建 content_list | md + **MinerU middle.json** + content_list |
| 表格 | SLANet / SLANeXt | **LynxTSR**（有/无线、合并单元格）/ SLANet+ / Table Transformer |

## 构建

```bash
cargo build --release
```

产物：`target/release/suizhi-rapiddoc-ocr.exe`（Windows）。

首次构建会做两件事：编译 RapidDoc 全链路 crate；通过 `bundled-runtime` 从 GitHub Release 下载并校验原生包（ORT / PDFium / GEOS）。网络受限时见「离线与镜像」。

## 安装原生运行库

编译期下载的原生库只在**构建机**的 `OUT_DIR` 里有效。要分发或换机器运行，必须把它们放到 exe 同级 `runtime/`：

```bash
suizhi-rapiddoc-ocr runtime install            # 下载 → SHA-256 校验 → 解压到 <exe>/runtime
suizhi-rapiddoc-ocr runtime status             # 看实际命中的 DLL 路径
suizhi-rapiddoc-ocr runtime install --from x.zip   # 手工下载的官方包
suizhi-rapiddoc-ocr runtime install --mirror https://ghfast.top
```

校验值内嵌自 RapidDoc 的 `native.sha256`（SDK 0.1.2，六平台），不匹配直接拒绝。

## 模型

首次解析按档位自动下载缺失模型（ModelScope，SHA-256 校验，流式写临时文件后发布），之后离线复用。

```bash
suizhi-rapiddoc-ocr models list                # 角色映射 + 全部模型与下载地址
suizhi-rapiddoc-ocr models check --verify      # 校验本地 SHA-256
suizhi-rapiddoc-ocr models fetch --profile accurate   # 预下载
```

默认模型目录是 exe 同级 `model/`，可用 `SUIZHI_RAPIDDOC_MODEL_DIR` 或 `RAPID_MODELS_DIR` 指到版本无关的共享目录。

18 个模型各自的特点、体积与选型建议见 [docs/MODELS.md](https://github.com/tabortao/suizhi-rapiddoc-ocr/blob/main/docs/MODELS.md)。

档位（OCR 侧固定 PP-OCRv6 small，RapidDoc 清单里没有 medium，不造假档位）：

| 档位 | 版面 | 公式 | 表格 |
| --- | --- | --- | --- |
| `fast` | PP-DocLayoutV4 | PP-FormulaNet_plus-S | SLANet+ |
| `balanced`（默认） | PP-DocLayoutV4 | PP-FormulaNet_plus-M | LynxTSR |
| `accurate` | PP-DocLayoutV4 | PP-FormulaNet_plus-L | LynxTSR |

## 用法

```bash
# 单张图片
suizhi-rapiddoc-ocr parse page.png -o out

# 扫描版 PDF，指定页码
suizhi-rapiddoc-ocr parse scan.pdf --pages 1-3,5 -o out

# 电子版 PDF 提速（原生规则版面）
suizhi-rapiddoc-ocr parse report.pdf --docvortex rule -o out

# Office 原生解析（不加载模型）
suizhi-rapiddoc-ocr parse 合同.docx -o out

# 只输出 content_list
suizhi-rapiddoc-ocr parse scan.pdf --format content_list -o out

# 给宿主进程用：管道输入 + Base64 满载输出
cat scan.pdf | suizhi-rapiddoc-ocr parse - --stdin-name scan.pdf --base64-out
```

### 参数

| 参数 | 默认 | 说明 |
| --- | --- | --- |
| `-o, --output DIR` | 无 | 输出目录；不给则 Markdown 打到 stdout |
| `--format` | `all` | `md` / `middle` / `content_list` / `all` |
| `--profile` | `balanced` | `fast` / `balanced` / `accurate` |
| `--mode` | `auto` | `auto`（自动判别电子版/扫描版）/ `txt` / `ocr` |
| `--pages` | 全部 | PDF 页码范围，1-based，如 `1-3,5`（多区间分段解析后合并） |
| `--lang` | `ch` | `ch` / `en` |
| `--no-formula` / `--no-table` | — | 关掉公式 / 表格，省一次模型加载 |
| `--device` | `cpu` | `cpu` / `dml`（Windows DirectML）/ `auto` |
| `--docvortex` | `off` | `rule` = 电子版走原生规则版面 |
| `--image-dir` | `images` | 输出图片目录名（同时决定 md / content_list 里的引用前缀） |
| `--layout-model` `--formula-model` `--table-model` | 随档位 | 细调模型 |
| `--split-long-image` | 关 | 超长图沿全宽空白行切页 |
| `--meta` | 关 | 额外写 `<stem>.meta.json` |
| `--json-report` | 关 | stdout 输出机器可读汇总 |
| `--base64-out` | 关 | 产物打成单个 JSON（含 base64 图片）走 stdout，不落盘 |
| `--stdin-name` | `stdin` | stdin 输入的虚拟文件名，决定格式判定与命名 |
| `-j, --jobs` | 1 | 多输入并发 |

## 输出

```
out/
├── <stem>.md
├── <stem>.middle.json
├── <stem>.content_list.json
├── <stem>.meta.json        # 仅 --meta
└── images/xxx.jpg
```

`content_list.json` 每项一条内容：

```json
[
  {"type": "text", "text": "正文…", "page_idx": 0},
  {"type": "equation", "text": "$$E=mc^2$$", "page_idx": 0},
  {"type": "table", "table_body": "<table>…</table>", "page_idx": 0},
  {"type": "image", "img_path": "images/a1b2.jpg", "page_idx": 0}
]
```

SDK 内部的 `discarded`（页眉/页脚/判为噪声的块）不会出现在 `content_list` 里；它们在 `middle.json` 中仍可见，需要时自行取用。

摘要里的页数有两种：`2/8 页` 表示「本次处理 2 页 / 源文档 8 页」，`--json-report` 里对应 `pages` 与 `source_pages`。

## 图片是怎么进管线的

RapidDoc 的 Rust 入口只接受 PDF 与 Office（内部按 ZIP/OLE 嗅探），**没有裸图片分支**。所以图片会先被包成 PDF：

- 页面尺寸 = 像素 × 72/200 pt，与 SDK 内部固定的 200 DPI 渲染 1:1，不做重采样；
- alpha 通道按白底合成，避免透明区变黑；
- `--split-long-image` 时，`高 > 1.5 × 宽 × √2` 的超长图沿全宽近白行切页（上限 128 页），切点吸附到最近的空白带。

SDK 的渲染 DPI 写死在 `config.rs`，所以本工具不提供 `--dpi`。

## 部署与打包

一个可分发目录长这样：

```
suizhi-rapiddoc-ocr.exe
runtime/          ← runtime install 生成
model/            ← 首次运行自动下载，或手工拷贝
识别.bat
```

打包（GitHub Actions 产物）：exe + `runtime/` + 文档 + `识别.bat`。

## 离线与镜像

| 场景 | 做法 |
| --- | --- |
| crates 拉取慢/失败 | 在 `~/.cargo/config.toml` 配 sparse 镜像（例如 USTC），仓库不带镜像配置 |
| 构建期下载原生包失败 | 手工下载 `rapiddoc-native-0.1.2-<platform>.zip`，设 `RAPIDDOC_NATIVE_ARCHIVE=<路径>` 再 build |
| 运行时安装失败 | `runtime install --from <zip>` 或 `--mirror https://ghfast.top` |
| 完全离线 | 提前 `models fetch`，运行时设 `SUIZHI_RAPIDDOC_NO_DOWNLOAD=1`，缺模型直接报错而不是联网 |

## 已知限制

- PDF 渲染 DPI 固定 200（SDK 决定），无法调高；
- `--pages` 不连续的区间会分段解析后合并，跨区间的长表格可能被切开；
- 不实现 CUDA 路线，GPU 走 DirectML（Windows 原生包内含）；
- Office 的 `--pages` 与 `--mode` 不生效（原生解析路径不经过模型）。

## 许可

Apache-2.0。解析内核与模型许可见 RapidDoc 仓库；本项目不重新分发模型权重。
