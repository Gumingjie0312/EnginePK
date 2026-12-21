# 更新日志 / Changelog

## 未发布

- **引擎日志开关**：新增 `GameConfig.engine_logs`（默认 `true`）。可在「对战」设置或「引擎日志与诊断」模块勾选“记录引擎日志”（对局中禁用，下一场新对局起生效），CLI 增加 `--no-engine-logs`。关闭后新对局不会创建 `logs/`、引擎原始日志或 `logs/crashes/` 崩溃诊断文件。
- **测试**：85 项通过、2 项联网忽略；新增关闭日志（含崩溃场景）不落盘、`--no-engine-logs` 覆盖及默认值测试。

## 1.1.0 — 2026-12-21

批量测试能力、UCCI、复盘与安装包更新。

### 新增

- **批量测试统计与 SPRT**：每引擎 Elo 差（相对 50%）、置信区间、误差半宽、LOS 与逐对交手 Elo；SPRT 支持 ELO0 / ELO1 / α / β 与提前结束（恰好两个引擎），`Progress` / `MatchEnd` 事件带 `stats`，续赛保存逐盘 `results` 保持统计连续。
- **开局库与随机开局**：`GameConfig.opening` 支持 `book`（每行 FEN 或 `moves ...`）与 `random`（随机 N 个合法半回合）；按盘号确定性抽取，续赛一致；`GameStart.opening` 报告开局标签；新增 `samples/sample_openings.txt`。
- **UCCI 协议**：新增 `engine::protocol::Protocol`；探测与对战支持 `ucci/ucciok`、`go time/opptime/increment`、无 `cp` 的整数评分；UCCI 自动关闭后台思考；`probe --protocol ucci`；添加引擎窗口可选协议、`mock-uci` 可模拟 UCCI。
- **评估曲线与复盘**：新增 `EvaluationPoint`（红方视角 `cp/mate/depth/best_move`）；JSON 棋谱保存 `evaluations` 并可导入回读；GUI 统计面板实时绘图、预览窗口显示评估曲线并可跳转最大转折点。
- **引擎日志与崩溃诊断**：每盘每个引擎写 `records/logs/*.log`（发送/接收/stderr）；超时、崩溃或非法着时写 `records/logs/crashes/*_crash.txt`（原因、退出状态、最后 60 行输出）；新增 `EngineDiagnostic` 事件与 GUI “引擎日志与诊断”模块。
- **性能**：棋盘合法性按 FEN 缓存；思考流用 `ScrollArea::show_rows` 虚拟化；`poll_workers` 合并连续 `Thinking` 事件。
- **安装包与发布**：release 工作流版本从 `Cargo.toml` 自动读取；新增 Linux `.deb`（`dpkg-deb`）、`.rpm`（`rpmbuild`）与 macOS `.dmg`（`EnginePK.app` + `hdiutil`），继续提供 Windows zip 与 Linux/macOS tar.gz，并生成 `SHA256SUMS-<version>.txt`；CI 增加 clippy。
- **测试**：单元测试 + 集成测试共 **84 项通过、2 项联网忽略**；覆盖 UCCI 探测/整盘、随机/开局库、SPRT 提前结束、评估 JSON 回读、崩溃日志、续赛统计等。

## 1.0.0 — 2026-12-21

### 新增

- **棋盘上的引擎思考箭头**：前台引擎每次输出带主变的 `info` 时，棋盘实时绘制主变第一选（`multipv 1`）的玉色半透明箭头：圆尾、宽三角箭头、半透明描边阴影，叠在棋子上方仍能辨认，适配墨玉/夜蓝/朱砂/宣纸四主题。棋盘标题同步显示“思考箭头：中文着法 · 深度 N”。
- **箭头安全过滤**：`src/thinking_arrow.rs` 解析 UCI 首着并调用棋规校验，非法/过期/空着法不绘制；后台思考（ponder）不把预测局面的箭头画到真实棋盘，`ponderhit` 后才沿用已验证的箭头；走子、暂停、停止、终局、新盘或重开时清除，避免残留。
- **图标全链路接入**：`src/gui/icon.rs` 在编译时嵌入 `assets/icon.png` 并用 `png` 解码，窗口/任务栏图标、顶栏标志、“关于与更新”均使用真实原图；新增 `assets/icon.ico`（16/24/32/48/64/128/256 多尺寸）及 `build.rs`，在 Windows 构建时通过 `windres` 将图标作为资源写入 `enginepk.exe` 与 `enginepk-gui.exe`，资源管理器与快捷方式也能看到品牌图标。顶栏不再另画近似矢量标志。
- **测试**：新增 3 项思考箭头单元测试（主变首着、非法/过期过滤、边界输入）与 2 项内嵌图标解码测试；全量 `cargo test --all-targets` 为 **71 项通过、2 项忽略**（联网测试）。Windows 实机窗口验证了图标与模拟引擎对局中的双向思考箭头。

