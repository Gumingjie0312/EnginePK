# EnginePK 全功能测试报告（0.2.0 / 0.3.0 / 1.0.0 / 1.1.0 / 1.2.0 / 1.3.0 / 1.3.1 / 1.3.2 / 1.3.3 / 1.3.4）

- 测试日期：2026-12-21
- 测试环境：Windows 11 专业版（NT 10.0.26300），x64；Rust 1.100.1 / Cargo 1.100.1（GNU 工具链）
- 被测版本：0.2.0 全功能基线；0.3.0 增补（版本显示 + 检查更新）见第 6 节；1.0.0 增补（图标全链路接入 + 引擎思考箭头）见第 7 节。均为 release 构建。
- 1.1.0 增补（批量统计/SPRT、开局库与随机开局、UCCI、评估曲线与复盘、引擎日志与崩溃诊断、安装包）见第 8 节。
- 1.2.0 增补（并行对局、联赛编排与关系图、停止确认与任务保存、全页设置、NPS/引擎卡片优化）见第 9 节。
- 1.3.0 增补（停止三分支与立即停引擎、未完成棋谱续下、皮卡鱼提前 ponder bestmove、列表收起/日志置底、并行状态区分）见第 10 节。
- 结论：**通过**。0.2.0：自动化测试 59 项通过 + 1 项联网测试（单独运行通过，合计 60 项通过）；CLI 黑盒矩阵 72 项断言全部通过；GUI 全部功能按清单实跑通过。测试期间发现 1 个真实缺陷（“棋谱”设置文件夹文本框不保存输入），已修复、回归并纳入该版本。
- 0.3.0 增补：新增 `tests/update_check.rs`（7 通过 + 1 联网 ignored）；全量 `cargo test --all-targets` 为 **66 项通过、2 项忽略**（两项联网测试单独运行均通过，合计 68 项通过）；`enginepk check-update` 与 GUI 检查更新实跑通过（最新版本 / 发现新版本 / 失败三种状态），详见第 6 节。

## 1. 自动化测试（`cargo test --all-targets`）

| 测试二进制 | 通过 | 忽略 | 覆盖内容 |
|---|---:|---:|---|
| lib 单元测试 | 4 | 0 | 天天象棋规则循环裁决（一子/两子/多子长将、长捉同一子、将捉交替） |
| `tests/config_ui.rs` | 5 | 0 | 配置默认值、相对/绝对棋谱目录解析、规则选项自动匹配、模块归一化校验、运行快照固化绝对棋谱目录 |
| `tests/engine_flow.rs` | 10 | 0 | 真实 CLI 子进程 + 模拟 UCI 引擎：三类棋谱归档、格式/目录/和棋开关、后台思考与中文推测步、亚规/天规/世规/程序规/只禁长将/不判循环、非法着/崩溃/超时判负、三引擎两两循环、probe JSON、stdin 暂停→继续→停止 |
| `tests/import_cloud.rs` | 5 | 1 | FEN 列表、多局 PGN、JSON/TXT 往返、云库响应解析；忽略项为联网云库查询 |
| `tests/record_preview.rs` | 5 | 0 | TXT 中文着法回放、PGN/JSON 预览一致性、多局 PGN 与 samples、旧 TXT 兼容、历史棋谱目录扫描去重 |
| `tests/resume_session.rs` | 5 | 0 | `run --resume` 只下剩余盘次并累计成绩/积分榜/用时、非法续赛状态拒绝、任务存档往返与状态、旧临时目录棋谱找回 |
| `tests/schedule_parser.rs` | 7 | 0 | 规则标签、bestmove/info 解析、固定/交换先后手、两/三引擎编排、UCI 选项解析与校验 |
| `tests/xiangqi_rules.rs` | 18 | 0 | FEN 合法性、记谱、走法生成/perft、中规/亚规/世规/程序规/只禁长将/不判循环/天天象棋规则各分支、将死/困毙/自然限着 |
| **合计** | **59** | **1** |  |

联网云库测试单独执行：`cargo test --test import_cloud -- --ignored` → `online_cloud_query_returns_found_for_mate_position ... ok`（1 passed）。

## 2. CLI 黑盒测试矩阵（release `enginepk.exe`）

脚本逐条断言，**72 项全部 PASS**（可重复运行：`python scripts/qa/cli_matrix.py`，使用 `dist/enginepk.exe`，需 Python 3）。升到 0.2.0 后对最终 release 构建重新跑过一遍，仍为 72/72 通过：

1. **入口**：`--version`、`--help`（六个子命令）、`run --help` 的全部参数。
2. **init / engines / validate**：生成空白配置并校验默认值；不覆盖已有文件（需 `--force`）；`init --engine` 登记两个已选引擎；`engines` 显示 `[已选]`、参数、路径存在；`validate` 打印有效性及固定/交换先后手的两盘编排；未选够两个引擎被拒绝并给出中文提示；缺失配置给出清晰错误。
3. **probe**：`probe --json` 解析出 `EnginePKMock 0.1` 与 7 个 UCI 选项（Threads/Hash/Style/Seed/Label/Reset Counter 等）；人类可读输出；不存在的可执行文件返回非零退出码。
4. **run 事件流（2 盘，交换先后手）**：`match_start` → `game_start`×2 → `thinking`/`move_played`（uci/notation/fen 齐全）→ `game_end`×2 → `progress`×2 → `match_end`；第 2 盘红黑互换；`initial_fen` 透传；和棋原因 `threefold_repetition`；积分榜双方各 1.0 分；每盘各导出 PGN/TXT/JSON 三份到和棋目录，内容字段（PGN 标签+中文注释、TXT 中文着法/起止 FEN、JSON schema/moves）逐项校验。
5. **run 覆盖参数**：`--games`、`--rule tian-tian`、`--game-time/--increment/--move-time/--ponder`（核对 `time_control`）、`--engines black,red`（第 1 盘红方改变且随后交换）、`--record-dir`、`--record-formats pgn,json`、`--flat-records`、`--no-draw-records`（不写文件但统计仍为和棋）、`--fen`（一步杀：红胜/将死/1 步，写入红胜目录）。
6. **stdin 控制**：`pause` → 出现 `paused` 状态且事件流停止；`resume` → 回到 `running` 并继续；至少完成 1 盘后 `stop` → `match_end.aborted=true`、退出码 0、已完成盘次保留。
7. **`--resume`**：以“已完成 1/4 盘”的续赛状态运行，只下第 2~4 盘，盘号/先后手/Progress 累计值/最终积分榜与完整 4 盘基准一致，棋谱清单为 1 盘旧 + 3 盘新。
8. **`mock-uci`**：直接喂入 `uci / isready / position go / quit`，返回 `id name EnginePKMock…`、`uciok`、`readyok`、`bestmove`。

