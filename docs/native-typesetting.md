# 系统竖排与 wgpu 合成

本轮采用“系统引擎排字，wgpu 合成”的方案。去掉 Skia 并不意味着重新实现字体系统：Skrifa/Harfrust 手动轮廓方案曾作本机实验，但没有作为应用默认实现保留。

## 管线

1. worker 拥有 `manga_typeset::Compositor`，首次使用时创建 GPU renderer 和 `plico_text::vertical::Engine`。
2. 系统引擎处理字体选择与回退、竖排字形、混排方向和换行，输出透明背景的文字图像。
3. 应用根据文本框可用尺寸逐步减小字号，选择完整容纳的结果；只裁掉透明的外边距，不改变系统排好的字形位置。
4. wgpu 将原图、白底覆盖、文字图像按原图坐标合成，导出 PNG 时读回 RGBA。
5. worker 复用设备与管线，原生对象不跨线程；每次作业后释放旧页面的 GPU 图片、临时 mask 和 readback 缓冲。文字引擎自己的缓存保持有界。

普通依赖图已无 `plico-skia`、`skia-safe`、`skia-bindings`。Pango、CoreText、DirectWrite 是系统库；本轮不声称整个应用“纯 Rust”。

## 平台能力与验收

| 平台 | 竖排实现 | 当前验证 |
|---|---|---|
| Linux | Pango gravity + Cairo，原生处理 vertical-rl 与混排方向；使用已有有界文字缓存 | 本机单元测试、硬件 Vulkan 合成、应用截图 |
| macOS | CoreText vertical forms + CTFramesetter RightToLeft；用 visible string range 判断是否完整容纳 | aarch64-apple-darwin 编译/Clippy；尚无实机视觉验收 |
| Windows | DirectWrite top-to-bottom reading + right-to-left flow；IDWriteTextRenderer1 接收方向，IDWriteTextAnalyzer2 生成方向变换 | x86_64-pc-windows-gnu 编译/Clippy；尚无实机视觉验收 |

共有 Request 显式包含原文、字体、字号、框尺寸、缩放、字重和颜色。共有 Bitmap 只包含自有像素和 `fits`；`missing_glyphs` 是可选值，未获得报告的平台不伪造零缺字。非法尺寸、过量分配和系统错误都返回诊断。

系统回退与排版在不同 OS 上可能不同。若要求跨平台导出一致，需要指定并安装同一字体，同时验收各系统的换行结果；不会为追求一致而默认绕过系统引擎。

## 输出与回归

使用已有的 1654×1170、9 区域译文工程，本机成功严格合成全部区域，包括中文、换行、标点和拉丁混排。Intel Vulkan 的一次手动重复实验：初始化约 31 ms，首个作业约 443 ms，后两个作业约 54 / 48 ms。包含读图、系统文字处理、GPU 合成和读回，不含最终 PNG 编码；不是与其他后端的严格性能排名。

```sh
cargo run -p manga-typeset --example compose -- \
  --project /path/to/comic.manga --output /path/to/translated.png --repeat 3
```

CPU 的文字/数据测试随 workspace 运行；需要 GPU 的半成功预览和透明度像素断言明确标记 ignored，本机显式运行：

```sh
cargo test -p manga-typeset -- --include-ignored
```

工作台通过 `preview_overlay` 生成独立的译文场景，使用 `ImageCanvasState::set_scene_overlay` 叠加在原图上。横排字形随缩放重新渲染，竖排文字图层的清晰度受栅格化分辨率限制。