### 升级说明

- 兼容 0.3.0 及更早版本的 `config.json`、棋谱与 `match_session.json`，无需迁移。
- 这是 1.0.0 正式版：包含 0.3.0 的版本显示/检查更新，以及本次新增的引擎思考箭头与品牌图标嵌入。`enginepk --version`、顶栏和“关于与更新”现在显示 `1.0.0` / `v1.0.0`。
- 发布标签 `v1.0.0`；六个平台的压缩包统一以 `enginepk-1.0.0-` 命名（Windows x64、Windows ARM64、Linux x64、Linux ARM64、macOS arm64、macOS x64）。
- 检查更新会从 GitHub Releases 的 `/releases/latest` 获取 `v1.0.0`，与当前版本相同，因此不会提示有更新。

## 0.3.0 — 2026-12-21

新增 **版本显示** 与 **检查更新**（数据源：GitHub Releases，仓库 <https://github.com/Gumingjie0312/EnginePK>）。

### 新增

- **版本显示**：顶栏 EnginePK 标志旁显示当前版本（`v0.3.0`，悬停提示当前版本与“系统”菜单可检查更新）；“系统”菜单底部新增“关于与更新”，显示 `EnginePK 当前版本 v0.3.0`、GitHub 仓库链接与“复制仓库链接”；`enginepk --version` 输出 `enginepk 0.3.0`。
- **检查更新（GUI）**：“系统 → 关于与更新 → 检查更新”。在后台线程请求 GitHub Releases 最新正式版（`https://api.github.com/repos/Gumingjie0312/EnginePK/releases/latest`），不阻塞界面；与当前版本按版本号比较（`v0.3.0` / `0.2.1` / 旧式 `v0.1beta` 等 tag 均可解析，预发布排在同号正式版之前）：
  - 有新版：显示新版本号、发布时间、Release 说明摘要，以及“下载新版本”（自动匹配当前平台资产）、“打开发布页面”、“复制下载链接”；
  - 已是最新：提示“已是最新版本”，并可打开 Releases 页面；
  - 无网络 / 404（尚无 Release）/ 403 限流 / 非法 JSON：给出中文错误说明，不会崩溃。
  - 只查询，不会自动下载或安装；Windows 用系统默认浏览器打开链接（`cmd /C start`），macOS `open`，Linux `xdg-open`。
- **检查更新（CLI）**：`enginepk check-update [--json]` 打印当前版本、最新 tag、是否有更新、发布页面与当前平台下载链接；`--json` 输出完整结构化结果。网络/限流/404 以非零退出码和中文说明返回。环境变量 `ENGINEPK_UPDATE_API` 可覆盖请求 URL（自建代理/测试）。
- **TLS**：为访问 `https://api.github.com`，`ureq` 启用 `tls`（rustls + webpki-roots）；云库仍走原来的 HTTP 端点。
- **测试**：新增 `tests/update_check.rs`（版本解析/排序、Release 解析、平台资产匹配、本地 HTTP 服务模拟 200/404/坏 JSON、真实 GitHub Releases 联网测试默认忽略）。`cargo test --all-targets` 现为 **66 项通过、2 项忽略**；两项联网测试单独运行均通过（合计 68 项通过）。

### 升级说明

