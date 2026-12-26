Mangarita Linux x64
==================

1. 在 Ubuntu 24.04 或兼容环境解压完整目录。
2. 确认系统已安装 Pango、Fontconfig、Vulkan 加载器和可用的 GPU 驱动。
3. 双击 mangarita 或从终端运行 ./mangarita。
4. 首次识别前，在“设置 → 本地模型 → 从 ModelScope 下载”中选择检测和 OCR 模型，点击“下载并使用”。也可选择本地模型目录。
5. 打开漫画图片，再在“设置 → 翻译服务 → 添加服务商”选择预设或自定义接口，填写密钥，选择或输入模型 ID，点击“添加”。通过列表开关启用或停用服务商。
6. 返回工作台，选择已启用的服务商，点击“翻译全部”。

应用通过 XDG 目录保存设置、数据和缓存。默认分别位于
~/.config/mangarita、~/.local/share/mangarita 和 ~/.cache/mangarita。
服务商配置及密钥以明文写入配置目录的 credentials.json。
运行库位于可执行文件旁的 models/ 目录。
新模型和配套的独立词表保存在数据目录的 models/ 下，可离线使用。

Mangarita 自身使用 Apache License 2.0，许可与版权声明见 LICENSE 和 NOTICE。
ModelScope 提供的文字检测模型和 OCR 模型使用 Manga109-s 数据集训练。
数据集来源及使用条款：https://manga109.github.io/manga109-project-website/en/
