# Third-party notices

## 不包含第三方引擎/权重

**EnginePK 0.2.0 的源码仓库、`dist/` 与发布压缩包均不再包含任何中国象棋引擎可执行文件、NNUE 权重或开局库。** 本项目不内置、下载或自动安装引擎。

用户可以通过窗口或 `enginepk init --engine` 登记自己合法取得的 UCI 引擎。此类引擎是独立可执行程序，仅在运行时经标准 UCI 管道与本软件通信；不链接进本软件，也不由本软件再分发。每个引擎及其权重/开局库受其自身许可证约束（例如 Pikafish 采用 GPL-3.0 并另有 NNUE 权重协议，项目主页 <https://github.com/official-pikafish/Pikafish>；若用户自行添加须自行遵守其许可证）。本仓库不为用户自备的引擎提供任何授权或保证。

## 测试用例参考

`tests/xiangqi_rules.rs` 中的循环分类场景参考了 `yingwang/chinese_chess` 项目公开的 `tests/repetition-cases.json`（MIT License），并适配为本项目的棋盘/裁决接口；本项目不包含该项目的代码或资源文件。参考：<https://github.com/yingwang/chinese_chess>

```text
MIT License

Copyright (c) 2026 Ying Wang

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Rust crates

构建时使用的 crates 列表与版本由 `Cargo.lock` 固定，各 crate 遵循其自身 LICENSE（MIT/Apache-2.0/BSD 等）。主要直接依赖：`eframe`/`egui`（MIT OR Apache-2.0）、`clap`（MIT OR Apache-2.0）、`serde`/`serde_json`（MIT OR Apache-2.0）、`chrono`（MIT OR Apache-2.0）、`anyhow`（MIT OR Apache-2.0）、`rfd`（MIT，原生文件/文件夹对话框）、`ureq`（MIT OR Apache-2.0，纯 HTTP 客户端，用于请求中国象棋云库公开 API）、`png`（MIT OR Apache-2.0，仅用于把内嵌的品牌图标 PNG 解码为 RGBA）、`rusqlite` / `libsqlite3-sys`（MIT，bundled SQLite 公共领域，用于读取 XQB/OBK 开局库）。各 crate 的完整许可证随其源码分发，未在此逐一复制。

## 开局库格式参考

XQB 局面键的解码规则依据公开的 `fisherfan/xqbook`（<https://github.com/fisherfan/xqbook>）README 与参考实现；OBK `bhobk` 表的字段和兼容 Zobrist 表（`src/opening/obk_zobrist.rs`）参考公开的 `VinXiangQi` 项目 `OpenBookUtils.cs`（<https://github.com/qq_33953467/VinXiangQi>）以及公开的兵河/鹏飞开局库说明。本项目只读取用户自行提供的开局库文件，不内置或再分发任何开局库数据；XQB/OBK 为其各自作者/软件维护者的格式，本项目不声称得到其官方认可。

## 中国象棋云库

窗口“云库不平衡局面”功能通过公开 HTTP 接口 `http://www.chessdb.cn/chessdb.php` 查询局面分数与最佳着法（仅发送局面 FEN）。云库服务、数据及其内容归中国象棋云库及其维护者所有；本软件不打包云库数据，也不代表云库方作出任何保证。网络不可用或云库改变接口时该功能可能失败，但不影响本地引擎对战与棋谱功能。

## 天天象棋规则参考

“天天象棋规则（简化）”的文字依据来自腾讯公开的客服 FAQ 与“象棋棋规/棋例说明”页面（`xiangqi.qq.com`、`kf.qq.com`、`image.qqchess.qq.com`），以及皮卡鱼 Wiki 对 `SkyRule`（原 `TiantianRule`）的说明。本项目只参考公开规则文字，实现为独立的确定性简化裁决器，不包含腾讯/天天象棋的代码、图像或数据，也不代表腾讯官方；规则名称/商标仅用于说明兼容目标。
