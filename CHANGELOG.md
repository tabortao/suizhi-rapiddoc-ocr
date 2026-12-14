# Changelog

本项目遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/) 与语义化版本。

## [Unreleased]

### 新增

- `parse` 主命令：图片 / PDF / Office 转 Markdown、MinerU `middle.json` 与 `content_list.json`，图片资源落 `images/`。
- 图片转 PDF 前置层：按 200 DPI 换算页尺寸与像素 1:1，alpha 白底合成，超长图沿全宽空白行切页。
- `runtime` 子命令：原生运行库（ORT / PDFium / GEOS）状态与安装，内嵌 SHA-256 校验、多镜像回退。
- `models` 子命令：清单打印、本地 SHA-256 校验、按档位预下载。
- `doctor` 自检：目录、运行库三件套、档位模型、设备提示，并给出可执行的修复命令。
- 管道能力：`-` 读 stdin、`--json-report` 机器可读汇总、`--base64-out` 满载 JSON 不落盘。
- 多页码区间（`--pages 1-3,5`）分段解析后合并，`page_idx` 顺延重映射。
- 多输入并发（`--jobs`），共享同一份模型会话。
- `content_list` 过滤 SDK 内部 `discarded` 标记，与 MinerU 原生结构对齐；摘要与 JSON 区分「处理页数 / 源页数」。

### 构建

- GitHub Actions 自动打包 Windows 发行 zip：tag 发正式 Release，main 滚动更新 `latest` 预发布，并附 SHA256 校验文件。
- 识别.bat 改为先用 `models fetch` 补齐档位模型再解析，模型缺失时不再直接开跑。
- 发行包不再附带 docs 目录，只留 exe、runtime、脚本与说明文件。