## 3. GUI 实跑（release `enginepk-gui.exe`，独立测试目录，模拟 UCI 引擎）

窗口以 1.43 倍截图坐标做窗口内输入（`click/drag/scroll/paste/pressKey`），关键状态以 `config.json` / `match_session.json` / 棋谱目录落盘结果与剪贴板 FEN 双重确认。

### 3.1 顶栏与菜单

| 检查项 | 结果 |
|---|---|
| 单行顶栏 7 个菜单（引擎/对战/棋谱/棋盘/主题/模块/系统）逐一点开；打开时可直接切换到另一个菜单 | 通过 |
| 空引擎时“开始对战”禁用并显示提示；勾选 ≥2 个后启用；运行中切换为 暂停/继续/停止 | 通过 |
| 对局 已完成/总数、状态徽标（等待开始/对局进行中/已暂停/对战结束/等待开始）| 通过 |

### 3.2 引擎管理与显示名称

| 检查项 | 结果 |
|---|---|
| 空列表提示、“＋ 添加引擎”弹窗 | 通过 |
| 空路径提交 → 中文校验错误“请填写或选择引擎可执行文件” | 通过 |
| 填写 **自定义显示名“红方引擎甲”** + 路径 + 模拟引擎参数 → 探测后卡片/通知仍显示“红方引擎甲”，`config.engines[0].name=红方引擎甲`、`engine_name=EnginePKMock 0.1` | 通过（原缺陷已修） |
| 留空显示名添加第二个引擎 → 自动采用自报名称 `EnginePKMock 0.1` | 通过 |
| 引擎卡片“改名”：内联编辑框显示当前名称，改为“黑方引擎乙”保存 → 卡片/通知/config 同步更新 | 通过 |
| 展开“引擎自带选项 · 4 项”：Style 下拉（solid/aggressive/first/last/random）、Seed 数字框、Label 文本框、Reset Counter 按钮 | 通过 |
| 修改 Style=solid、Seed=42、Label=my-label → `custom_options` 逐项落盘 | 通过 |
| 按钮型选项 Reset Counter：点击 → `__click__`，再点 → 移除 | 通过 |
| 线程数 DragValue 1→2 落盘（Threads 2）| 通过 |
| “重新探测全部”：两个引擎名称（含自定义名）、线程数、自定义选项均保留 | 通过 |
| 勾选/取消勾选引擎：`selected` 数组与“开始对战”可用状态同步 | 通过 |
| “移除”第二个引擎：引擎与 selected 同步移除，仅剩一个 | 通过 |
| 引擎自带选项面板、自定义名称在重新打开软件后仍保留 | 通过 |

### 3.3 对战设置

| 检查项 | 结果 |
|---|---|
| 总盘数 DragValue：点击进入编辑 → Ctrl+A → 粘贴 4 → Enter → `game.total_games=4` | 通过 |
| 循环棋规下拉：7 个选项可见；选“天天象棋规则（简化）” → `rule=tian_tian`，下方规则说明同步更新；再选回中规 → `chinese` | 通过 |
| 局时 DragValue 60→30 落盘 | 通过 |
| 后台思考 checkbox：勾选 → `ponder=true`，顶栏提示“后台思考 开”；取消恢复 | 通过 |
| 每局交换红黑方 checkbox：取消 → `swap_colors_each_game=false`；恢复 | 通过 |
| 进行中对战设置锁定（无法更改）| 通过（`menu_match` 用 `add_enabled_ui(!locked)`） |

### 3.4 棋谱设置（含本次修复）

| 检查项 | 结果 |
|---|---|
| PGN/TXT/JSON 格式勾选/取消 → `record_formats` 同步；全部恢复 | 通过 |
| “保存和棋棋谱”开关 → `record_draws` 同步；恢复 | 通过 |
| 红胜/黑胜/和棋文件夹**直接键入文本** → 落盘（修复前不生效）；再改回 | 通过（修复后回归） |
| 三个“选择…”按钮 → 原生文件夹选择对话框 | 通过（打开选择器，用系统对话框交互） |

### 3.5 主题 / 模块 / 系统

