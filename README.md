# EnginePK（机斗）

<img src="assets/icon.png" width="72" height="72" align="right" alt="EnginePK 图标">

[简体中文](README.md) | [English](README.en.md)

**跨平台中国象棋 UCI / UCCI 引擎对战器：原生窗口 + 独立 CLI。** 不内置任何引擎；用你自己的引擎做批量测试、联赛编排与棋谱复盘。

> 当前版本 **1.3.4** · [更新日志](CHANGELOG.md) · [测试报告](docs/TEST_REPORT.md) · [下载最新版](https://github.com/Gumingjie0312/EnginePK/releases/latest)

![EnginePK 主界面](docs/screenshots/gui-main.png)

## 快速开始

1. 在 [Releases](https://github.com/Gumingjie0312/EnginePK/releases/latest) 下载并解压对应平台包；Windows 运行 `enginepk-gui.exe`（`enginepk.exe` 是同目录的 CLI，请保持在一起）。
2. 左侧“引擎管理与参数”点 **＋ 添加引擎**，选择中国象棋引擎可执行文件（UCI 或 UCCI），自动探测选项。至少添加并勾选 **2 个引擎**。
3. 顶栏选择棋规、时间控制、开局方式等，点 **开始对战**。
4. 对局结束自动归档到 `records/red_win`、`records/black_win`、`records/draw`（PGN / TXT / JSON）。左侧“对局记录”点 **查看** 可逐步回放。

![对局进行中：并行总览、棋盘箭头与思考过程](docs/screenshots/gui-match.png)

## 工作原理

EnginePK 本身不含棋力，它是**裁判 + 调度器**：

1. **界面与 CLI 分离**：窗口（Rust + egui，原生渲染）只负责配置与显示；每场对战由同目录的 CLI `enginepk run --events jsonl` 执行。
2. **引擎进程**：CLI 为每盘棋分别启动红黑两个引擎进程，通过 UCI / UCCI 协议通信：`position` → `go` → `bestmove`；开启后台思考时还有 `go ponder` / `ponderhit` / `stop`。
3. **裁决与计时**：引擎返回着法后，由 EnginePK 校验合法性、按所选（简化）棋规裁决，并扣除局时 / 加秒 / 步时上限；超时、非法着、引擎退出判负。
4. **事件流**：对局过程（`GameStart`、`Thinking`、`MovePlayed`、`GameEnd`、`Progress` 等）以 JSONL 发给窗口实时显示，并写入棋谱与引擎日志。
5. **多盘并行**：`parallel_games` 1–8；同时最多跑 N 盘，每盘各有独立的引擎进程、局面、时钟与日志。任意一盘结束就立即开始赛程里的下一盘（滚动补位），成绩仍按赛程顺序提交。
6. **续赛**：进度与未完成棋谱保存于 `config.json` 同目录的 `match_session.json`；“停止并保存进度”后，下次“继续上次对局”从当前盘面、剩余时间与评估续下。

## 主要功能

- **引擎**：UCI / UCCI；每引擎独立线程、Hash、后台思考与全部自带选项；棋规选项自动匹配。
- **赛制**：多引擎两两循环、联赛轮转编排（每对 1～4 次循环，最多 8 路并行）、每局交换红黑方。
- **计时**：局时、加秒、步时上限；原生 ponder / ponderhit / stop；暂停 / 继续 / 停止。
- **统计**：Elo 差、95% 置信区间、LOS、逐对交手；SPRT 提前停止（恰好两个引擎）。
- **开局**：自定义 FEN、文本 / XQB / OBK 开局库、随机开局；按 `parallel_games` 分组统一开局（每组 N 盘共用同一开局种子）。
- **棋谱**：PGN / TXT / JSON；棋谱预览与逐步回放、历史棋谱、导入（PGN / JSON / FEN / TXT，以及 XQB / OBK 开局库）、云库查询。
- **日志**：每盘每引擎原始通信写入 `records/logs/`；超时 / 崩溃写入 `records/logs/crashes/` 诊断报告。
- **界面**：4 套主题、7 种语言、模块可开关与移动；可增长区块带 `>` / `v` 收起开关。

## 常用操作

- **顶栏**：`引擎 / 对战 / 联赛 / 棋谱 / 棋盘 / 主题 / 模块 / 系统` 菜单；右侧显示对局进度与开始 / 暂停 / 停止。
- **停止确认**（三分支）：`继续对战`；`停止并保存进度`（立即停止所有正在思考的引擎，保存已完成成绩与当前所有未完成棋谱，下次可从当前盘面续下）；`停止对战并不保存记录`（删除任务存档与未完成棋谱，已归档的完整棋谱仍保留）。
- **并行总览**：列出本次对局任务里的**全部对局**（含之前已完成的盘，按盘号排序）；`● 进行中` 与 `✓ 已完成`（带结果）用徽标、颜色和底色区分；点“查看”切换主棋盘。每盘结束立即按已完成的全部盘重算积分榜与 Elo，不等整批或前缀提交。
- **左侧对局记录**：积分榜、着法记录（可上下滚动）、已完成对局，均可收起。
- **若犯规则强行变招**：在「对战设置 → 对局选项」勾选后，长将 / 长捉等循环违例不直接判负，而是拒绝该着并要求犯例方另选合法着法（`go ... searchmoves`）；没有替代着法或引擎不支持 searchmoves 时回退按规则判负。CLI：`--force-change-move`。
- **设置页**：顶部菜单打开整页设置（赛制 → 开局 → 时间 → 对局选项 → 棋规说明）。

![并行对局：进行中与已完成徽标](docs/screenshots/gui-parallel.png)

![联赛：积分榜、对战关系图与赛程](docs/screenshots/gui-league.png)

![批量测试统计与局势图](docs/screenshots/gui-stats.png)

![棋谱预览](docs/screenshots/gui-record-preview.png)

更多界面：[停止确认](docs/screenshots/gui-stop-confirm.png) · [对战设置](docs/screenshots/gui-settings.png)

## 棋规

| 棋规（配置代码） | 要点 |
|---|---|
| 中规 `chinese` | 第 3 次重复：长将 / 将捉循环 > 长捉 > 闲；重者负，同等和。 |
| 亚规 `asian` | 第 2 次可罚单方长将或长捉同一子；其余第 3 次和。 |
| 天天象棋 `tian_tian` | 单方一子长将限 6 回合、两子 12、三子及以上 18；长捉同一子 6；一子将捉交替 12、多子 18；非将非捉第 5 次和；总 400 步和。 |
| 世规 `world` | 第 3 次：只罚纯长将、长捉同一子；一将一捉等允许。 |
| 程序竞赛规 `computer` | 第 3 次：纯长将 > 纯长捉 > 将捉混合 > 闲；重者负，同等和。 |
| 只禁长将 `allow_chase` | 第 2 次可罚单方纯长将；其他循环第 3 次和。 |
| 不判循环 `no_judgement` | 不裁循环责任，直到 60 回合自然限着或安全步数上限。 |

共同：将死 / 困毙负；60 回合无吃子（将军与对应应将不计）和；无进攻子力和；安全上限默认 4000 步。全部为**简化**实现，不是官方裁判器；详见 [docs/RULES.md](docs/RULES.md)。

## 命令行

`enginepk`（Windows 为 `enginepk.exe`）与 GUI 同目录：

```powershell
.\enginepk.exe --config .\config.json validate
.\enginepk.exe --config .\config.json run --events human --games 4 --rule tian-tian
.\enginepk.exe probe --path .\my-engine.exe --json
```

子命令：`run`、`validate`、`engines`、`probe`、`init`、`check-update`、`mock-uci`（演示 / 测试用模拟器，不是棋力引擎）。

`run` 常用选项：`--games`、`--rule`、`--game-time`、`--increment`、`--move-time`、`--ponder`、`--parallel-games`、`--league`、`--engines`、`--fen`、`--record-dir`、`--record-formats`、`--resume`；完整说明见 `enginepk run --help`。运行中可在终端输入 `pause` / `resume` / `stop`。

## 文件与数据

| 路径 | 内容 |
|---|---|
| `config.json` | 引擎、设置与界面状态（窗口修改自动保存） |
| `match_session.json` | 未完成的对局任务，用于“继续上次对局” |
| `records/red_win` `records/black_win` `records/draw` | 按结果归档的棋谱（PGN / TXT / JSON） |
| `records/logs/`、`records/logs/crashes/` | 引擎原始通信日志、崩溃诊断 |

## 构建与测试

```powershell
cargo build --release --bins
cargo test
```

自动化测试 **105 项通过、2 项忽略**（联网的云库与 GitHub Releases 检查）。详见 [docs/TEST_REPORT.md](docs/TEST_REPORT.md) 与 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

## 边界与许可

- 不内置引擎 / 权重；引擎与权重由用户提供并遵循各自许可。
- 棋规为简化实现；仅支持 UCI / UCCI；云库需要网络。
- 源码采用 [MIT License](LICENSE)；第三方说明见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
