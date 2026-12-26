# 项目边界

Mangarita 是 Plico 的 Apache-2.0 开源示范应用。模型是独立制品，不属于本源码仓库，
也不适用 Mangarita 的许可证。公开代码不依赖任何训练仓库才能编译。

应用包不包含模型或词表。ModelScope 提供的文字检测模型和 OCR 模型使用 Manga109-s 的图片和标注训练。检测模型还使用
从同一数据集生成的合成训练页。单独分发权重时应保留这项来源声明，并记录所发布权重及其上游权重的许可。
[Manga109-s 使用条款](https://manga109.github.io/manga109-project-website/en/)

OCR 的训练记录显示，视觉主干从 timm 发布的 RepViT-M0.9 450-epoch 权重初始化，
解码器从早期使用 RepViT-M0.6 300-epoch 权重训练的 OCR 模型迁移。
[RepViT 项目](https://github.com/THU-MIG/RepViT) · [M0.9 权重许可](https://huggingface.co/timm/repvit_m0_9.dist_450e_in1k)

## Plico showcase

作为 Plico 的宣传项目，Mangarita 优先沉淀可复用的 GUI 能力到 Plico，并在应用中验证：

- 多栏桌面工作台、虚拟化列表和响应式窄窗口布局；
- wgpu 图片画布、缩放平移、选框编辑与 GPU 合成；
- 系统文字输入、CJK 竖排、字体回退和高分辨率导出；
- 后台推理任务、进度、取消、错误恢复和跨帧状态；
- JSON recipe、注入时钟、离屏截图和确定性交互测试；
- Windows、macOS 和 Linux 桌面宿主与发布验证。

密码、模型训练业务和数据集能力不会为了展示而下沉到 Plico；只有与具体漫画业务无关、可被其他
Rust GUI 应用复用的部分进入框架。
