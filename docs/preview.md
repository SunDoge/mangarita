# 原生内容画布预览

工作台用 `plico_tree::widgets::hosted` 将 `ImageCanvas` 挂到组件树上。画布实例由工作台持有，使用稳定的 `manga-canvas` 键。场景截图使用 `PreviewScenario::render_tree`，由 Plico 传入虚拟时钟。

```rust,ignore
scenario.render_tree(move |_| app)?.write_png(output)?;
```

脚本可以定位 Plico 控件。测试原生画布交互时，用 `TreeTester` 获取「漫画画布」的边界，向对应位置发送指针事件，再调用 `FrameSource::poll_async` 和 `TreeTester::frame` 同步选区与校对栏。示例见 `hosted_canvas_routes_pointer_and_zoom_through_the_tree`。
