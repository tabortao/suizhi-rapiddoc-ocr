# 模型清单与目录

清单来自 RapidDoc `rapiddoc-inference/models.json`（编译进 `rapiddoc-inference`），本项目通过 `Catalog::from_json` 直接读取，不复制一份，避免与 SDK 漂移。

## 目录

| 优先级 | 位置 |
| --- | --- |
| 1 | `SUIZHI_RAPIDDOC_MODEL_DIR` |
| 2 | `RAPID_MODELS_DIR` / `RAPIDDOC_MODEL_DIR` |
| 3 | `<exe>/model/`（默认，启动时自动创建） |

只在该目录（含子目录）内查找模型，不扫描源码树或已安装的 Python 包。同名文件必须通过 SHA-256 校验才会复用；下载先写 `.part` 临时文件，校验成功后发布，失败即清理。

## 角色默认映射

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

## 可用模型

| 模型 ID | 文件名 | 用途 |
| --- | --- | --- |
| `pp_ocrv6_det_small` | PP-OCRv6_det_small.onnx | 文字检测 |
| `pp_ocrv6_rec_small` | PP-OCRv6_rec_small.onnx | 文字识别 |
| `rapid_orientation` | rapid_orientation.onnx | 方向分类 |
| `pp_doclayoutv4` | pp_doclayoutv4.onnx | 版面 + 阅读顺序（默认） |
| `pp_doclayoutv3` | pp_doclayoutv3.onnx | 版面（备选） |
| `pp_doclayoutv2` | pp_doclayoutv2.onnx | 版面（备选） |
| `pp_doclayout_plus_l` | pp_doclayout_plus_l.onnx | 版面（无阅读顺序） |
| `pp_formulanet_plus_s` | pp_formulanet_plus_s.onnx | 公式，最快 |
| `pp_formulanet_plus_m` | pp_formulanet_plus_m.onnx | 公式，默认 |
| `pp_formulanet_plus_l` | pp_formulanet_plus_l.onnx | 公式，最准 |
| `lynxtsr_splitter` | eyes_splitter.onnx | 表格行列切分 |
| `lynxtsr_head` | head.onnx | 表格结构解码 |
| `slanet_plus` | slanet-plus.onnx | 表格结构（快速档） |
| `unet` | unet.onnx | 有线表结构 |
| `table_transformer_v1_1_all` | table_transformer_v1_1_all.onnx | 表格结构（备选） |
| `paddle_cls` | paddle_cls.onnx | 表格分类 |
| `q_cls` | q_cls.onnx | 表格二级分类 |
| `pp_ocrv4_mobile_seal_det` | pp-ocrv4_mobile_seal_det.onnx | 印章检测 |

全部模型托管在 ModelScope（`RapidAI/RapidDoc`、`RapidAI/RapidTable`），下载地址与 SHA-256 由 `models list` 打印。

## 档位

| 档位 | 版面 | 公式 | 表格 |
| --- | --- | --- | --- |
| `fast` | `pp_doclayoutv4` | `pp_formulanet_plus_s` | `slanet_plus` |
| `balanced`（默认） | `pp_doclayoutv4` | `pp_formulanet_plus_m` | `lynxtsr` |
| `accurate` | `pp_doclayoutv4` | `pp_formulanet_plus_l` | `lynxtsr` |

`doctor --profile X` 只按档位默认表检查，覆盖 `--layout-model` 等参数后不在检查范围内。

## 常用命令

```bash
suizhi-rapiddoc-ocr models list                     # 全部模型 + 地址
suizhi-rapiddoc-ocr models check                    # 存在性（快）
suizhi-rapiddoc-ocr models check --verify           # 逐个算 SHA-256（慢）
suizhi-rapiddoc-ocr models fetch --profile fast     # 预下载快速档
```

## 离线部署

1. 联网机器上 `models fetch --profile <档位>`；
2. 把 `model/` 整个目录拷到目标机的 exe 同级，或设 `RAPID_MODELS_DIR` 指过去；
3. 目标机设 `SUIZHI_RAPIDDOC_NO_DOWNLOAD=1`，缺模型时直接报错而不是尝试联网。
