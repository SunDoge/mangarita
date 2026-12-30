# OCR、翻译与回填

1. 打开一页图片，本地 ONNX 检测模型生成标框，本地 OCR 逐框识别。
2. 右侧按区域列出原文。点击一条结果可选中对应的框、查看完整原文并校对。手动画框或调整框后，自动 OCR 对应区域。
3. 在工作台选择服务商，点击「翻译全部」，应用会将当前页的非空原文发给该服务商。
4. 译文按区域 ID 回填。可在校对栏修改译文或指定横竖排，并保存工程或导出 PNG。

翻译分批发送文本和同页原文参考。应用校验返回 ID 与版本，避免将旧译文套到已编辑的框。
打开图片、翻页、检测和 OCR 都在本机执行。翻译请求只包含文字。

## 翻译服务商

在「设置 → 翻译服务」点击「添加服务商」，选择一项后填写 API 密钥，确认模型 ID，点击「添加」。新服务商默认启用，首个服务商会自动选中。

| 入口 | 适用情况 | 模型选择 |
| --- | --- | --- |
| [DeepSeek](https://api-docs.deepseek.com/api/list-models/) | 使用 DeepSeek 官方密钥 | 默认用 `deepseek-flash`，填入密钥后点「模型列表」获取当前可用模型，也可点刷新图标更新 |
| [OpenRouter](https://openrouter.ai/docs/api/api-reference/models/list-all-models-and-their-properties) | 从一个账号使用多家模型 | 自动加载公开目录，模型 ID 包含供应商前缀，例如 `deepseek/deepseek-v4-flash` |
| [OpenAI](https://developers.openai.com/api/reference/resources/models/methods/list) 或 [Anthropic](https://platform.claude.com/docs/en/api/models/list) | 直连相应的官方服务 | 已预填地址和模型，填入密钥后可点「获取模型」 |
| OpenAI 兼容或 Anthropic 兼容 | 第三方网关或本地服务 | 按服务商说明选择 Chat Completions 或 Messages，填写名称、地址及模型 ID |

在「模型 ID」里输入部分名称即可补全，用方向键和回车选中，也可点「模型列表」浏览。获取列表只查询模型目录，不发送漫画或 OCR 文本。列表不可用时可手填 ID。OpenRouter 的公开列表无需密钥，翻译仍需密钥。

如果网关要求额外的 HTTP 请求头，点击「添加请求头」，分别填写名称和值。例如名称填 `X-Project`，值填服务商提供的项目 ID。可添加多行，点击行末的删除图标移除。请求头随该服务商的模型列表查询和翻译请求一起发送。获取模型时使用当前表单内容，无需先保存。

请求头名称不区分大小写，不能重复。值为单行可打印 ASCII 文本，按填写的固定值发送，不会自动生成会话 ID。请继续在「API 密钥」中填写认证密钥，`Authorization`、`x-api-key`、`anthropic-version` 和连接控制字段等由应用管理。

自定义地址可包含网关前缀，例如 `https://example.com/gateway/v1`，也可粘贴完整请求地址。请使用可信的 HTTPS 服务。本地免鉴权服务可填写 `http://127.0.0.1:1234/v1` 并留空密钥。首次运行前设置 `DEEPSEEK_API_KEY` 可以直接使用 DeepSeek，环境密钥仅用于没有已填密钥的 DeepSeek 官方地址。

- 设置页列出所有配置。用每行右侧的开关控制是否启用，停用会保留模型和密钥。同一家服务可用不同名称保存多份配置。
- 在工作台「翻译全部」旁选择服务商。下拉菜单只显示已启用的服务商，重启后会保留选择。新增其他服务商不会改变当前选择。
- 停用或删除当前服务商后，需要在工作台重新选择，已有译文会保留。全部停用时，点击「启用服务商」即可返回设置。
- 点击对应行的「编辑」可更改名称、密钥和模型。更换类型或修改自定义地址时需重新填写密钥和请求头。点击「取消」或按 Escape 放弃编辑。
- 点击对应行的删除图标并确认可移除该服务商及其密钥。仅移除密钥时，清空密钥框后保存即可。

服务商配置、请求头和手动填写的密钥以明文保存在本地 `credentials.json`，不会写入 `.manga` 工程。旧版单密钥文件不会自动迁移，使用新版时请重新配置。

## 回填

预览和导出使用同一套排版。横排居中换行，竖排从右向左换列。字号按画幅和区域空间调整。
工作台使用 Plico 的场景叠层，在原图上单独绘制译文。横排保留字形并按画布缩放重新光栅化，竖排使用系统排版生成独立的高分辨率文字层。导出 PNG 时合成为原图分辨率的图片。
回填使用白底覆盖原文，彩色背景需要校对。

```sh
cargo test --locked --workspace
cargo run -p manga-typeset --example compose -- --project comic.manga --output translated.png
```
