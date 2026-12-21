# EnginePK（机斗）

<img src="assets/icon.png" width="72" height="72" align="right" alt="EnginePK 图标">

[简体中文](README.md) | [English](README.en.md)

**跨平台中国象棋 UCI 引擎对战器：原生窗口 + 独立 CLI。**  
英文名 **EnginePK**，中文名 **机斗**；Rust 原生窗口（Windows / Linux / macOS），不内置任何引擎。

> 当前版本 **1.0.0** · 更新记录见 [CHANGELOG.md](CHANGELOG.md) · 全功能测试报告见 [docs/TEST_REPORT.md](docs/TEST_REPORT.md)。

![EnginePK 主界面：单行设置栏、空引擎列表、象棋编号棋盘](docs/screenshots/gui-main.png)

![真实对局的 NPS 与中文推测步（使用用户自行添加的外部引擎）](docs/screenshots/gui-thinking.png)

![引擎思考箭头：使用内置 UCI 模拟器演示，棋盘标题显示“思考箭头：炮八进七 · 深度 2”，玉色箭头指向引擎主变首选着](docs/screenshots/gui-thinking-arrow.png)

![关闭软件后重新打开：顶部提示“继续上次对局”，历史对局、着法、棋盘与比分都已恢复](docs/screenshots/gui-resume-banner.png)

![棋谱预览：逐步/自动回放，点击中文着法跳转，可把当前局面载入棋盘](docs/screenshots/gui-record-preview.png)

![对局记录：完整着法可上下滚动，已完成对局逐条展开（含“查看”入口）](docs/screenshots/gui-history-list.png)

![版本显示与检查更新：“系统 → 关于与更新”显示当前版本（此截图取自 v0.3.0），检查 GitHub Releases 后的结果](docs/screenshots/gui-update-check.png)

## 主要功能