| 检查项 | 结果 |
|---|---|
| 四个主题卡片：墨玉→夜蓝（整窗变蓝）→宣纸（浅色）→朱砂→墨玉，`ui.theme` 每次同步 | 通过 |
| 密度：舒适→紧凑（布局收紧、按钮重排）→舒适，`ui.density` 同步 | 通过 |
| 模块“思考过程”取消勾选 → `enabled=false`，主区隐藏；重新勾选恢复 | 通过 |
| 对局记录“位置”改为主区域 → `zone=main`；“恢复默认布局” → 五个模块回到默认位置/启用 | 通过 |
| 语言：简体中文→English（顶栏/菜单/棋盘/提示等切换）→日本語→한국어→Tiếng Việt→ไทย→Русский→简体中文，`ui.language` 每一步同步 | 通过 |
| “阻止设备睡眠”勾选 → `ui.prevent_sleep=true` 且状态“已启用（窗口运行期间生效）”；取消后恢复未启用 | 通过 |

### 3.6 棋盘

| 检查项 | 结果 |
|---|---|
| 走棋模式：点红兵（e3）出现选中圆环与合法目标点；点 e4 完成走子，“轮到黑方行棋”，FEN 经“复制”读回为 `…/9/4P4/… b - - 1 1` | 通过 |
| 撤销：回到初始局面，FEN 恢复 | 通过 |
| 摆棋模式：棋子调色板（红/黑各 7 种）、擦除、行棋方切换 | 通过 |
| 擦除黑卒 a6 → 棋盘少一子、提示“已清空 a6”；撤销恢复 | 通过 |
| 在 e5 放置红马 → 棋盘出现红马；此时“设为起始局面”被正确拒绝：“局面不合法…双方必须各恰有一个将/帅…”（红马超出合法数量）| 通过 |
| 撤销非法摆棋后“设为起始局面” → `game.initial_fen` 写入实际 FEN | 通过 |
| “清除起始” → `initial_fen` 移除，提示恢复标准开局 | 通过 |
| “重置” → 回到标准初始局面并显示提示 | 通过 |
| 走棋/摆棋模式切换、右侧提示文案、当前 FEN 复制 | 通过 |

### 3.7 导入、云库、历史棋谱

| 检查项 | 结果 |
|---|---|
| “导入单个棋谱…” → 系统文件对话框 → 选 `samples/sample_games.pgn` → 通知“已从 1 个文件导入 2 个局面/棋谱”，列表出现两局 | 通过 |
| 导入列表：每项显示 `[结果] 名称 · 着数` + 预览 / 初始 / 终局 按钮 | 通过 |
| 列表“预览” → 预览窗口打开（示例红方 vs 示例黑方 红胜(1-0) 将死、步数 0/1、着法“车六平五”）| 通过 |
| 预览“自动播放” → 自动前进到 1/1，当前着“车六平五”，棋局高亮 | 通过 |
| 预览“关闭预览” → 预览窗口关闭，主棋盘未被改动 | 通过 |
| 列表“初始” → 主棋盘载入该局 InitialFEN（`4k4/1N1R1R3/…`），提示“来自棋谱 … #1 的初始局面” | 通过 |
| “查询当前棋盘” → 云库返回 1/1 达到阈值，显示“红方视角 +29999 ｜ 分差 29999 ｜ 推测步 帅五…”，点“载入棋盘”载入云库结果 | 通过（真实 chessdb.cn 联网） |
| “历史棋谱”：列出棋谱目录中的 PGN/TXT/JSON（含从临时目录找回的 3 份旧棋谱），按“查看”可预览 | 通过 |
| “刷新” | 通过（重新扫描目录）|

### 3.8 对局流程（模拟引擎，慢速 350ms/步）

| 检查项 | 结果 |
|---|---|
| “开始对战”：控制台显示第 N/M 盘与轮次、进度条、状态“对局进行中”，顶栏徽标同步 | 通过 |
| 实时同步：棋盘刷新、轮到方、余时倒计时、深度/评分、中文推测步思考流面板显示“NPS … · 推测步：…” | 通过 |
| 对局记录：`着法记录 · N 步` 完整列表（实测 46→55→74 步不截断），滚动条可见、可向上回看更早着法（实测从第 3~4 步滚到第 1~2 步）| 通过 |
| 已完成对局：逐条卡片（盘号、结果、步数、已导出份数、查看、红黑方、终止原因），最新在前，全部随侧栏滚动 | 通过 |
| 暂停：点击后顶栏显示“已暂停”、按钮变“继续”、控制台“对局已暂停；点“继续”恢复”、思考面板回到等待 | 通过 |
| 继续：恢复“对局进行中”，着法继续推进 | 通过 |
| 停止：回到“等待开始”+ 通知“对战已停止；已经完成的对局棋谱仍保存在棋谱目录。”；已完成的盘次/棋谱保留 | 通过 |
| 停止后出现“上次对局未完成 … 继续上次对局 / 放弃续赛”横幅 | 通过 |
| “放弃续赛”：横幅消失，`match_session.json.status=abandoned`，历史/棋谱保留 | 通过 |
| 正常跑完 2/4 盘：状态“对战结束”、进度满、统计（分胜负/和棋/棋谱份数）正确 | 通过 |
| 棋谱落盘：`guitest/records/draw` 等配置目录出现 PGN/TXT/JSON（每盘 3 份），不再出现在 `%TEMP%/enginepk/runs/records` | 通过 |

### 3.9 关闭重开 → 续赛

| 检查项 | 结果 |
|---|---|
| 对局进行中关闭窗口（点标题栏 ×，触发 on_exit 保存）→ `match_session.json` 为 `active`、记录已完成盘数/当前盘着法与局面 | 通过 |
| 重新打开 → 顶部恢复横幅“上次对局未完成 已完成 k/N 盘 …”，恢复历史对局、着法列表、棋盘、比分与进度 | 通过 |
| 点“继续上次对局” → 控制台进入运行并只下剩余盘次（从第 k+1 盘开始），已恢复的历史保留并追加新盘 | 通过 |
| 续赛完成后 `status=completed`、盘数/积分榜/棋谱清单正确（实测 0/2→续赛→2/2 完成；此前另测 2/6→续赛→6/6 完成）| 通过 |
| 重启后任务已完成 → 显示“上次对局已完成 …”，不再出现续赛横幅 | 通过 |
| 首启从旧 `%TEMP%/enginepk/runs/records` 找回 3 份旧棋谱到当前配置棋谱目录（不覆盖已有）| 通过 |
| 存档损坏/缺失的健壮性（单元测试：损坏返回 Err、空文件 Ok(None)、`.tmp` 原子替换）| 通过 |

