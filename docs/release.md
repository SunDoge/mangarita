# 打包与发布

## Linux 一次构建 Windows 和 macOS

在 x86_64 Linux 上使用仓库根目录的 [Anvix 规则](../BUILD.ts)。本地验证使用 Anvix 0.5.0、Zig 0.17.1、cargo-zigbuild 0.24.1、Python 3.13 和 macOS 15.4 SDK。将可用的 macOS SDK 放在仓库外，设置 `SDKROOT` 指向包含 `usr/lib/libobjc.tbd` 和 `System/Library/Frameworks` 的目录。

打包无需准备模型和词表。首次识别前，从「设置 → 本地模型」下载或选择本地目录。Anvix 会下载并校验各平台的 ONNX Runtime 1.32.0 和 Linux x64 签名工具 rcodesign 0.29.0。只会打包明确列出的文件。

```sh
rustup target add x86_64-pc-windows-gnu aarch64-apple-darwin
export SDKROOT=/path/to/MacOSX15.4.sdk
anvix package --zig --target x86_64-pc-windows-gnu,aarch64-apple-darwin :release
```

只构建一个平台时，`--target` 后保留对应的目标即可。只构建 Windows 无需 macOS SDK。只编译程序可以执行 `anvix build --release --zig --target aarch64-apple-darwin :mangarita`。

版本号来自根目录 `Cargo.toml`。例如 0.1.0 会在 `dist/` 中生成以下两个 ZIP 和各自的 SHA-256 文件。

- `Mangarita-0.1.0-windows-x64-portable.zip` 包含便携标记、ONNX Runtime DLL 与许可。Windows 需要安装 Microsoft Visual C++ x64 运行库。
- `Mangarita-0.1.0-macos-arm64.zip` 包含适用于 macOS 14 及以上 Apple Silicon 的 `Mangarita.app`。动态库位于 `Contents/Frameworks`。使用本地临时签名（ad hoc），未经 Developer ID 签名和公证，下载后可能被 Gatekeeper 拦截。

```sh
(cd dist && sha256sum -c Mangarita-0.1.0-{windows-x64-portable,macos-arm64}.zip.sha256)
```

发布前在两种目标系统上分别启动应用，确认首次使用时能下载模型，再打开图片验证检测和 OCR。在 Mac 上另执行 `codesign --verify --deep --strict Mangarita.app`。此本地流程不上传或发布产物。

## 使用本地 DLL 单独打包 Windows

在 Linux 上安装 Zig、`cargo-zigbuild` 和 Python 3.11 或更高版本。将 Windows x64 版 ONNX Runtime 1.32.0 或更高版本的 `onnxruntime.dll`、`LICENSE` 和 `ThirdPartyNotices.txt` 放在同一目录。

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

[Release 工作流](../.github/workflows/release.yml) 使用 [Release-plz 配置](../release-plz.toml)。推送到 `main` 时，Release-plz 创建或更新版本 PR。合并版本 PR 后，Release-plz 创建版本标签和 GitHub Release 草稿。请在仓库 **Settings → Actions → General → Workflow permissions** 启用 **Allow GitHub Actions to create and approve pull requests**。如果仓库使用专用机器人，可配置具备仓库内容和 PR 写权限的 `RELEASE_PLZ_TOKEN` 用于版本 PR。

### 手动触发

进入 **Actions → Release → Run workflow**，选择 `main`。除重试外，`tag` 留空。

| mode | 行为 |
| --- | --- |
| `package`（默认） | 打包所选提交，在运行页面提供三个 Actions 产物，不创建标签或发布版本。 |
| `release-pr` | 创建或更新版本 PR。 |
| `release` | 跳过版本 PR 检查，用当前 Cargo 版本创建草稿，构建成功后公开发布。请先确认版本号尚未发布。 |
| `retry` | 填写已有草稿的标签（如 `v0.1.0`），检出该标签指向的提交，重新打包并发布。不能覆盖已发布版本。 |

在仓库根目录也可执行以下命令进行试打包。

```sh
gh workflow run release.yml --ref main -f mode=package
```

三个任务都运行于 Ubuntu 24.04。Linux x64 任务检查主程序与 ONNX Runtime C API 32。Windows x64 和 macOS ARM64 任务通过 Anvix 和 Zig 交叉编译，校验 ZIP 内容、架构与运行库。macOS 任务会从 joseluisq/macosx-sdks 下载固定校验和的 macOS 15.4 SDK，使用临时签名。工具下载地址与哈希见 [安装脚本](../scripts/ci-cross-tools.sh)。

发布任务仅在三个任务都成功后执行。它会核对标签、构建提交和校验和，上传三个包和三个 SHA-256 文件，再公开草稿。若构建失败，修复运行环境后可用 `retry` 重试。修改源码时需使用新版本，因为重试始终构建原标签的提交。
