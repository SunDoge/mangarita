# 打包与发布

## Windows 免安装包

在 Linux 上安装 Zig、`cargo-zigbuild` 和 Python 3.11 或更高版本。在仓库根目录的 `models/` 中准备 `text.onnx`、`ocr.onnx` 和 `ocr-vocab.json`。将 Windows x64 版 ONNX Runtime 1.32.0 或更高版本的 `onnxruntime.dll`、`LICENSE` 和 `ThirdPartyNotices.txt` 放在同一目录。

```sh
./scripts/package-windows.sh 0.1.0 /path/to/onnxruntime.dll
```

脚本交叉编译应用、检查 DLL 架构与版本，并生成 `dist/Mangarita-0.1.0-windows-x64-portable.zip` 和对应的 `.sha256` 文件。包内包含运行库许可、第三方声明和可选的 `onnxruntime_providers_shared.dll`。

只需验证交叉编译时，可以单独运行以下命令。

```sh
cargo zigbuild --locked -p mangarita --target x86_64-pc-windows-gnu --release
```

在 Windows 上验证启动、DirectWrite、wgpu 和推理。运行 ONNX Runtime 需要 [Microsoft Visual C++ x64 运行库](https://aka.ms/vc14/vc_redist.x64.exe)。`portable.flag` 会让设置、历史和缓存保存在解压目录里，保存的服务商配置及密钥位于 `data/credentials.json`。分发时使用新生成的 ZIP，避免带上个人数据。

## GitHub 发布

在仓库设置中允许 GitHub Actions 创建 PR，并配置两个仓库变量。

- `MANGARITA_MODELS_URL` 指向可分发的模型 ZIP 的 HTTPS 地址。ZIP 根目录应包含上述三个模型和词表文件。
- `MANGARITA_MODELS_SHA256` 是该 ZIP 的 SHA-256 校验值。

[发布工作流](../.github/workflows/release.yml) 通过 Release-plz 在 `main` 上准备版本 PR。合并后创建标签和 GitHub Release 草稿。Windows 和 Ubuntu 24.04 分别构建 x64 包，使用包内模型执行检测和 OCR。两端通过后，工作流上传 Windows ZIP、Linux tar.gz 及各自的 SHA-256 文件并公开发布。可通过 `tag` 参数重试已有草稿。