### 3.10 预览窗口（对局记录 / 导入 / 历史棋谱）

| 检查项 | 结果 |
|---|---|
| 对局记录每盘“查看” → 打开该盘预览（含红黑方/结果/终止原因/元数据）| 通过 |
| 上一步/下一步/⏮/⏭/自动播放/点击中文着法跳转 | 通过 |
| “把当前局面载入棋盘” → 预览关闭，主棋盘载入该步局面 | 通过 |
| “关闭预览”/窗口 × 关闭 | 通过 |
| 多局 PGN 切换（预览标题与 moves 对应）| 通过（单元测试 + sample_games 两局）|
| 历史棋谱 TXT（皮卡鱼旧档）中文着法解析回放 77 步 | 通过（上一轮验证，0.2 沿用同一 `RecordView` 代码并通过单元测试）|

## 4. 测试中发现的问题与处理

| # | 问题 | 严重度 | 处理 |
|---|---|---|---|
| 1 | “棋谱”设置 → 红胜/黑胜/和棋文件夹的**文本输入框**修改后不保存（`menu_records` 从 config 克隆 `game` 后只跟踪格式/和棋开关的 changed，忽略了 TextEdit 的 `.changed()`；只有“选择…”按钮生效）| 中（用户无法直接输入/粘贴自定义目录）| 已修复：`dir_picker_row` 返回 (edited, picked)，`menu_records` 将 edited 计入 changed 并写回配置；重新构建后在 0.2 GUI 实跑验证（`records/red_win_custom` 写入成功，再改回 `records/red_win`）|

非阻断观察（已在文档中说明，未在 0.2 修改）：

- 非中/英语界面下，少数由状态栏/棋盘操作直接拼接的中文提示（如“已重置为标准初始局面”）未走 i18n，仍显示中文；核心菜单/按钮/标签均已本地化。
- 导入列表行在窄侧栏下较拥挤（按钮仍可点击）。
- 界面“查看/预览”只读预览使用与主棋盘相同的绘制函数，不影响主棋盘。

## 5. 未自动化 / 受限项

- “拖放文件导入”：受 CUA 能力限制未做真实拖拽；其底层走的是与对话框相同的 `import_paths`（文件对话框导入已实测通过，导入解析由单元测试覆盖）。
- “选择…”原生文件夹对话框：已打开验证，但未在系统对话框里完成逐级目录点选（直接文本编辑路径已实测通过）。
- 其它 5 种语言的下拉/组合控件布局：只验证了语言切换后 `ui.language` 与界面切换（见 3.5），没有逐语言逐按钮截图核对翻译完整性。
- 多平台：Windows x64 为主机全量测试；Linux/macOS 仍由 CI 做编译检查（未在对应系统启动窗口）。
## 6. 0.3.0 增补：版本显示与检查更新

### 6.1 自动化与 CLI

- 新增 `tests/update_check.rs`：**7 项通过 + 1 项联网测试（默认忽略）**。覆盖 `parse_version`（`v0.3.0`/`0.3`/`v0.3.0-rc.1`/旧式 `v0.1beta`/build metadata/非法输入）、`is_newer`（正式版 > 同号预发布；旧 beta 不算更新）、`evaluate_release`（有更新/已最新/领先版本/缺资产与缺元数据的降级）、`parse_release_response`（GitHub JSON 样例、草稿/缺 tag/坏 JSON 报错）、本地 HTTP 服务模拟的 `check_from_url` 200/404/坏 JSON。全量 `cargo test --all-targets`：**66 passed, 2 ignored**。
- 联网 ignored 测试：`cargo test --test update_check -- --ignored --nocapture` → `current=0.3.0 latest=v0.1beta available=false ... ok`（访问 `api.github.com` 成功；验证时 GitHub 上最新 Release 仍是 v0.1beta）；云库 ignored 测试同前通过。
- CLI 实跑（最终 release `dist/enginepk.exe`，0.3.0）：
  - `enginepk --version` → `enginepk 0.3.0`
  - `enginepk check-update` → 打印“EnginePK 当前版本：v0.3.0 / GitHub 仓库：… / 最新 Release：v0.1beta（EnginePK v0.1beta）/ 发布时间 / 已是最新版本。”，退出码 0。
  - `enginepk check-update --json` → 可被 `ConvertFrom-Json` 解析，`current_version=0.3.0`、`latest_tag=v0.1beta`、`update_available=false`、含 `release_url/notes/assets/download_url`。
  - 用本地替身（`ENGINEPK_UPDATE_API=http://127.0.0.1:18765/latest` 返回 v9.9.9）→ 输出“发现新版本：v9.9.9（当前 v0.3.0）…当前平台下载：…”；最终发布版重新用未注入端点的构建（确认二进制不含 18765 端口，默认请求真实 GitHub）。

### 6.2 GUI 实跑（0.3.0 release 构建）

