# wgpu 工作台与开发验证

工作台使用 Plico 0.11.0（提交 `fd96d981`）。`Workspace` 实现 `plico_tree::TreeView`，桌面入口使用 `run_tree`，后台任务使用 `plico_platform::background`，界面测试使用 `TreeTester`。

## 开发入口

```sh
cargo run --locked -- --input /path/to/comic.manga
cargo run --locked -- --detect /path/to/page.png
```

`--input` 可以打开图片、文件夹或工程。`--detect` 在命令行输出原图坐标的检测结果。运行库需要 ONNX Runtime C API 32 或更高版本，旧模型包可以保留模型和词表，单独更新动态库。可通过 `ORT_DYLIB_PATH` 指定库文件。

开发构建对应用和依赖分别使用优化等级 1 和 2。需要完整调试信息时，将 `Cargo.toml` 中 `[profile.dev]` 的 `debug` 改为 `2`。若要调试依赖，同步调整 `[profile.dev.package."*"]`。切换配置后的首次重建耗时应单独记录。

[离屏场景预览](preview.md) · [系统竖排与 GPU 合成](native-typesetting.md) · [打包与发布](release.md)

## 界面与渲染

### 本地模型

「从 ModelScope 下载」通过 Artim 的 ModelScope 后端拉取两个公开仓库的元数据。启动和打开漫画时不联网。只选一种模型会填入对应的路径，方便与本地文件搭配。两种都选时，后台先校验制品，再创建两个 ONNX 会话，均成功后才替换当前配置。

- 检测列表仅提供能接收置信度和 NMS 阈值的 YOLOX 导出，跳过存档用的 Tiny。默认置信度为 0.25，NMS 阈值为 0.65。
- 日文 OCR 和独立 JSON 词表由 `vocabulary_sha256` 配对。该值标识字符顺序，文件完整性由 Artim 校验。词表未单独发布或没有匹配项时，该 OCR 版本不会列出。
- 模型在应用数据目录的 `models/` 下按仓库保存。便携版使用 `data/models/`，移动时保留整个目录。刷新失败会保留已获取的列表，已下载的模型可离线重新加载。

### 工作台

- `plico-desktop` 只显式开启 `wgpu`、`dialogs`、`clipboard`，分别提供渲染、文件选择和剪贴板操作。横排文字和竖排图层通过场景叠加到原图，详见 [系统竖排与 wgpu 合成](native-typesetting.md)。
- 通用控件来自 `plico_ui::nova`。首页和设置页共用卡片和输入框，页面缩略图和 OCR 区域共用带内嵌焦点环的列表项。工具按钮保留可访问名称和悬停提示，未保存提示使用 `nova::dialog`。
- 浅色工作面使用 `#242338` 正文和 `#BB2551` 强调色。首页分镜保存在 `apps/reader/src/rooftop.svg`，操作图标由 `plico icons add` 从 Lucide 生成，清单和许可证与 `apps/reader/src/icons.rs` 一起保存。
- 单页隐藏页面栏，多页可收起 184px 页面栏。缩略图和区域列表均通过 `each` 虚拟化，缩略图按 `show_with_range` 返回的范围请求。画布底部显示预览模式、缩放比例和本页处理进度。
- 328px 校对栏提供原文、译文和回填方向。顶部的「添加框」可直接创建区域，页面处理、全局回填和会话用量可按需展开。
- 首页和设置页可独立截图，无需读取用户配置和密钥。
- 窗口通过 `Ui::open_files`、`Ui::pick_directory` 和 `Ui::save_file` 异步选择路径，文件读写交给后台任务。

## Nova 验证

在仓库根目录运行以下检查。GPU 测试需要可用的 wgpu 适配器。

```sh
cargo test --locked -p mangarita --lib canvas_tests::nova
cargo test --locked -p manga-typeset -- --ignored
plico icons check --output apps/reader/src/icons.rs
```

