# Mangarita

基于 [Plico](https://github.com/SunDoge/plico) 的桌面漫画翻译工具。打开漫画后自动识别文字，逐框校对后即可翻译整页，译文支持横排和竖排。

<img width="2752" height="1853" alt="image" src="https://github.com/user-attachments/assets/68afd73f-00d0-42b9-90da-b2e98692e54f" />


## 快速开始

发行包包含 ONNX Runtime，模型和词表单独下载。解压后按 [Windows](packaging/windows/README.txt)、[macOS](packaging/macos/README.txt) 或 [Linux](packaging/linux/README.txt) 的说明启动。

首次使用时，打开「设置 → 本地模型 → 从 ModelScope 下载」，选择「下载并使用」。Mangarita 通过 [Artim](https://github.com/SunDoge/artim) 获取[检测模型](https://modelscope.cn/models/SunDoge/yolox-manga-text-detection)和[日文 OCR 模型](https://modelscope.cn/models/SunDoge/manga-bubble-ocr)，自动匹配独立词表。下载后可离线识别。也可选择本地模型目录。

1. **校对原文**　打开图片、文件夹或 `.manga` 工程，在右侧校对 OCR 结果。漏识别的文字可以用「画框」补选。
2. **翻译整页**　在「设置 → 翻译服务」[添加服务商](docs/translation-fill.md#翻译服务商)，选择 DeepSeek、OpenRouter、OpenAI、Anthropic 预设或自定义接口。在工作台选择已启用的服务商，点击「翻译全部」。
3. **保存或导出**　调整译文和排版方向，保存为可继续编辑的 `.manga` 工程，或导出原图分辨率的 PNG。

若要在不同电脑间移动工程，请把 `.manga` 保存到原图所在目录或其上级目录，移动时保留目录结构。工程内的图片使用相对路径，外部图片仍依赖原来的绝对路径。旧工程请在原图可用时重新保存一次。

> 图片始终在本机处理。只有点击「翻译全部」时，当前页文字才会发给选中的服务商。密钥和自定义请求头以明文保存在本地 `credentials.json`。

点击右下角「错误记录」查看本次运行最近 100 条错误。可粘贴关键词筛选，选中文字复制，或用「复制」「复制全部」「复制筛选结果」分享详情。记录关闭应用后清除。分享前请检查文件路径等私人信息。

## 从源码运行

安装 Rust，在仓库根目录运行以下命令。

```sh
cargo run --locked
```

源码不含模型和运行库。将 [ONNX Runtime](https://github.com/microsoft/onnxruntime/releases/tag/v1.32.0) 1.32.0 或更高版本的动态库放入 `models/`，或用 `ORT_DYLIB_PATH` 指定路径。

打开漫画时按需加载检测模型，首次识别文字时再加载 OCR 和词表。

也可以选择包含 `text.onnx`、`ocr.onnx` 和 `ocr-vocab.json`（或 `vocab.json`）的目录，再点「加载并保存」。验证失败时保留原配置。

## 文档

[画布与快捷键](docs/canvas.md) · [翻译与回填](docs/translation-fill.md) · [漫画源 SDK](tools/source-sdk/README.md) · [开发与验证](docs/wgpu-development.md) · [打包与发布](docs/release.md)

## 许可

Copyright 2026 SunDoge and Mangarita contributors.

源码采用 [Apache-2.0](LICENSE) 许可。[模型与权重](docs/model-policy.md)及原生运行库适用各自的许可证。
