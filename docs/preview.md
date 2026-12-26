# 原生内容画布预览

在仓库根目录运行以下命令可以生成离屏截图。场景预览不读取用户设置、密钥或检测模型，也不会发送远程请求。

```sh
cargo run --locked -- --scenario apps/reader/scenarios/home.json --capture reports/home.png
cargo run --locked -- --scenario apps/reader/scenarios/settings.json --capture reports/settings.png
```

要复现工程里的标框和译文，可将以下内容保存为 `preview.json`。`document` 路径相对于场景文件。

```json
{
  "viewport": { "width": 1500, "height": 1000, "scale": 1 },
  "state": { "document": "translated.manga", "editing": false },
  "time_ms": 200
}
```

```sh
cargo run --locked -- --scenario preview.json --capture reports/preview.png
```

## 测试画布

工作台用 `plico_tree::widgets::hosted` 将 `ImageCanvas` 挂到组件树上。画布实例由工作台持有，使用稳定的 `manga-canvas` 键。场景截图使用 `PreviewScenario::render_tree`，由 Plico 传入虚拟时钟。

```rust,ignore
scenario.render_tree(move |_| app)?.write_png(output)?;
```

脚本可以定位 Plico 控件。测试原生画布交互时，用 `TreeTester` 获取「漫画画布」的边界，向对应位置发送指针事件，再调用 `FrameSource::poll_async` 和 `TreeTester::frame` 同步选区与校对栏。示例见 `hosted_canvas_routes_pointer_and_zoom_through_the_tree`。