| 检查项 | 结果 |
|---|---|
| 顶栏 EnginePK 字标旁显示 `v0.3.0`，悬停提示当前版本与“系统”菜单入口 | 通过 |
| “系统 → 关于与更新”：显示“EnginePK 当前版本 v0.3.0”、`https://github.com/Gumingjie0312/EnginePK`、“复制仓库链接”按钮、“检查更新”按钮，未检查时显示“尚未检查更新。” | 通过（v0.3.0 时期截图，已随 1.3.0 界面更新替换） |
| 点击“检查更新”（真实 GitHub）→ 完成后显示“已是最新版本（当前 v0.3.0；GitHub 最新发布 v0.1beta）”、“打开 Releases 页面”按钮；顶部通知同步提示 | 通过（v0.3.0 时期截图，已随 1.3.0 界面更新替换） |
| 发现新版本分支（构建时注入本地替身端点返回 v9.9.9）→ 显示“发现新版本 v9.9.9（当前 v0.3.0）”、发布时间、Release 说明摘要，出现“下载新版本 / 打开发布页面 / 复制下载链接”三个按钮；顶部通知“发现新版本 v9.9.9（当前 v0.3.0）…” | 通过（v0.3.0 时期截图，已随 1.3.0 界面更新替换；为测试用假发布数据） |
| “复制下载链接”→ 剪贴板为替身返回的当前平台下载地址（`…/enginepk-9.9.9-windows-x64.zip`） | 通过 |
| 失败分支：停掉替身服务后再点“检查更新”→ 面板显示红色“检查更新失败：无法连接 GitHub：http://127.0.0.1:18765/latest: Connection Failed…”并可稍后重试；界面不崩溃 | 通过 |
| 只查询、不自动下载或安装（代码路径只发 GET `/releases/latest` 并在点击时打开链接） | 通过 |

说明：该功能仅使用 `api.github.com` 公共只读接口，未认证请求受 GitHub 速率限制（403 时界面会给出提示）；不会下载/执行任何资产。

## 7. 1.0.0 增补：图标接入与引擎思考箭头

### 7.1 自动化测试

- `cargo test --all-targets`：**71 passed, 2 ignored**（新增 5 项单元测试全部通过；忽略项仍为联网云库与联网 GitHub Releases 检查）。
- `thinking_arrow::tests`（3 项）：主变第一选 `h2e2` 的正确格号与中文 UCI 输出；空 PV、`(none)`、`0000`、出界与原地不动一律拒绝；黑方着法/被己方棋子阻挡的着法/红炮已离开旧位置后的过期 `h2e2` 均被 `from_pv` 拒绝，而走后黑方合法应着可显示。
- `gui::icon::tests`（2 项）：编译时内嵌的 `assets/icon.png` 解码为 256×256 RGBA（像素数与透明圆角/中心不透明像素校验）；坏字节返回错误而非 panic。

### 7.2 窗口实拍（实际 `enginepk-gui` 窗口，内置 UCI 模拟器，ink 主题）

- 测试目录独立于工作区，配置两个 `enginepk.exe mock-uci --delay-ms 9000 --style solid` 档案，开始对战后由真实 GUI 事件循环接收 CLI JSONL。为在无桌面输入授权下验证，临时 QA 驱动自动触发开始对战，并在箭头出现后请求 egui 帧缓冲截图；**QA 驱动随后已从源码完全移除并重新构建最终二进制**。
- 红方前台思考：截图（1.2.0 时期，已随 1.3.0 界面更新替换；2640×1760）。棋盘标题显示“轮到红方行棋”与“思考箭头：炮八进七 · 深度 2”；玉色箭头从红炮原位（h2）正确指向其炮击的黑马（h9），箭杆带圆尾，三角箭头叠在目标棋子上仍清晰，说明 UCI 首着坐标到棋盘方向的映射正确。
- 黑方前台思考（等待红方走完）：另一次实拍显示红方着法落地后旧箭头消失，棋盘标题变为“轮到黑方行棋”“思考箭头：车1平2 · 深度 2”，箭头从黑车水平指向左侧被吃的红炮；证明走子清旧箭头与黑方视角/横向方向均正确（测试图未纳入文档）。
- 顶栏品牌位直接显示内嵌原图的贴图：玉色圆角底、象牙色圆环、透明圆角外区与中心金点清晰，不再是与 PNG 有细微差异的手绘矢量。
- Windows 资源验证：`ExtractIconExW` 对新 release 的 `enginepk-gui.exe` 与 `enginepk.exe` 均返回 `icon_groups=1` 且可提取大/小图标；旧 `dist` 版本为 0。`objdump -h` 可见 `.rsrc` 节；`windres` 生成的资源对象位于构建输出目录。
- 1.0.0 版本号核对：`enginepk --version` 输出 `enginepk 1.0.0`；发布工作流的六个资产名与 `scripts/package.ps1` 的本地包名均为 `enginepk-1.0.0-*`；`tests/update_check.rs` 断言 `CARGO_PKG_VERSION == "1.0.0"`。

### 7.3 限制

- 未对四种主题、全部语言逐一截图；箭头颜色使用主题的 `jade` 强调色并带随明暗主题变化的阴影，截图为默认墨玉主题。正式对局（非模拟器）的多个 `multipv` 行遵循同一规则：只绘制 `multipv 1`（缺省视为 1）且经合法性校验的前台首选着。
- 操作系统级窗口/任务栏标题栏未纳入 egui 帧缓冲截图；其图标由同一 `window_icon()` RGBA 解码，并已通过可执行文件资源提取验证。macOS/Linux 的窗口图标使用同一运行时路径；可执行文件图标资源仅在 Windows 目标嵌入。

## 8. 1.1.0 增补：批量测试、UCCI、复盘、日志与安装包

### 8.1 自动化测试

