# 模型清单与特点

清单来自 RapidDoc `rapiddoc-inference/models.json`（编译进 `rapiddoc-inference`），本项目通过 `Catalog::from_json` 直接读取，不复制一份，避免与 SDK 漂移。共 **18 个** ONNX 模型，全部由 Rust 侧流式下载 + SHA-256 校验。

体积为单文件实际大小（MiB）。

## 一、OCR 主干（4 个，四档位固定加载）

| 模型 ID | 文件 | 体积 | 角色 | 特点 |
| --- | --- | --- | --- | --- |
| `pp_ocrv6_det_small` | PP-OCRv6_det_small.onnx | 9.4 MB | 文字检测 | PP-OCRv6 检测小模型，输出文本行多边形。RapidDoc **只有这一档**，没有 large，速度靠缩放输入控制，扫描件与截图都够用 |
| `pp_ocrv6_rec_small` | PP-OCRv6_rec_small.onnx | 20.3 MB | 文字识别 | PP-OCRv6 识别小模型，中英混排 + 数字符号。除正文外，LynxTSR 的跨列拆分与空单元格补识别也复用它，不额外加载第二套 OCR |
| `rapid_orientation` | rapid_orientation.onnx | 6.5 MB | 方向分类 | 四分类（0/90/180/270），输入 RGB 短边缩到 256、中心裁 224 + ImageNet 归一化，输出 1×4 分数。识别前先纠正朝向，省掉它横放扫描件会整篇乱码 |
| `pp_ocrv4_mobile_seal_det` | pp-ocrv4_mobile_seal_det.onnx | 4.6 MB | 印章检测 | 定位印章框并做透视矫正、单独裁剪，避免红色印章压在正文上污染识别结果。用的是 v4 的 mobile 版，刻意选小 |

## 二、版面（4 个，按档位或参数切换）

| 模型 ID | 文件 | 体积 | 是否默认 | 特点 |
| --- | --- | --- | --- | --- |
| `pp_doclayoutv4` | pp_doclayoutv4.onnx | 127.9 MB | ✅ 四档全用 | OmniDocAI 权重 + RapidDoc 前后处理，输出**类别 + 阅读顺序 + 方向 + 置信度 + 多边形**。唯一带阅读顺序的版面模型，双栏/表格混排靠它排对顺序 |
| `pp_doclayoutv3` | pp_doclayoutv3.onnx | —（未下载） | 可选 | 上一代版面。老配置兼容用，`--layout-model pp_doclayoutv3` 切；无 v4 的顺序/方向校验能力 |
| `pp_doclayoutv2` | pp_doclayoutv2.onnx | —（未下载） | 可选 | 更早一代版面，只为复现旧结果或对照评测保留 |
| `pp_doclayout_plus_l` | pp_doclayout_plus_l.onnx | 123.7 MB | 可选 | **大模型，检测框更准但无阅读顺序**。完整 PDF 流程会提示该限制：需要 XY-cut 才能补顺序，SDK 暂缓接入，所以不能拿检测框顺序冒充阅读顺序 |

## 三、公式（3 个，档位主差异）

| 模型 ID | 文件 | 体积 | 档位 | 特点 |
| --- | --- | --- | --- | --- |
| `pp_formulanet_plus_s` | pp_formulanet_plus_s.onnx | 222.6 MB | `fast` | 最小最快，行内简单公式够用；复杂分式/矩阵/长公式容易断行或符号错 |
| `pp_formulanet_plus_m` | pp_formulanet_plus_m.onnx | 566.4 MB | `balanced`（默认） | 精度/耗时折中点。**体积最大的一档里最常用的那个**，试卷、教材、论文基本吃得住 |
| `pp_formulanet_plus_l` | pp_formulanet_plus_l.onnx | 701.0 MB | `accurate` | 最准一档，代价是体积和多花的推理时间；只在公式密集且要求高时切 |

