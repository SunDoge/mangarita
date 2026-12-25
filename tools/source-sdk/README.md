# Mangarita 漫画源 SDK

这是独立的 Rust 库和命令行工具。Tyle 插件返回漫画元数据和按阅读顺序排列的图片 URL。构建与运行都不需要阅读器、OCR 模型、图形环境或本地 Tyle 仓库。

## 开始

在 `tools/source-sdk` 目录下执行以下命令。首次构建需要下载依赖，之后编辑插件直接运行二进制即可。

```sh
cargo build --locked
cli=./target/debug/manga-source
"$cli" init my-source
"$cli" check my-source
"$cli" test my-source
"$cli" search my-source "Moon Train" --page 1
"$cli" detail my-source 1
"$cli" chapters my-source 1
"$cli" pages my-source ch1
```

`init` 创建新目录，已有目录不会被覆盖。修改生成的 `plugin.toml` 中的 ID、名称、版本和域名。示例使用保留域名和虚构数据。入口见 [main.tyl](examples/demo/main.tyl)。

`check` 校验清单、编译脚本并检查四个导出签名，不运行入口。`test` 始终使用 [fixtures.json](examples/demo/fixtures.json) 中的 URL 到 UTF-8 正文映射，按 [cases.json](examples/demo/cases.json) 逐项比较完整 JSON。缺少映射时直接失败，不回退到网络。数组顺序参与比较。标准输出是 JSON，诊断信息写入标准错误，失败退出码非零。

## API 1

每个插件包含一个 `main.tyl`。类型由 Rust 宿主生成，脚本无需再声明。ID 为非空字符串，跨源保存时应同时记录插件 ID。

| 必须导出的函数 | 成功结果 |
| --- | --- |
| `pub fn search(query: str, page: i64) -> Result<SearchPage, str>` | `SearchPage { items: Vec<Gallery>, has_more: bool }`，页码从 1 开始 |
| `pub fn detail(id: str) -> Result<Detail, str>` | `Detail { gallery: Gallery, description: str }`，ID 与请求一致 |
| `pub fn chapters(id: str) -> Result<Vec<Chapter>, str>` | 传入作品 ID，返回 `Chapter { id: str, title: str }` 列表 |
| `pub fn pages(id: str) -> Result<Vec<Page>, str>` | 传入章节 ID，返回 `Page { url: str }` 列表 |

`Gallery { id: str, title: str, cover: str }` 的封面和每张图片都需要绝对 HTTPS 地址。搜索结果和章节列表内的 ID 必须唯一。

| 宿主函数 | 行为 |
| --- | --- |
| `http_get(url: str) -> Result<str, str>` | 异步获取 UTF-8 正文，脚本使用 `?` 传播错误 |
| `url_encode(value: str) -> str` | 表单查询参数编码，空格编码为 `+` |
| `url_join(base: str, path: str) -> Result<str, str>` | 解析相对地址，实际请求及图片输出时仍会校验域名 |
| `select(html: str, css: str, attr: str) -> Result<Vec<str>, str>` | 按 DOM 顺序提取属性，缺属性返回空字符串，attr 为空则提取文本 |

JSON 使用 Tyle 自带的 `json::decode(Type, body)`。脚本可先定义站点数据结构，再转换为 SDK 的结构体。

## 联网与边界

四个查询命令默认读本地映射。真实源需要在清单 `hosts` 中声明所有 API 和图片域名，查询时另外授权本次允许请求的域名，例如

```sh
"$cli" --allow-host api.example.org,cdn.example.org search my-source "Moon Train"
```

只允许精确域名、HTTPS 默认端口和 GET，不跟随重定向。无任意请求头、Cookie、持久化存储或图片下载。返回的图片 URL 仅对照清单检查，阅读器后续下载时仍须独立授权和校验。不要把密钥放进 URL、测试数据或脚本。

单次调用预算为 100 万 fuel，单次 HTTP 超时 10 秒，正文最多 512 KiB。整个异步调用使用 20 秒的协作式超时。宿主解析、编译和 VM 同进程，超时无法抢占同步代码，域名授权也不检查 DNS 解析到的网络范围。目前仅用于开发和测试可信插件。

## Rust 接入

在带计时器的 Tokio 运行时内调用。可复用已编译的 Source，每次调用独立执行，丢弃 future 可以取消等待中的请求。

```rust
use manga_source::{Access, Output, Request, Source};
use std::path::Path;

async fn lookup() -> Result<(), manga_source::Error> {
    let dir = Path::new("examples/demo");
    let source = Source::load(dir, Access::fixtures(&dir.join("fixtures.json"))?)?;
    let query = Request::Search { query: "Moon Train".into(), page: 1 };
    if let Output::Search(page) = source.run(query).await? {
        for item in page.items {
            println!("{}", item.title);
        }
    }
    Ok(())
}
```

运行 `cargo test --locked` 验证脚手架、导出契约、离线数据、权限边界和错误退出码。
