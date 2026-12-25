# Mangarita

本地优先的漫画阅读、OCR、翻译与回填工作台。Rust 负责界面、应用状态、ONNX 推理、AI 服务、图片资源、横竖排版与 GPU 合成。

Mangarita 也是 [Plico](https://github.com/SunDoge/plico) 的完整示范应用：它用真实的多页工作台、
GPU 画布、原生文字编辑、后台任务、确定性场景预览和桌面打包持续验证框架，而不是只展示独立控件。

首页、设置、工作台和未保存提示使用 Plico 的 Rust 版 shadcn/ui Nova 组件。画布保留原图坐标标注、缩放和译文叠层。

源码构建需要 Rust。Cargo 按 `Cargo.lock` 下载固定版本的 Plico 和 OnyxRT。

```sh
cargo run --locked -- --input /path/to/page.png
```

也可打开文件夹或保存的 `.manga` 工程。

首页可以用文件选择器导入，也可以粘贴本地路径后按 Enter。从文件夹导入时，页面按文件名
中的数字顺序排列，例如 `page2.png` 在 `page10.png` 前。工作台支持点击缩略图、使用
上一页和下一页按钮，或用 Page Up / Page Down 翻页。页面读取成功后才切换画布。

Ctrl+O 打开图片或工程，Ctrl+Shift+O 打开文件夹。Ctrl+S 保存到当前工程，Ctrl+Shift+S
另存为新工程。macOS 使用 Command。切换到另一份内容时，未保存的工程可先保存、取消切换，
或确认放弃更改。


## 本地检测

Windows 免安装包包含检测模型、OCR 模型、词表和 ONNX Runtime。源码构建把这些制品放入 `models/` 目录，可通过命令行指定检测模型。
当前 OnyxRT 需要 ONNX Runtime 1.32.0 或更新版本（C API 32）。已有 1.31.x 模型包时，
可保留模型和词表，只需更新原生运行库。命令行可用 `ORT_DYLIB_PATH` 指向新动态库。
[ONNX Runtime 发行版](https://github.com/microsoft/onnxruntime/releases/tag/v1.32.0)

```sh
cargo run -p mangarita -- --detect /path/to/page.png
```

模型检测的是文本区域，不是完整气泡轮廓。可以在「设置」页的「本地模型」区域直接选择包含 `text.onnx`、`ocr.onnx` 和
`ocr-vocab.json` 的目录，再点击「加载并保存」。如果没有找到模型或加载失败，
应用会打开设置并在模型字段旁显示错误；设置成功后会继续处理当前页。

打开新图片或切换到尚未处理的页面时会自动检测。检测框保存在应用缓存目录的
`detections.sqlite3`，按图片内容、检测模型和阈值复用；「重新检测本页」会刷新结果。

检测后可手动移动、拉角和添加框；图片缩放时框同步缩放，保存坐标始终使用原图像素。[画布操作](docs/canvas.md)

## OCR、翻译与导出

打开图片或切到尚未处理的页面时，应用会在本机检测文字并逐框执行 OCR。右侧列出本页
所有区域的识别结果，点击其中一条即可选中画布上的框并校对原文。检测漏框时，用画布
上方的「画框」工具补框，每个新框会自动识别。已经有标框和原文的工程会恢复已有结果。

在「设置」填写 DeepSeek 官方 API 密钥并点击「保存密钥」，或通过 `DEEPSEEK_API_KEY` 环境变量启动。保存的密钥明文写入本地配置目录的 `credentials.json`，清空后保存可以移除。
点击「翻译全部」后，才把当前页所有非空原文发送给 DeepSeek Flash。翻译后会自动回填，
可继续编辑译文、调整横排或竖排、保存工程，或导出 PNG。图片始终在本机处理。

- [翻译与回填](docs/translation-fill.md)
- [Workspace 分工](docs/workspace.md)

### 离屏场景预览

可通过 JSON 指定工程与编辑模式，不加载用户设置、密钥或检测模型，不发送远程请求：

```json
{
  "viewport": { "width": 1500, "height": 1000, "scale": 1 },
  "state": { "document": "translated.manga", "editing": false },
  "time_ms": 200
}
```

`document` 相对于场景文件；使用已保存的工程复现标框、译文和自动回填。运行 `cargo run -- --scenario preview.json --capture reports/preview.png`。未知字段会报错，时间由原生虚拟时钟注入。


## wgpu 工作台与开发循环

窗口、文字、图片、标框和离屏 UI 预览默认使用 wgpu。后台竖排复用 Pango / CoreText / DirectWrite 绑定，wgpu 合成原图、白底覆盖和文字并导出 PNG；当前应用不再启用 Skia。

单页自动隐藏页面栏，多页可点击工程名左侧的「收起页面」图标扩大画布。右侧 328px 校对栏显示各区域的识别结果和翻译状态。设置页采用可滚动的单列布局，依次显示本地模型和 DeepSeek 配置。缩略图和区域列表按可见行声明，缩略图按窗口解码并最多保留 64 张；原图和回填预览保留当前页。

```sh
cargo run -- --input /path/to/comic.manga
cargo run -- --scenario apps/reader/scenarios/home.json --capture reports/home.png
cargo run -- --scenario apps/reader/scenarios/settings.json --capture reports/settings.png
```

输出目录会自动创建。无 `document` 的场景不加载用户设置、密钥或模型；有 `document` 的场景只加载指定工程和后台回填。两者都不自动发送 AI 请求。

开发 profile 保留应用 opt-level 1、依赖 opt-level 2；应用只生成行号级调试信息，依赖不生成调试信息。需要完整变量调试时，将 `[profile.dev]` 的 `debug` 改为 `2`；若要调试依赖，再调整 `[profile.dev.package."*"]` 的 `debug`。首次切换 profile 会重建一批依赖，不能将它算作日常增量时间。

[本机验证与构建耗时](docs/wgpu-development.md)。Plico 在原图上叠加译文场景，缩放时重新渲染横排文字。竖排使用系统引擎生成的高分辨率文字图层。

[系统竖排与 GPU 合成](docs/native-typesetting.md)。原文与译文使用真正的多行缓冲，顶部对齐、自动折行，Enter 插入换行。共享后台任务位于 `manga-service`，`apps/reader` 是默认构建入口。Windows/macOS 的原生运行仍需在对应系统验收。

### Windows 交叉编译

Linux 上安装 Zig 与 `cargo-zigbuild` 后可生成 64 位 Windows GUI 程序：

```sh
cargo zigbuild --locked -p mangarita --target x86_64-pc-windows-gnu --release
# target/x86_64-pc-windows-gnu/release/mangarita.exe
```

发布目录还需放入 Windows 版 `models/onnxruntime.dll`、检测/OCR 模型和词表；交叉编译只能验证 PE 产物，最终安装包仍应在 Windows 真机执行启动、DirectWrite、wgpu 和推理验收。

Windows 上的 ONNX Runtime 还需要 [Microsoft Visual C++ x64 运行库](https://aka.ms/vc14/vc_redist.x64.exe)。

准备好 Windows x64 ONNX Runtime 1.32.0 或更新版本，并将其 `LICENSE` 和
`ThirdPartyNotices.txt` 放在 DLL 同一目录。Linux 上安装 Python 3.11 或更新版本后可生成免安装 ZIP：

```sh
./scripts/package-windows.sh 0.1.0 /path/to/onnxruntime.dll
# dist/Mangarita-0.1.0-windows-x64-portable.zip
```

打包时会检查 DLL 架构与版本。ZIP 包含运行库的许可证、第三方声明和可选的 `onnxruntime_providers_shared.dll`，并附带 `.sha256`。包内的 `portable.flag` 让设置、历史和缓存写到解压目录。保存的 DeepSeek 密钥位于 `data/credentials.json`。

### GitHub 发布

Release-plz 在 `main` 上准备版本 PR。合并后创建版本标签和 GitHub Release 草稿。
Actions 在 Windows 和 Ubuntu 24.04 上分别构建 x64 包，并用包内模型执行检测和 OCR。
两端构建通过后，工作流上传 Windows ZIP、Linux tar.gz 及各自的 SHA-256 文件，再公开发布。

在仓库设置中允许 GitHub Actions 创建 PR，并设置以下仓库变量：

- `MANGARITA_MODELS_URL` 指向可分发模型 ZIP 的 HTTPS 下载地址。ZIP 根目录包含
  `text.onnx`、`ocr.onnx` 和 `ocr-vocab.json`。
- `MANGARITA_MODELS_SHA256` 为模型 ZIP 的 SHA-256 值。

工作流可通过 `tag` 参数重试已有的 Release 草稿。Linux 包使用系统的 XDG 配置、数据和缓存目录。

## License

Copyright 2026 SunDoge and Mangarita contributors.

Mangarita is licensed under the [Apache License, Version 2.0](LICENSE).
Models, model weights and separately distributed native runtimes retain their own licenses and are
not relicensed by Mangarita.