- `cargo test --all-targets`：**100 passed, 2 ignored**（忽略项仍为联网云库与联网 GitHub Releases 检查）。
- 新增单元测试：`stats.rs`（Elo 0.75 ≈ +190.85、置信区间/LOS、全胜全负、SPRT 上下界与全和棋）、`opening.rs`（FEN/moves 解析、坏行报错、确定性随机、盘间变化、配置校验）、`engine::protocol`（UCI/UCCI 握手与 `go wtime/btime` vs `go time/opptime`）、`engine_log`（日志尾部与崩溃报告内容）。
- 新增端到端测试（`tests/engine_flow.rs`）：`probe --protocol ucci` 探测并以 UCCI 红方 + UCI 黑方完成整盘；随机开局同种子两次运行一致且不同于标准开局、开局库报告标签；SPRT 在两引擎全胜场景提前结束并输出 `stats.sprt.decision=accept_h1`；JSON 棋谱含 `evaluations` 且 `RecordView` 可回读；引擎崩溃写出 `.log` 与 `_crash.txt` 诊断。
- 续赛测试：`ResumeState.results` / `MatchSession.results` 持久化逐盘结果，续赛后逐对统计和 SPRT 与完整运行一致；旧存档缺少 `results` 时按空列表兼容。日志目录 `records/logs` 不干扰“未完成盘次不新增棋谱”的断言。
- 日志开关测试：`GameConfig` 旧配置缺省 `engine_logs=true`；`engine_logs=false` 的崩溃场景不创建 `records/logs`（无 `.log` 或 `_crash.txt`），且不发出带路径的 `EngineDiagnostic`；CLI `--no-engine-logs` 同样关闭并正常完成对局。

### 8.2 功能验证

- CLI：`enginepk --version` → `enginepk 1.1.0`；`probe --protocol ucci` 输出 UCCI 模拟器选项；`run --opening-mode random --random-plies 4 --sprt --sprt-elo0 0 --sprt-elo1 50` 可用；人类可读模式打印 Elo/CI/SPRT 与引擎日志路径。
- GUI（1.1.0 源码 + 真实 egui 窗口，mock 引擎，临时自捕获驱动验证后已移除）：统计模块显示“UCCI 红方 3/0/3/0、50.0%、-0.0 [-0.0, -0.0] ±0.0、LOS 50.0%”与逐对交手数据；顶栏显示 `v1.1.0`；状态栏显示随机开局（“炮二进四 马8进7 炮八平三 马7退5”）；左侧“引擎日志与诊断”模块列出各盘引擎原始日志并可点击“打开日志目录”“打开日志”；截图（1.1.0 时期，已随 1.3.0 界面更新替换）。评估曲线在统计模块中由 `evaluation_points` 实时绘制、预览窗口绘制 `RecordView.evaluations` 并可跳到最大转折点（数据由自动化测试覆盖）；UCCI 添加引擎窗口协议选择与统计/诊断 UI 通过同一构建加载验证。验证结束后 QA 自捕获代码已完全移除。
- 安装包：Linux runner 用 `scripts/package-linux.sh` 构建 `.deb` 与 `.rpm`（`dpkg-deb --root-owner-group`、`rpmbuild -bb`），macOS runner 用 `scripts/package-macos.sh` 生成 `EnginePK.app` 与 `.dmg`（`hdiutil create/verify`）；release 工作流同时保留 zip 与 tar.gz 并生成 `SHA256SUMS-1.1.0.txt`。本地 Windows 运行 `scripts/package.ps1` 产出 `enginepk-1.1.0-windows-x64.zip` 与本地校验文件。

### 8.3 限制

- 置信区间为正态近似（样本少时偏宽、全胜/全负无有限界，显示 ±∞）；SPRT 为简化三项分布近似，仅对恰好两个引擎启用。
- UCCI 仅实现探测、握手、`position`、`go`、`time/opptime`、`bestmove/info` 常用子集；不支持后台思考与 UCCI 特有命令（`banmoves` 等）。
- 评估曲线只记录前台 `multipv 1` 首选着评分；无评分信息的引擎/棋谱不会凭空生成评估。

## 9. 1.2.0 增补：双箭头、双视角局势图、NPS 悬停、引擎联赛、并行对局与全页设置

