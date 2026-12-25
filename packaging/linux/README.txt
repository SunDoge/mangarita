Mangarita Linux x64
==================

1. 在 Ubuntu 24.04 或兼容环境解压完整目录。
2. 确认系统已安装 Pango、Fontconfig、Vulkan 加载器和可用的 GPU 驱动。
3. 双击 mangarita 或从终端运行 ./mangarita。
4. 打开漫画图片，应用会用随包附带的模型在本机检测和识别文字。
5. 在设置填入 DeepSeek API 密钥，返回工作台点击“翻译全部”。

应用通过 XDG 目录保存设置、数据和缓存。默认分别位于
~/.config/mangarita、~/.local/share/mangarita 和 ~/.cache/mangarita。
运行库和模型的位置相对于可执行文件解析。

Mangarita 自身使用 Apache License 2.0，许可与版权声明见 LICENSE 和 NOTICE。
随包附带的文字检测模型和 OCR 模型使用 Manga109-s 数据集训练。
数据集来源及使用条款：https://manga109.github.io/manga109-project-website/en/