- **不内置引擎**：不使用、不下载、不附带任何引擎/权重/开局库；引擎由用户通过“＋ 添加引擎”自行登记（至少两个参赛档案）。每个引擎可单独设置 Threads、Hash、后台思考与全部自带选项。
- **稳定对战**：多引擎两两循环、总盘数精确、局时/加秒/步时上限、原生后台思考、暂停/继续/停止、超时/非法着/引擎崩溃判负。
- **可读思考流**：显示 `NPS 1,234,567 · 推测步：炮二平五 马8进7 …` 中文纵线主变，不直接展示原始 UCI；原文保留在 JSONL `raw`。
- **引擎思考箭头**：对局中前台引擎的 `info ... pv` 主变第一选会实时画在棋盘上（玉色半透明箭头，带圆尾与阴影，四种主题都清晰）；棋盘标题同步显示“思考箭头：中文着法 · 深度”。只采用 `multipv 1` 的首选着，并在绘制前校验它仍是当前盘面、当前行棋方的合法着法；后台思考（ponder）的预测局面不直接画到真实棋盘，命中 `ponderhit` 后才沿用；走子、暂停、停止或结束后立即清除旧箭头，不会留下过期提示。
- **七套简化棋规**：中规、亚规、**天天象棋规则**、世规、程序竞赛规、只禁长将、不判循环。
- **棋谱归档**：每盘可同时导出 PGN / TXT / JSON；红胜、黑胜、和棋分别写入用户指定的三个文件夹（和棋默认保存，可关闭）。
- **续下上次对局**：对局进度实时保存到 `config.json` 同目录的 `match_session.json`。关闭软件再打开会恢复上次的对局记录、着法、棋盘与比分；未下完的任务会在主区域顶部提示，点“继续上次对局”即可沿用原任务的引擎、棋规、局时与棋谱目录，从下一盘接着下完剩余盘次。
- **历史棋谱可打开预览**：“对局记录”里每盘都有“查看”按钮；左侧“历史棋谱”直接列出红胜 / 黑胜 / 和棋目录中的 PGN / JSON / TXT 文件。预览窗口显示红黑方、结果、终止原因与中文着法，可单步 / 自动回放、点击着法跳转，还能把当前局面载入棋盘。TXT 棋谱的中文纵线着法也会被解析出来回放。
- **引擎显示名称可自定义**：添加引擎时填写的显示名称在探测完成后不会被引擎自报名称覆盖；引擎卡片上点“改名”可随时修改并保存到 `config.json`。
- **主题与布局**：墨玉/夜蓝/朱砂/宣纸四主题、舒适/紧凑两密度；五个模块可独立开关并放到左栏/主区/右栏。左侧“引擎管理与参数”是**真正一体化的引擎卡片**：勾选某个引擎后，线程数、Hash、后台思考和全部 UCI 自带选项直接在该引擎卡片内部展开，不再有单独的“引擎参数”栏或下方重复卡片；默认把**对局记录、棋谱导入与云库**也放在左侧下方，右侧主区只保留对战控制台、棋盘、思考过程。仍可在“模块”菜单自由移动位置。
- **多语言界面**：在“系统”菜单切换 **简体中文 / English / 日本語 / 한국어 / Tiếng Việt / ไทย / Русский**；核心界面词条已本地化，未覆盖的长说明在非中英语下回退英文。语言设置保存为 `ui.language`，切换即时生效并持久化；字体会自动加载系统中相应的 CJK/韩文/泰文/西里尔回退字体。
- **版本显示与检查更新**：顶栏 EnginePK 标志旁显示当前版本号（当前为 `v1.0.0`）；“系统”菜单底部“关于与更新”显示当前版本与 [GitHub 仓库](https://github.com/Gumingjie0312/EnginePK) 链接。点“检查更新”会在后台请求 GitHub Releases（`api.github.com/repos/Gumingjie0312/EnginePK/releases/latest`），与当前版本按版本号比较：有新版时显示新版本号、发布时间、更新说明摘要，以及“下载新版本 / 打开发布页面 / 复制下载链接”；已是最新或网络出错都有明确提示。只查询，不会自动下载或安装。CLI 同名子命令：`enginepk check-update [--json]`。
- **新图标**：极简设计——圆角玉色底 + 一枚象牙色棋子圆环 + 一个金点，没有文字或多余装饰。程序不再临时手绘近似矢量图：构建时把 [`assets/icon.png`](assets/icon.png) 原图直接嵌入，窗口/任务栏图标、顶栏标志和“系统 → 关于与更新”都解码自这同一份 256×256 PNG；同时将其多尺寸版本 [`assets/icon.ico`](assets/icon.ico) 作为 Windows 可执行文件资源嵌入（资源管理器、快捷方式与任务栏显示品牌图标）。
- **交互棋盘**：实况同步；空闲时合法点击走子、撤销、重置、自由摆棋/擦除；可把当前合法局面设为对战起始局面。
- **导入与云库**：单个/多个/拖放导入 PGN（可多局）、JSON、FEN、TXT，加载初始/终局到棋盘；访问中国象棋云库，按红方视角分数差阈值筛选不平衡局面。
- **每局交换红黑方**：默认开启；同一对引擎再次相遇时交换先后手（两引擎时即每局交换）。可在“对战”菜单关闭，改用选中顺序固定红方。
- **引擎棋规自动匹配**：若引擎 UCI 选项含规则枚举（如 `Repetition Rule` / `Rule Set`），切换 EnginePK 棋规或探测到该引擎时，自动选择对应值并写入该引擎自带选项（匹配不区分大小写/连字符/空格；找不到对应值则保留原设置）。
- **阻止设备睡眠**：在“系统”菜单开启后，EnginePK 运行期间阻止系统因空闲自动睡眠；关闭选项或退出即恢复。Windows 用 `SetThreadExecutionState`，macOS 用 `caffeinate`，Linux 用 `systemd-inhibit`。

## 快速开始（Windows x64）

1. 从 [GitHub Releases v1.0.0](https://github.com/Gumingjie0312/EnginePK/releases/tag/v1.0.0) 下载 `enginepk-1.0.0-windows-x64.zip`（Windows x64；或使用本地构建的 [`dist/`](dist/)）。
2. 双击 `enginepk-gui.exe`。首次启动引擎列表为空；`enginepk-gui.exe` 与 `enginepk.exe` 请保持同目录。
3. 点左侧“引擎管理与参数”面板中的“＋ 添加引擎”，选择你自备的中国象棋 **UCI** 引擎可执行文件并点“添加并探测”。至少添加/勾选 **2 个参赛档案** 后“开始对战”才启用；点亮某个引擎卡片后，线程数、Hash、后台思考和自带选项就在**这张卡片内部**直接展开。
4. 顶部是**单行设置栏**：左起 `EnginePK` 与“引擎 / 对战 / 棋谱 / 棋盘 / 主题 / 模块 / 系统”菜单；右侧显示 **对局 已完成/总数**、**状态** 和 开始/暂停/继续/停止。设置面板不遮暗背景，可直接点其他菜单切换；面板内选项点击即时生效。
5. 每局结束按结果归档到 `records/red_win`、`records/black_win`、`records/draw`（可在“棋谱”中改目录、格式、是否保存和棋）。
6. 左侧面板向下滚动可见**对局记录**与**棋谱导入与云库**；窗口右上角没有旧的字样“enginepk-gui → enginepk CLI → UCI engines”。

棋盘使用**中国象棋式纵线编号**：以红方视角从右往左为一至九；上沿是中文数字（九 八 七 六 五 四 三 二 一），下沿是阿拉伯数字（9 8 7 6 5 4 3 2 1）。不再使用国际象棋式 a–i 文件字母、罗马数字或左侧 0–9 编号。

## 常用设置

所有设置都保存到 `config.json`；窗口修改后自动保存。

- **对战**：总盘数、棋规、局时、加秒、步时上限、**后台思考**、每局交换红黑方。
- **棋谱**：红胜/黑胜/和棋三个输出目录、PGN/TXT/JSON 格式、保存和棋。
- **系统**：界面语言（简体中文 / English / 日本語 / 한국어 / Tiếng Việt / ไทย / Русский）、阻止设备睡眠（只阻止空闲自动睡眠，不阻止手动睡眠/关屏；程序运行期间持续生效，退出或取消即释放）。
- **引擎管理与参数（同一卡片）**：添加、重新探测、移除/勾选引擎；所选引擎的线程、Hash、后台思考与全部 UCI 自带选项内嵌在各自卡片里，随勾选即时展开或收起。
- **对局记录（完整可滚动）**：当前盘的着法**全部保留**（不再只显示最近 28 步 / 截断 120 步），放在可滚动列表里默认跟到最新一着，向上滚动可回看更早着法；已完成对局逐条直接展开（最新在前，随侧栏滚动），每条包含双方、结果、步数、终止原因与“查看”按钮，不再被固定高度的小表格裁掉。

### 引擎规则选项自动映射

当已探测的引擎有规则枚举选项时，以下 EnginePK 棋规自动匹配对应值（支持的大小写/连字符/空格变体也匹配）：

| EnginePK 棋规 | 自动选择的常见 UCI 值 |
|---|---|
| 中规 | `ChineseRule` / `Chinese` |
| 亚规 | `AsianRule` / `Asian` |
| 天天象棋 | `SkyRule` / `TianTianRule` / `Sky`（如皮卡鱼的 `Repetition Rule` 用 `SkyRule`） |
| 世规 | `WorldRule` / `World` |
| 程序竞赛规 | `ComputerRule` / `Computer` |
| 只禁长将 | `AllowChase` |
| 不判循环 | `NoJudgement` / `NoJudgment` |

规则枚举选项按名称含 `rule` / `repetition` / `规则` / `棋规` / `重复` 识别；同一引擎有多个选项时取首先匹配的枚举。CLI `run` 也会在启动前同步；界面会在状态栏提示匹配结果。找不到对应值时不改动引擎原有设置。该同步只影响引擎搜索偏好，最终裁决仍由 EnginePK 按所选简化棋规独立完成。

## 七套棋规速览

全部为明确的**简化版**，不是官方认证裁判器；长杀、一将一杀、假根子等复杂棋例未完整实现。详见 [docs/RULES.md](docs/RULES.md)。

| 棋规（配置代码） | 要点 |
|---|---|
| 中规 `chinese` | 第 3 次重复：长将/将捉循环 > 长捉 > 闲；重者负，同等和。 |
| 亚规 `asian` | 第 2 次可罚单方长将或长捉同一子；其余第 3 次和。 |
| **天天象棋规则 `tian_tian`** | 单方一子长将限 6 回合、两子 12、三子及以上 18；长捉同一子限 6；一子将捉交替 12、多子 18；双方互长将或互长捉同一子满 6 次和；长将对长捉时长将方禁招；非将非捉局面第 5 次出现和；总 400 步（200 回合）和。 |
| 世规 `world` | 第 3 次：只罚纯长将、长捉同一子；一将一捉等允许。 |
| 程序竞赛规 `computer` | 第 3 次：纯长将 > 纯长捉 > 将捉混合 > 闲；重者负，同等和。 |
| 只禁长将 `allow_chase` | 第 2 次可罚单方纯长将；其他循环第 3 次和。 |
| 不判循环 `no_judgement` | 不裁循环责任，直到 60 回合自然限着或安全步数上限。 |

共同：将死/困毙负；60 回合无吃子（每方超过 10 次的将军和对应应将不计）和；无进攻子力和；安全上限默认 4000 步。天天象棋规则依据腾讯公开规则/客服说明实现为简化版，具体 6/12/18、捉同一子、交替将捉、吃子重算、五次重复和等见 [docs/RULES.md](docs/RULES.md)。

## 命令行

`enginepk.exe` 与 GUI 同目录（Linux/macOS 去掉 `.exe`）：

```powershell
.\enginepk.exe --config .\my.json validate
.\enginepk.exe --config .\my.json run --events human --games 4 --rule tian-tian
```

全局选项：`--config <FILE>` 指定配置（省略时依次查找当前目录 `config.json`、程序目录/上级开发目录的 `config.json`）；`-h/--help`、`-V/--version`。

| 子命令 | 用途与参数 |
|---|---|
| `run` | 按配置运行对战，参数见下表。 |
| `validate` | 校验配置、引擎路径和棋规等，打印按当前 `swap_colors_each_game` 生成的全部配对顺序。 |
| `engines` | 列出配置内引擎、是否勾选、线程/Hash 和自带选项数量。 |
| `probe --path <EXE> [--arg <ARG>]… [--timeout-sec 15] [--json]` | 启动并探测 UCI 引擎的 id 与全部选项；`--json` 输出版本化 JSON。 |
| `init [--output <FILE>] [--force] [--engine <EXE>]…` | 生成配置；不写 `--engine` 得到空引擎列表，写多个 `--engine` 会登记为已选（均为绝对路径，不复制文件）。 |
| `mock-uci <模拟器参数>` | 仅用于界面演示和自动化测试的 UCI 模拟器，**不是棋力引擎**，不会预置到配置中。 |
| `check-update [--json]` | 请求 GitHub Releases 的最新正式版并与当前版本比较：打印当前版本、最新 tag、是否有更新、发布页面与当前平台下载链接（`--json` 输出完整结构化结果）。只查询，不下载不安装；网络/限流/404 错误以非零退出码和中文说明返回。可用环境变量 `ENGINEPK_UPDATE_API` 覆盖请求 URL（自建代理/测试）。 |

`run` 选项（均可与配置叠加使用）：

| 参数 | 说明 |
|---|---|
| `--events human\|jsonl` | 默认 `human` 中文终端日志；`jsonl` 每行一个事件，窗口使用。JSONL 中 `thinking.summary` 是 NPS+中文推测步，`game_end.record_paths` 是本盘全部归档文件。 |
| `--games <N>` | 覆盖总盘数。 |
| `--rule <RULE>` | 覆盖棋规：`chinese`、`asian`、`tian-tian`、`world`、`computer`、`allow-chase`、`no-judgement`。 |
| `--game-time <SEC>` | 每方初始局时（秒）。 |
| `--increment <SEC>` | 每步加秒；0 表示不加秒。 |
| `--move-time <SEC>` | 单步硬上限（秒）；0 表示只受局时约束。 |
| `--ponder` | 强制开启后台思考（原生 UCI ponder/ponderhit/stop 流程）；关闭请改配置或窗口。 |
| `--engines <ID,ID,...>` | 覆盖参与循环的引擎 ID 与顺序，影响配对顺序与固定红方时的颜色。 |
| `--fen <FEN>` | 覆盖起始局面（六字段中国象棋 FEN，用于残局/自定义局面）。 |
| `--max-plies <N>` | 覆盖安全步数上限（默认 4000，达到判和）。 |
| `--record-dir <DIR>` | 覆盖棋谱输出根目录，自动分为 `red_win/black_win/draw` 子目录。 |
| `--record-formats <FORMATS>` | 逗号分隔的导出格式，如 `pgn,json`；可选 `pgn,txt,json`。 |
| `--no-draw-records` | 不保存和棋棋谱（只统计）；默认和棋也按格式归档。 |
| `--flat-records` | 不按结果分子目录，全部直接写入输出目录。 |
| `--resume <FILE>` | 续赛：读取续赛状态 JSON（已完成盘数、积分榜等），跳过已完成盘次，只下剩余对局并累计成绩。窗口的“继续上次对局”会自动生成该文件；一般无需手动填写。 |

运行中可在终端输入 `pause` / `resume` / `stop`（或 `quit`）并回车，暂停期间后台思考也会停止。环境变量：`ENGINEPK_CLOUD_ENDPOINT` 覆盖云库地址（默认 `http://www.chessdb.cn/chessdb.php`）；`ENGINEPK_FONT` 指定窗口中文字体文件。CLI 的详细参数帮助也可用 `enginepk <子命令> --help` 查看。

配置中的引擎由用户登记，`engines: []`、`selected: []` 为默认空白状态；新增字段：

```json
"game": { "swap_colors_each_game": true, "rule": "chinese" },
"ui": { "language": "zh-CN", "prevent_sleep": false }
```

其他字段（`record_formats`、`record_draws`、`record_dirs`、`ui.modules` 等）见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) 与 [config.json](config.json)。

## 棋盘与数据

- **棋盘编号**：上沿中文数字、下沿阿拉伯数字，均按红方视角右起为一；河界文字“楚 河”“汉 界”位于第 4、5 横线之间河带中央。对局进行中棋盘只读并跟随 CLI 事件；空闲时可点击合法走子、摆棋、撤销、重置、设为/清除起始局面。
- **棋谱**：PGN（ICCS + 中文注释）、TXT（中文排版的着法与起止 FEN）、JSON（`enginepk.xiangqi.record/v1`，逐着坐标/中文/FEN）。默认和棋也归档，用户三个目录分别保存红胜、黑胜、和棋。
- **导入**：PGN（可多局、InitialFEN/FEN、注释/变着）、JSON（棋谱/数组/FEN 表）、FEN 列表、TXT（含中文纵线着法的机斗 TXT 棋谱会解析出完整着法）；列表可预览、加载初始或终局到棋盘，也可拖放文件。
- **棋谱预览**：对局记录的“查看”、导入列表与“历史棋谱”的“查看”都会打开只读预览窗口：棋盘可逐步回放，中文着法可点击跳转，支持自动播放与“把当前局面载入棋盘”；不影响正在进行的对局。
- **云库**：查询当前棋盘或批量查询导入局面（每批最多 32），云库分数按行棋方视角返回，EnginePK 换算为红方视角 `score_red`，只保留 `|score_red| ≥ 阈值` 的不平衡局面，并显示云库最佳着法的中文记谱。仅筛选已有局面，不遍历全库。

## 构建与验证

```powershell
cargo test
cargo fmt --all -- --check
cargo build --release --bins
```

- 自动化测试：**71 项通过、2 项忽略**（联网的云库测试与 GitHub Releases 检查；两项单独运行也通过，合计 73 项通过）。包含 7 棋规（天天象棋单子长将第 7 次判负、长捉同一子、分捉多子允许、五次重复和、多子上限等）、规则选项自动匹配、每局交换开关的固定/交换编排、配置默认/校验、三类棋谱、导入解析、云库换算、后台思考/暂停/异常判负、思考箭头的 UCI 解析/过期与非法着过滤、内嵌 PNG 图标解码，以及续赛（`--resume` 只下剩余盘次、累计成绩/积分榜/计时与先后手一致）、任务存档读写与旧版临时目录棋谱找回、TXT 中文着法回放、棋谱预览与历史棋谱扫描等，以及版本解析/比较、GitHub Release JSON 解析、平台资产挑选与本地 HTTP 200/404/非法 JSON 的检查更新测试（`tests/update_check.rs`）。
- Windows 发布版已实际运行验证：默认空引擎界面、单行设置栏、七规下拉与选择、添加包外引擎并自动选 `ChineseRule`/切到天天象棋自动选 `SkyRule`、无变暗可点击设置面板（含后台思考/主题/系统睡眠开关）、棋盘编号/河界、真实皮卡鱼一步杀（`--rule tian-tian`）与整盘（后台思考命中、超时判负、三格式归档）等。
- Windows 为主机全量测试/窗口实跑；Linux `x86_64-unknown-linux-gnu`、macOS `x86_64-apple-darwin` 通过 `cargo check --bins`（未在目标系统启动窗口）。CI 配置：[`.github/workflows/ci.yml`](.github/workflows/ci.yml)。
- Linux 构建需 `build-essential pkg-config libgl1-mesa-dev libx11-dev libxi-dev libxcursor-dev libxrandr-dev libxkbcommon-dev libwayland-dev libfontconfig1-dev fonts-noto-cjk`（Ubuntu/Debian 示例）。macOS 用 Xcode Command Line Tools；Apple Silicon 请用 `aarch64-apple-darwin` 重建。

## GitHub Releases 自动发布

`.github/workflows/release.yml` 在推送 `v*` 标签或手动 `workflow_dispatch` 时运行（手动可填 `v1.0.0`）：

1. 六个目标并行编译打包：Windows x64、Windows ARM64、Linux x64、Linux ARM64、macOS Apple Silicon、macOS Intel；Windows 为 `.zip`，Linux/macOS 为 `.tar.gz`，每个包都含双可执行文件、中英文 README、默认配置、图标、文档和示例。
2. 三个原生宿主（Windows x64 / Linux x64 / macOS arm64）先跑完整 `cargo test --locked --all-targets`；其余目标原生编译或交叉编译。
3. 构建完成后由 `softprops/action-gh-release` 自动创建 GitHub Release 并上传全部六个包。当前版本标签 **`v1.0.0`**（Cargo SemVer：`1.0.0`）；此前版本为 `v0.3.0`、`v0.2.0` 与首个公开测试版 `v0.1beta`（`0.1.0-beta`）。
4. 也可在 GitHub 仓库页面 Actions → Release → Run workflow 手动触发。Release 页：<https://github.com/Gumingjie0312/EnginePK/releases>。

## 边界与许可

- **不内置任何引擎**：发行包不含引擎二进制或 NNUE 权重；用户自行添加的引擎受其自身许可证约束（例如皮卡鱼为 GPL-3.0，并有 NNUE 权重协议）。
- **棋规是简化约定**：包括天天象棋规则在内，均不代表官方完整裁判或腾讯官方实现；“提示强制变招”以直接判负替代，未涵盖全部平台棋例。
- **协议与格式**：仅 UCI；棋谱 PGN/TXT/JSON，不含 XQF；云库依赖外部网络服务，离线时显示查询失败但不影响本地功能。
- **跨平台**：发布包仅 Windows x64；Linux/macOS 从源码构建，本次仅做交叉编译检查；Linux 阻止睡眠需 `systemd-inhibit` 可用。窗口依赖 OpenGL 驱动。

本项目源码采用 [MIT License](LICENSE)。第三方说明见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)；规则详细边界见 [docs/RULES.md](docs/RULES.md)，架构/事件/扩展见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。