- **自动化**：`cargo test --all-targets` 为 **100 passed, 2 ignored**；`schedule.rs` 覆盖圆桌轮转/场次校验；`config_ui.rs` 覆盖联赛与并行盘数校验、随机开局/相对开局库快照；`engine_flow.rs` 新增 `parallel_batches_are_interleaved_but_committed_in_schedule_order`：两引擎 `--parallel-games 3` 时首批 3 个 GameStart 都早于首个 GameEnd、5 盘 GameStart/GameEnd 编号唯一、Progress 始终 1,2,3,4,5、红黑归属与棋谱路径不串；三引擎单循环联赛 `parallel_games=2` 时前两盘同时开始、Progress 1,2,3、积分总和与 3 盘 × 2 引擎一致。
- **界面验证**：并行调试 GUI 实拍显示“并行对局 本批 2 盘”总览（#01 当前查看、#02 查看按钮/最后一步/行棋方），焦点盘保留自己的棋盘与两枚引擎箭头；联赛实拍显示积分榜、4 引擎对战关系图（亮蓝进行中/灰待赛/已完成）与节点分数。关系图点击逻辑为 `league_relation_graph -> open_game_view -> focus_parallel_game / open_record_file`，聚焦切换不共享棋步/思考/计时字段。QA 自捕获驱动交付前已移除。
- **局势图平滑验证**：`smooth_chart_curve` 用 Fritsch–Carlson 端点修正 + 内部加权调和平均的 PCHIP 插值（每段 12 个采样点）。`chart_smoothing_passes_every_node_without_dropping_to_zero` 验证：曲线经过 5 个真实节点；节点 y∈[94,106] 的曲线不越过该值域（正值不出现 0）；平坦 50 节点保持水平。图表绘制前还按 ply 排序去重，避免导入 JSON 顺序错乱产生锯齿。
- **记录查看统一与局势图竖针/点击验证**：`preferred_history_record_path` 与 `preferred_record_path`（JSON 优先回退）把“对局记录”的查看切到与下方“历史棋谱”相同的归档文件和 `open_record_file`。`draw_evaluation_chart(ui, points, current_step, clickable) -> Option<u32>` 横轴按步数（`ply-1`），统计传 `last_moves.len()`、复盘传 `step`；实拍 debug GUI（仅统计模块、单盘）显示右侧琥珀色竖针、当前点红/蓝圆环、右上角 `当前分数 红方视角 +0.22 · 黑方视角 -0.22`，走子后针随当前步移动到右侧。预览图表点击返回目标 step 直接定位；统计图表点击经 `open_current_game_review_at` 打开当前对局只读预览并定位，不改主棋盘。所有 8 处 `hover_position_preview` 调用链都追加 `PointingHand` 光标（仅样式，无点击动作）。修复 Linux/macOS 发布 CI：`tests/config_ui.rs` 开局快照测试改用系统临时目录绝对路径；本地 100 项通过。QA 自捕获驱动交付前已移除。
- **XQB / OBK 与并行统一开局验证**：新增 `rusqlite` bundled；`xqb_keys_decode_to_legal_positions_and_load_from_sqlite` 用 xqbook 示例 key 断言解码为初始局面和 `1c2c4` 局面并从 SQLite `book` 表读取；`obk_zobrist_matches_known_initial_key_and_import_traverses_book` 断言初始键 `7101337512282506414` 与公开已知值一致，并创建 `bhobk` 表（3 个节点）从初始局面 BFS 遍历得到 3 个开局、读取 memo 标签；`parallel_batch_shares_the_same_random_opening_seed` 与 `parallel_batch_shares_one_random_opening_and_next_batch_reseeds` 验证同一并行批次每盘 `GameStart.initial_fen` 和随机走法相同（后续盘标签含“本批统一”），下一批按新批首重新抽取；另更新 GUI/CLI 帮助与文件选择器 XQB/OBK 过滤。QA 自捕获驱动交付前已移除。
- **停止三分支与未完成棋谱续下验证**：`partial_games_resume_from_current_position_and_clocks` 用并行 3 盘的基准对局取每盘前两步构造 `ResumeState.partial_games`，续赛后 3 个 GameStart 都带 `resume_moves`（2 步），不出现 ply1/2 的 MovePlayed，首个新着为 ply3，首个 TurnStart 恢复保存的 15,000/16,000 ms，最终完成 3 盘；`session_resume_state_carries_partial_games_and_legacy_current_game` 验证多盘 partial_games 排序/去重、旧存档 current_game 回退及 ended 过滤。
- **Pikafish 提前 ponder bestmove 回归**：`early_ponder_bestmove_is_kept_for_the_next_turn` 用 mock `--early-ponder-at` 在 `go ponder` 后立刻返回 bestmove，确认 runner 将其暂存并在预测命中时直接采用、不产生超时；此前的 `resume_session`/`engine_flow`/`config_ui` 全量 100 项通过。
- **顶部设置页与联赛编排验证**：debug GUI 实拍确认点击“对战”后，顶栏以下显示全高度设置页面，五个分组（赛制、开局方式、时间控制、对局选项、当前棋规说明）全部完整可见且底部留白充足，右上“收起设置”按钮可用；顶栏新增“联赛”选项卡，页面显示启用勾选框、名称、赛制下拉、并行盘数、已启用摘要（4 位棋手·3 轮·6 场·并行 2 盘）与“开始联赛”按钮。`menu_league` 与 `league_module` 均改为改动即刻写回配置（`changed`/`draft != applied` → 自动 apply），解决“点启用没反应”。QA 自捕获驱动交付前已移除。
- **本轮界面验证**：debug GUI 实拍确认对战设置已重排为分组卡片（赛制、开局方式、时间控制…），开局方式显示“关闭（初始局面）/ 开局库 / 随机开局”三段按钮且“随机开局”选中时显示随机半回合数与种子；停止确认框（标题“停止对战并保存进度？”、继续对战/停止并保存进度按钮、任务保存与当前盘重开提示）版式紧凑。QA 自捕获驱动交付前已移除。开启下拉弹层后的选项点击修复由 `any_popup_open` 判断与 `selectable_value` 开局按钮共同覆盖；配置快照端到端测试仍验证随机/相对开局库在 GUI 运行路径实际生效。
- **实拍验证**（debug GUI + 临时自捕获驱动，交付前已完全移除）：石墨主题主界面显示左右两枚引擎箭头（红方虚线、黑方当前搜索实线）、红/黑方思考模块内独立 NPS 框读数 `1.56M` / `2.55M`（k/M 紧凑格式）、更紧凑的左侧引擎卡片与原生风格顶栏；“对战”菜单可滚动并显示“随机开局（随机走 N 步）”、半回合数与种子；联赛模块显示赛事流程、当前联赛、积分榜、分轮赛程/结果；统计模块的当前盘双视角局势图显示红/蓝两条折线及左右刻度。截图保存在临时验证目录，未纳入发布包。
- **行为说明**：当前行棋方箭头为实线（搜索主变首选着）；另一方保留上一手首选着作为虚线参考；启用后台思考时，后台方显示 PV 第二着推演的预计应着。落子动画 220–240ms 缓出，目标交点带外圈落点；暂停/停止/终局不显示箭头，换盘/加载局面不播放动画。联赛开启时总盘数自动更改为 `legs × n(n-1)/2`，用户修改循环次数后必须点击“应用联赛设置”才生效。

