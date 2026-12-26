Mangarita Windows 免安装版
=========================

1. 解压完整目录，不要只复制 mangarita.exe。
2. 双击 mangarita.exe 启动。
3. 打开漫画图片后，会使用随包附带的 ONNX Runtime 和模型在本机检测并识别。
4. 在右侧校对原文，漏识别的位置可以在图片上画框补充。
5. 在“设置 → 翻译服务 → 添加服务商”选择预设或自定义接口，填写密钥，选择或输入模型 ID，点击“添加”。通过列表开关启用或停用服务商。
6. 返回工作台，选择已启用的服务商，点击“翻译全部”。

ONNX Runtime 需要 Microsoft Visual C++ x64 运行库。若系统尚未安装，可从微软下载：
https://aka.ms/vc14/vc_redist.x64.exe

portable.flag 会让设置、历史记录和缓存保存在程序目录的 data/ 与 cache/ 下。
包内的模型、OCR 词表和 ONNX Runtime 会保存为相对于程序目录的路径。移动时请保留整包的目录结构。
如需更换模型，在“设置 → 本地模型 → 从 ModelScope 下载”选择“下载并使用”。
新模型和配套的独立词表保存在 data/models/ 下，可离线使用。
包外文件使用绝对路径。旧设置保存的包内绝对路径可在原位置重新加载并保存，转换为相对路径。
服务商配置及密钥以明文写入 data/credentials.json。
缓存目录中的 detections.sqlite3 保存本地检测框。删除整个目录即可移除程序及本地数据。

Mangarita 自身使用 Apache License 2.0，许可与版权声明见 LICENSE 和 NOTICE。
models 目录中的模型及原生运行库保留各自的许可证。
随包附带的文字检测模型和 OCR 模型使用 Manga109-s 数据集训练。
数据集来源及使用条款：https://manga109.github.io/manga109-project-website/en/

若 Windows 安全机制阻止运行，请核对发布页提供的 SHA-256。首次公开发布前，
建议为 mangarita.exe 添加代码签名。