三档输出都是 LaTeX（`$...$` 行内、`$$...$$` 行间）。**关掉公式（`--no-formula`）能直接省掉 200–700 MB 模型**，纯文字文档建议关。

## 四、表格（7 个，两套引擎 + 两个分类器）

### 4.1 LynxTSR（默认引擎，两段式）

| 模型 ID | 文件 | 体积 | 角色 | 特点 |
| --- | --- | --- | --- | --- |
| `lynxtsr_splitter` | eyes_splitter.onnx | 41.8 MB | 表格切分 | 第一段：按单元格边界切分，**能把被合进一格的多段文字拆回跨列状态**，也给有字迹的空单元格补框。上游 torvexlabs/lynxtsr（Apache-2.0） |
| `lynxtsr_head` | head.onnx | 4.0 MB | 结构解码 | 第二段：读 splitter 特征输出 HTML 表格结构。很小，但必须和 splitter 成对出现；CUDA 下两者用 I/O Binding 共享显存，不来回拷 |

两段式的好处是结构预测与文字检测解耦，坏处是**必须两个文件齐全**，只下一个会直接报缺模型。CPU 下 41.8 + 4.0 MB 换来的是合并单元格、跨行跨列表头比 SLANet 稳。

### 4.2 单模型表格结构

| 模型 ID | 文件 | 体积 | 用途 | 特点 |
| --- | --- | --- | --- | --- |
| `slanet_plus` | slanet-plus.onnx | 7.4 MB | 无线表结构 | 轻量、快，`fast` 档默认。对无线表（只有横线或纯对齐）表现好；表格线复杂、合并单元格多时容易错行 |
| `unet` | unet.onnx | 7.9 MB | 有线表结构 | 输出单元格掩膜，再用 OCR 结果填入格子，`wired_match` 负责匹配与补空。**有线表专用**，无线表上几乎失效，所以四档都预置它做组合引擎的一半 |
| `table_transformer_v1_1_all` | table_transformer_v1_1_all.onnx | 110.5 MB | TATR 结构 | PubTabNet 训练的 Table Transformer，`--table-model table_transformer` 使用。可作主模型或备选，体积是 SLANet 的 15 倍，收益主要在复杂表头 |

组合引擎（`--table-model` 直接写组合名）：

| 组合 | 有线表走 | 无线表走 |
| --- | --- | --- |
| `unet_slanet_plus` | `unet` | `slanet_plus` |
| `unet_tatr` | `unet` | `table_transformer_v1_1_all` |

### 4.3 表格分类器（路由用，两个必须都下）

| 模型 ID | 文件 | 体积 | 角色 | 特点 |
| --- | --- | --- | --- | --- |
| `paddle_cls` | paddle_cls.onnx | 6.5 MB | 一级分类（Paddle） | 判**有线 / 无线**，决定组合引擎往 `unet` 还是往 `slanet_plus`（或 TATR）走 |
| `q_cls` | q_cls.onnx | 16.0 MB | 二级分类（QAnything） | 与一级分类器**并行投票**，不是"不确定才补判"：两票一致才采纳，分歧时一律按无线表处理；任一方置信度低于阈值（或显式开启对比）时，wired 与 wireless 两路都跑，再按网格合法性与文字保留率仲裁。体积比一级还大，属于保险丝 |

## 五、档位与磁盘占用

| 档位 | 版面 | 公式 | 表格 | 模型数 | 磁盘 |
| --- | --- | --- | --- | --- | --- |
| `fast` | `pp_doclayoutv4` | `pp_formulanet_plus_s` | `slanet_plus` | 10 | ≈ 429 MB |
| `balanced`（默认） | `pp_doclayoutv4` | `pp_formulanet_plus_m` | `lynxtsr`（splitter + head） | 11 | ≈ 811 MB |
| `accurate` | `pp_doclayoutv4` | `pp_formulanet_plus_l` | `lynxtsr` | 11 | ≈ 946 MB |