## 10. 1.3.0 增补：停止三分支、未完成棋谱续下、皮卡鱼修复与界面收起

- **自动化**：`cargo test --all-targets` 为 **100 passed, 2 ignored**。新增 `session_resume_state_carries_partial_games_and_legacy_current_game`（多盘未完成棋谱随存档保存、排序去重、旧存档 `current_game` 回退、`ended` 过滤）、`parallel_partial_games_resume_from_current_position_and_clocks`（并行 3 盘取基准前两步构造 `partial_games`，续赛 3 个 GameStart 均带 2 步 `resume_moves`，无 ply1/2 的 MovePlayed，首个新着为 ply3，首个 TurnStart 恢复 15,000/16,000 ms，最终完成 3 盘）、`early_ponder_bestmove_is_kept_for_the_next_turn`（mock `--early-ponder-at`，`go ponder` 后立即返回 bestmove，runner 暂存并在预测命中时直接采用，不产生超时/错误事件）；`config_ui` 新增“诊断模块默认置底 + 旧顺序归一化置底”断言。
- **手工验证**：两个解压目录的实际对局产生 `logs/crashes` 后，用日志中的真实局面单独运行最新 Pikafish，确认 `go ponder` 后约 3ms 即返回 bestmove（不再等 ponderhit/stop），与修复后行为一致；`enginepk.exe --version` 输出 `enginepk 1.3.0`。

## 11. 1.3.1 增补：规则审查与“若犯规则强行变招”

- 全量 `cargo test --all-targets`：**103 passed, 2 ignored**。
- 新增 `chinese_long_chase_counts_check_evasion_and_unpin_threats`：用联赛第 16 盘的实际循环复现（黑 车3平4 将 → 红 帅六平五 → 黑 车4平3 → 红 帅五平六），`classify_cycle` 得红方 `Chase`、黑方 `None`，中规第三次重复判黑胜 `perpetual_chase`。
- 新增 `force_change_move_rejects_perpetual_check_move_and_continues`：mock 引擎支持 `searchmoves` 后，开启 `force_change_move` 时长将循环的违例着法被拒绝，对局继续超过第 8 步，产生「强行变招」日志，终局不再是被判 `perpetual_check`（犯例方是下一手要走的一方）。
- 新增 `force_change_move_rejects_the_movers_long_chase_and_retries`：用联赛第 16 盘的实际循环，第 8 步红方走成第三次重复（犯例方就是刚走子的一方）时该着被拒绝并重搜，对局继续，终局不再是 `perpetual_chase`。
- 手工：核对第 16 盘着法与裁决（红车 a9→c9 黑象、红象 e2→c4 黑车均为走后新出现的合法吃子威胁）；皮卡鱼 2026 在 `Repetition Rule=ChineseRule` 下对同局面给 `mate 1`，`AsianRule` 下 `cp 0`（详见 docs/RULES.md 第 10.1 节）。

## 12. 1.3.2 增补：并行对局滚动补位

- `parallel_games` > 1 的调度从“整批等齐”改为滚动：任意一盘结束就立即开始赛程里的下一盘（最多 N 盘在跑），成绩按赛程顺序提交已完成前缀，SPRT 在提交后判定并停掉仍在跑的对局。新增 `parallel_rolling_starts_next_game_when_one_finishes`：3 引擎单循环（第 1 盘慢、第 2 盘快、第 3 盘慢），并行 2 时断言第 2 盘结束 < 第 3 盘开始 < 第 1 盘结束，Progress 仍为 1,2,3。
- 引擎结果在 `shutdown_engines` 之前通过 `on_outcome` 回调交给调度器（否则 quit 最多 450ms 的等待会拖慢补位）。
- 全量 `cargo test --all-targets`：**104 passed, 2 ignored**。

## 13. 1.3.3 增补：并行总览全量对局与积分榜/Elo 实时更新

- `sync_parallel_focus` 不再裁剪 `parallel_games` 到 16 盘：并行总览按盘号列出本次任务全部对局（进行中 + 已完成）。
- GUI 新增 `refresh_live_standings()`：在 `GameEnd`（焦点盘与后台盘两条路径）和 `Progress` 后，按 `completed_games` 的全部已完成盘重算 `scoreboard` 与 `match_stats`（Elo / 置信区间 / LOS），滚动并行下乱序完成的盘也能立即反映；Progress 到达后仍以官方值刷新。
- 全量 `cargo test --all-targets`：**104 passed, 2 ignored**（GUI 状态逻辑无自动化用例，按代码走查 + 现有测试回归验证）。

## 14. 1.3.4 增补：左侧棋谱导入支持 XQB / OBK 开局库

- 全量 `cargo test --all-targets`：**105 passed, 2 ignored**。
- 新增 `opening_book_xqb_and_obk_files_import_as_positions`（tests/import_cloud.rs）：临时 SQLite 分别构造 XQB `book` 表（初始局面 Key + Memo 中炮）与 OBK `bhobk` 表（初始局面 Zobrist + h2e2 vmove），`import::import_file` 返回 1 条局面项，start_fen / final_fen 为初始局面，名称含 XQB / OBK 与 memo，moves 为空。
- 文件选择器 `pick_record_file` / `pick_record_files` 过滤器新增 xqb / obk / book，标题改为“棋谱 / 局面 / 开局库”；`src/import.rs::import_file` 按扩展名分发，`.xqb` / `.obk` / `.book` 走 `opening::load_book(path, INITIAL_FEN)`。