- 兼容 0.2.0 的 `config.json`、棋谱与 `match_session.json`，无需迁移。
- 发布标签 `v0.3.0`；Windows 包 `enginepk-0.3.0-windows-x64.zip`；GitHub Release workflow 同步更新为 0.3.0 的包名与说明。

## 0.2.0 — 2026-12-21

首个稳定版（接替 0.1.0-beta 测试版）。完整修复了 0.1beta 收到的四个使用反馈，并按“全部功能”做了自动化 + CLI + 窗口实跑测试。

### 新功能与修复

- **引擎显示名称**：添加引擎时填写的显示名称在探测完成后不再被引擎自报名称覆盖（仅留空时自动采用自报名称）；引擎卡片新增“改名”，可随时修改并写入 `config.json`。
- **续下上次对局**：对局任务进度实时保存到 `config.json` 同目录的 `match_session.json`。关闭软件再打开会恢复上次的对局记录、着法、棋盘、比分与进度；未下完的任务在顶部显示“继续上次对局”，沿用原任务的引擎、棋规、局时与棋谱目录，只下剩余盘次并累计盘号、积分榜、棋谱清单与用时。新增 `enginepk run --resume <FILE>`。
- **历史棋谱打开与预览**：对局记录每盘、导入列表每项都有“查看”；新增“历史棋谱”直接扫描红胜 / 黑胜 / 和棋目录（最新在前，可刷新）。预览窗口可逐步 / 自动回放、点击中文着法跳转、把当前局面载入棋盘。
- **TXT 棋谱回放**：机斗 TXT 的中文纵线着法现在会被解析为合法着法并用于预览回放。
- **对局记录完整显示**：着法不再截断为最近 28 步 / 120 步，完整列表可上下滚动并默认跟到最新一着；已完成对局改为逐条完整展开（最新在前，随侧栏滚动），不再被固定高度的 6 列表格裁掉。
- **棋谱落盘位置修复**：窗口运行快照曾把相对棋谱目录解析到 `%TEMP%/enginepk/runs/records`，现在快照中的棋谱目录固化为绝对路径；首次启动会从旧临时目录自动找回已导出的棋谱复制回当前配置的棋谱目录（不覆盖已有文件）。
- **测试中发现并修复**：“棋谱”设置里的红胜 / 黑胜 / 和棋文件夹文本输入框此前不会保存（只有“选择…”生效），现在直接键入路径也会即时写入配置。

### 测试（Windows x64，release 构建）

- `cargo test --all-targets`：**59 项通过、1 项忽略**；被忽略的联网云库测试单独运行通过（合计 60 项通过）。
- CLI 黑盒矩阵：**72 项断言全部通过**（init / engines / validate / probe / run 全部参数 / human 与 JSONL 事件 / 三种棋谱格式 / 暂停·继续·停止 / `--resume` / mock-uci 握手）。
- 窗口（GUI）实跑：引擎添加·探测·改名·移除、线程/Hash 与自定义 UCI 选项、七套棋规下拉、对局参数、导出格式/目录（含直接的文件夹文本编辑）、主题/密度、模块开关与位置、七种语言、阻止睡眠、棋盘走子/撤销/重置/摆棋/擦除/设起始/清除起始、导入 PGN 列表与预览、自动播放、云库查询与载入棋盘、开始/暂停/继续/停止、中途关窗→重开→续赛→完成。
- 详细清单与原始结果见 [docs/TEST_REPORT.md](docs/TEST_REPORT.md)。

### 升级说明

- 兼容 0.1.0-beta 的 `config.json` 与棋谱文件，无需手动迁移；沿用原 `dist/config.json`。
- 版本号：Cargo 包版本 `0.2.0`；发布标签 `v0.2.0`；Windows 包 `enginepk-0.2.0-windows-x64.zip`（其余平台同名模式）。

## 0.1.0-beta — 2026-12-20

首个公开测试版（标签 `v0.1beta`）：原生窗口 + 独立 CLI，不内置任何引擎；七个简化棋规（含天天象棋规则）、后台思考、每局交换红黑方、引擎规则选项自动匹配、PGN / TXT / JSON 棋谱归档、云库不平衡局面筛选、七种界面语言。