三个档位都固定加载 7 个：`pp_ocrv6_det_small`、`pp_ocrv6_rec_small`、`rapid_orientation`、`pp_ocrv4_mobile_seal_det`、`paddle_cls`、`q_cls`、`unet`。

全部 18 个模型下齐约 **1.9 GB**（另加未实测的 `pp_doclayoutv2/v3`）。

`doctor --profile X` 只按档位默认表检查，覆盖 `--layout-model` 等参数后不在检查范围内。

## 六、按场景选

| 场景 | 建议 | 理由 |
| --- | --- | --- |
| 纯文字扫描件、批量快跑 | `--profile fast --no-formula` | 省掉 566 MB 公式模型，版面不受影响 |
| 日常混合文档（默认） | `--profile balanced` | 表格走 LynxTSR，公式 M，最均衡 |
| 试卷、论文、公式密集 | `--profile accurate` | 公式上 L，其他不变 |
| 全是有线表（财务、成绩单） | `--table-model unet` | 跳过分类器与无线分支 |
| 全是没有表格线的表 | `--table-model slanet_plus` | 无线表专精，比 LynxTSR 快 |
| 复杂表头 + 有线无线混排 | `--table-model unet_tatr` | 有线 UNet、无线 TATR，但要多下 110 MB |
| 只要正文、表格转文字 | `--no-table` | 表格区域降级为普通段落 |
| 盖章文件 | 默认即可 | 印章检测已固定加载，无需开关 |

## 七、角色默认映射

| 角色 | 模型 ID |
| --- | --- |
| det | `pp_ocrv6_det_small` |
| rec | `pp_ocrv6_rec_small` |
| orientation | `rapid_orientation` |
| layout | `pp_doclayoutv4` |
| formula | `pp_formulanet_plus_m` |
| table | `slanet_plus`（清单里的下载回退项） |
| wired | `unet` |
| classifier | `paddle_cls` |
| secondary_classifier | `q_cls` |
| seal_det | `pp_ocrv4_mobile_seal_det` |

> 解析时表格**默认走 `lynxtsr`**（SDK 代码里的默认值），清单 `defaults.table` 写的 `slanet_plus` 只作为下载回退。想看真实生效组合请 `models fetch` 后读输出的"已加载模型角色"。

## 八、目录

| 优先级 | 位置 |
| --- | --- |
| 1 | `SUIZHI_RAPIDDOC_MODEL_DIR` |
| 2 | `RAPID_MODELS_DIR` / `RAPIDDOC_MODEL_DIR` |
| 3 | `<exe>/model/`（默认，启动时自动创建） |

只在该目录（含子目录）内查找模型，不扫描源码树或已安装的 Python 包。同名文件必须通过 SHA-256 校验才会复用；下载先写 `.part` 临时文件，校验成功后发布，失败即清理。

## 九、常用命令

```bash
suizhi-rapiddoc-ocr models list                     # 全部模型 + 地址
suizhi-rapiddoc-ocr models check                    # 存在性（快）
suizhi-rapiddoc-ocr models check --verify           # 逐个算 SHA-256（慢）
suizhi-rapiddoc-ocr models fetch --profile fast     # 预下载快速档
```

## 十、离线部署

1. 联网机器上 `models fetch --profile <档位>`；
2. 把 `model/` 整个目录拷到目标机的 exe 同级，或设 `RAPID_MODELS_DIR` 指过去；
3. 目标机设 `SUIZHI_RAPIDDOC_NO_DOWNLOAD=1`，缺模型时直接报错而不是尝试联网。

托管位置：`ModelScope` 的 `RapidAI/RapidDoc`（OCR / 版面 / 公式 / 印章 / LynxTSR）与 `RapidAI/RapidTable`（SLANet Plus、UNet、表格分类器）。下载地址与 SHA-256 由 `models list` 打印。