`TreeTester` 在 1120×720 下验证工具栏命中、OCR 列表滚动区域与校对操作的边界、添加和删除手动框、设置字段隔离、密钥隐私和未保存弹窗。场景截图不读取用户的环境密钥。原生窗口通过 Xvfb 和 Lavapipe 验证本地模型自动识别、窗口缩放、切换设置与取消打开文档。Intel Vulkan 用于离屏渲染和合成检查。远端翻译通过协议模拟和已翻译工程验证回填。

## Plico 0.10.1 验证

在 Linux 的 Xvfb 和 Lavapipe 环境中运行原生 X11 窗口，检查 1120×720 工作台及设置页滚动。文件对话框使用模拟回复测试打开中文路径及取消保存后中止切换工程的行为。

## 早期 winit 验证记录

Linux 本机，Intel Core Ultra 9 285K，24 个逻辑 CPU。GPU 质量验证固定 Intel Vulkan ICD，使用同一份已有翻译工程，成功输出 1440×900 和 1120×720 的离屏图，检查中文、图片、标框与校对编辑框。没有在本轮调用远程 AI API。

会话无桌面 DISPLAY/Wayland。Xvfb 缺少 DRI3，Intel Vulkan 无法向该测试窗口呈现；这是此次环境限制，不能声称已完成硬件 GPU 窗口验收。改用 Lavapipe 验证真实 winit 窗口，日志确认 Vulkan / CPU adapter 和 `pango-wgpu`。真实滚轮将画布从 53% 放大到 72%，点击适应恢复到 53%。闲置 4 秒采样没有增加进程 CPU tick，RSS 约 353 MiB；软件 Vulkan 的内存与性能不能代表硬件 GPU。

工作区测试覆盖领域模型、AI 协议 mock、推理辅助逻辑、排版和 UI。新增回归验证 1120×720 两个编辑框同时可见、原文修改使旧译文失效、输入框 ID 保持，以及 1000 区域的可见行虚拟化和分组展开状态。检查命令：

```sh
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
# 在 Plico checkout 中使用开发 CLI 格式化本项目：
plico -C /path/to/mangarita fmt --check
```

## 开发构建耗时

以下记录来自首次 wgpu 接入阶段，当时后台合成仍依赖 Skia；改用系统文字后的依赖图已不同，不将这些数字宣称为新管线的准确构建耗时。

本机实时开发环境的墙钟体验测量，不是隔离机器的编译器基准。启用现有 mbx；不清空 target、系统缓存或共享缓存。每组先完成构建预热，再串行测三次。UI 修改为首页标题的不同字符串；领域修改为向 `manga-core` 追加不同值的公开常量，以触发下游失效。测后恢复全部探针修改并重新构建，未将探针留在业务代码里。

| 配置/轮次 | UI 文案修改，中位数 | 领域 crate 修改，中位数 | 无改动 |
|---|---:|---:|---:|
| 原 profile，完整 debug info | 4.76 s | 5.79 s | 0.22–0.24 s |
| 行号级应用 debug、依赖不含 debug，第一轮 | 2.69 s | 不采用混合数据 | 0.25–0.38 s |
| 同 profile，最终代码第二轮 | 4.61 s | 3.27 s | 0.22 s |

最终轮 UI 三次为 4.61 / 4.24 / 4.73 秒；领域三次为 3.84 / 3.27 / 3.15 秒。第一轮领域测试的一次 8.66 秒实际重编译了 Plico 框架：同时有其他开发者修改其工作副本，不能归入纯领域修改。UI 两轮也有明显波动，因此不能承诺每次都是 2.7 秒，也不能把两轮差异直接归因于某个渲染后端。

旧 Skia 窗口配置在此次环境的首次构建为 47.91 秒，其中 mbx 命中 443 次，并非冷编译。切换行号级 profile 的一次性预热为 36.64 秒，也不是日常编辑成本。没有进行冷编译、发布优化或 C# 构建对比。

目前判断：这个规模的应用，小改 UI 等几秒已经可以用于普通编译重启开发；跨框架改动仍会放大等待时间，并没有达到脚本式/热重载反馈速度。后续应继续记录真实任务中的构建分布，而不是只看无改动的 0.22 秒或一次最快值。

截图、日志与原始测量 JSON 保存在本地 reports，不作为源码提交，也不作为本文依赖。
