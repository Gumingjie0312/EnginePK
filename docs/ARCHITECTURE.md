# EnginePK（机斗）架构、事件与扩展指南

## 1. 设计目标

1. **窗口轻、跨平台**：`enginepk-gui` 使用 egui/eframe 的 glow OpenGL 后端，Windows/Linux/macOS 同一套 Rust 代码；不嵌入浏览器、不带运行时。窗口只做配置、棋盘呈现、导入/云库界面与子进程控制。
2. **规则可验证**：棋种逻辑独立、纯 Rust、可单元测试；通用对战层不含象棋棋子/走法。
3. **协议稳定**：CLI 的 JSONL 是窗口与外部工具的唯一运行契约；CLI 人读输出与 JSONL 分开。
4. **容易扩展**：棋种实现 `Variant`；导航/导入/云库/主题与规则解耦；UI 模块有配置文件模型。

## 2. 运行时序

```text
用户点“开始对战”（单行设置栏右侧，位于对局数/状态徽标旁）
  │
  ▼
GuiApp::start_match
  ├─ AppConfig::validate_structure + resolve（绝对引擎路径、三类棋谱目录、输出目录）
  ├─ 保存配置（原 config.json）
  ├─ 写运行快照 %TEMP%/enginepk/runs/run-<pid>-<id>.json（Windows；其他 OS std::env::temp_dir）
  │    （ResolvedConfig::to_config 已把引擎路径与三类棋谱目录固化为绝对路径）
  ├─ 新建任务存档 match_session.json（config.json 同目录）；事件到达时节流写入
  └─ 隐藏启动: enginepk run --config <snapshot> --events jsonl
                    stdin = piped  (pause / resume / stop)
                    stdout = JSONL MatchEvent → 读取线程 → GUI 事件应用
                    stderr = 诊断 → 仅异常退出时显示给用户
                          │
                          ▼
                run_match::<Xiangqi>
                  ├─ build_schedule_with_swap(selected, total_games, swap_colors_each_game)
                  ├─ 每盘:
                  │    GameStart → 启动红/黑两个 UCI 子进程
                  │    uci → 收集 id/option → uciok → setoption → isready
                  │    ucinewgame → isready → EngineReady
                  │    TurnStart → position/go（或 ponderhit） → Thinking*
                  │      Thinking 同时带 raw（原 UCI）、summary（NPS+中文推测步）、pv_notation
                  │    bestmove → 校验/落子/扣时/加秒 → MovePlayed → judge
                  │    若终局 → 按结果/AI 规则选择目录 → 每格式写棋谱 → GameEnd(record_paths[]) → Progress
                  │    quit/超时强杀两个引擎
                  └─ Status(Finished|Stopping) → MatchEnd → 进程 exit(0)
```

`GuiApp::poll_workers` 每帧 `try_recv` 工作线程消息，`poll_child` 用 `try_wait` 回收子进程，不阻塞 UI。`on_exit` 先把任务存档写盘，再向 CLI 发 `stop`，最多等 700ms，再 kill，并删除临时快照。CLI 启动引擎子进程时 Windows 使用 `CREATE_NO_WINDOW`；Linux/macOS 直接 `Command`。

**续赛**：窗口重新打开时读取 `match_session.json`，恢复历史对局、着法列表、积分榜、棋盘与统计；`status == active` 且 `finished_games < total_games` 时在主区域顶部显示“继续上次对局”提示条。点击后 `resume_last_match` 用存档里的配置快照 `resolve`，把 `MatchSession::resume_state()` 写成临时文件并启动 `enginepk run --config <snapshot> --resume <resume-state> --events jsonl`。CLI 的 `run_match_with_resume` 校验续赛状态、跳过前 `finished_games` 盘（`ScheduledGame.number` 与轮次/先后手保持不变），把已完成成绩写入 `ScoreBook` / `MatchSummary`，因此之后的 `Progress`、`MatchEnd`、盘号与用时的都是累计值。被中断的未完成盘不发 `GameEnd`、不计成绩；续赛从 `partial_games` 的当前盘面检查点继续（见第 12 节）。`status == completed` 时不再提示续赛；`abandon_session` 只把状态置为 `abandoned` 并保留已显示的历史与棋谱文件。
**旧版临时棋谱找回**：旧版窗口把相对 `record_dirs` 交给了写在 `%TEMP%/enginepk/runs` 的快照，棋谱因此落在 `%TEMP%/enginepk/runs/records/{red_win,black_win,draw}`。`GuiApp::new` 调用 `session::recover_legacy_temp_records`（内部 `recover_records_from` 可测试）把其中 `.pgn/.txt/.json` 复制回当前配置的棋谱目录（不覆盖已存在文件）。

## 3. 核心模块

### 3.1 `src/variant`

- `Color::{Red, Black}`：先手/后手（其他棋种可映射 White/Black）。
- `RuleSet` 七种：`Chinese`、`Asian`、`TianTian`、`World`、`Computer`、`AllowChase`、`NoJudgement`，JSON 代码分别为 `chinese/asian/tian_tian/world/computer/allow_chase/no_judgement`。`RuleSet::all()` 与 `summary_zh()` 供界面/CLI 使用。
- `EndReason`：`checkmate/stalemate/perpetual_check/perpetual_chase/cycle_violation/threefold_repetition/fivefold_repetition/repetition_draw/sixty_move_rule/tian_tian_move_limit/insufficient_material/move_limit/time_forfeit/illegal_move/engine_error`。
- `RecordFormat::{Pgn,Txt,Json}`：由棋种 `render_record(format, …)` 分派。
- `RecordMeta`：事件/地点/日期/轮次/盘号/红黑/结果/终止中文与代码/详细说明/棋规/起始 FEN/时间控制/剩余用时/软件名。
- `ClockState`：`remaining_ms[2]`、`increment_ms`、`move_time_ms: Option<u64>`；`go_command(ponder)` 生成 UCI `wtime/btime/winc/binc/movetime`。
- `GameView { initial, positions, moves }`：只读轨迹，`positions.len() == moves.len()+1`（`GameView` 派生 Copy 对借用结构存在泛型约束，跨多次调用可各自构造）。
- `Variant` trait：局面/走法/FEN、`apply_move`、`judge`、**`pv_notation(position, pv)`**（主变转中文/可读）、**`render_record(format, meta, view)`**、`engine_position_command`。
- `AnyVariant`：当前只有 `Xiangqi`；CLI 顶层按 `variant` 分派到 `run_match(&variant, …)`。

### 3.2 `src/variant/xiangqi`

- `board.rs`：90 格、FEN 校验、伪合法着、将军/将帅照面/牵制过滤、`apply_legal` 维护 rule60/回合；`pub(crate)` board 字段供 GUI 摆棋直接修改（写入前保留快照，切换模式/设起始时 FEN 校验）。
- `rules.rs`：`classify_cycle` 输出 `Conduct`（中规用）与 `AsiaFinding`（亚规/世规用），`judge_cycle` 实现传统六套规则裁决表；`tian_tian_patterns` 从当前向前扫描至最近吃子，按稳定棋子 ID 统计连续将军/捉同一子及参与棋子（`TtKind::{PureCheck,PureChaseSame,AlternateCheckChase}`），`tt_verdict` 应用天天象棋的 6/12/18 回合、互长将/互长捉和棋、长将方禁招、五重复和、总 400 步等简化规则；`judge` 处理无合法着、子力不足、循环、自然限着。
- `notation.rs`：中文纵线记谱。红方汉字数字、黑方阿拉伯数字；车/炮/兵/将直行进退写步数，马/相/仕斜行写到目标纵线番号（如 `马8进7`）；同线同兵种按前/中/后消歧，兵 4+ 用前/二/三/后。`parse_notation(position, text)` 通过枚举全部合法着法并比较规范记谱来解析中文记谱（找不到或有歧义返回 `None`），供 TXT 棋谱回放使用。
- `record.rs`：`render_pgn`（ICCS + 中文注释）、`render_txt`（中文排版 + 中文着法表 + 起始/最终 FEN）、`render_json`（`schema: enginepk.xiangqi.record/v1`，逐着 ICCS/中文/FEN）。

### 3.3 `src/engine`

- `options.rs`：`EngineOption { name, kind: Check|Spin|Combo|String|Button, default_value, min, max, vars }`；`validate(value)`；`is_builtin`。
- `parser.rs`：纯函数 `parse_option_line`、`parse_search_info`、`parse_bestmove`。
- `probe.rs`：`enginepk probe` 同步发 `uci`、收 `id/option/uciok`、退出并回收，带超时。
- `process.rs`：`UciEngine::spawn(side, serial, path, args, Sender<EnginePacket>)`；stdout/stderr 读取线程；`PacketKind::{Line,BestMove,Stderr,Closed}`；`shutdown` 先 `quit` 等 450ms 再 kill。
- `mock.rs`：`mock-uci` 子命令，内置 UCI 模拟引擎。支持完全 UCI 握手、选项、`position startpos|fen`、`go [ponder]`、`ponderhit`、`stop`；合法着生成使用本库象棋规则；风格 solid/aggressive/first/last/random；`--script` 强制合法着序列（后台思考预测错误被丢弃时不消耗脚本）；`--delay-ms`、`--illegal-at`、`--crash-at` 用于演示/测试。**不是棋力引擎**。自己的 id 为 `EnginePKMock 0.1`。

### 3.4 `src/match_runner.rs`

- `run_match<V: Variant>(variant, &ResolvedConfig, Sender<MatchEvent>, Receiver<Control>) -> Result<MatchSummary,String>`；`run_match_with_resume(..., resume: Option<&ResumeState>)` 在同样的总盘数/配对编排下跳过已完成盘次并累计成绩。`ResumeState { finished_games, decided, draws, red_wins, black_wins, records, scoreboard, elapsed_ms }` 可序列化，`validate(total_games)` 拒绝计数矛盾或已完成全部盘次的状态。CLI `run --resume <FILE>` 读取它。
- 每盘 `GameSession` 拥有自己的 UCI 包通道/暂存队列、两个 `EngineSlot`、轨迹、时钟、搜索模式 `Idle/Pondering/Active`、预测着法、暂停状态。
- 等待原语：
  - `wait_uciok`/`wait_readyok`：20ms 轮询控制输入，总截止时间 = 启动超时。
  - `wait_active`：同时转发双方 `info`，处理 Pause/Stop，截止时间 = 预算 + 200ms。
  - `wait_stale_bestmove`：预测错误发 `stop` 后消费旧 `bestmove`，2 秒超时判引擎错误。
- 控制：`Control::{Pause,Resume,Stop}` 通过独立 `mpsc` 通道输入（CLI stdin 线程解析文本后发送）。暂停在当前一步 `bestmove` 落地后生效；`enter_pause_if_requested` 先停止并消费任何 Ponder，再停在暂停循环里直到 Resume/Stop；暂停期间不启动新搜索也不转发思考/着法。停止时未终局盘不写文件、不发 GameEnd，MatchEnd.aborted。
- 选项下发：仅发送引擎声明过的选项；内建字段大小写不敏感映射到 `Threads`/`Hash`/`Ponder`（不存在则警告跳过）；其余 `custom_options` 经 schema 校验后发送；button 类型发送无 value 的 `setoption name <Name>`；未知自定义项警告跳过。
- **思考摘要**：`handle_engine_line` 解析 `info`，对活跃方用当前局面、对后台方用“当前局面 + 已发送的预测应着”作为主变起点，调用 `Variant::pv_notation`，最多取前 12 步（`MAX_PV_NOTATION`）。`build_thinking_summary` 生成 `NPS {千分位} · 推测步：{中文}`；NPS 缺失时用 `nodes*1000/time` 估算；无 PV 显示 `NPS … · 引擎正在计算…`；`info string` 转“引擎信息：…”并翻译 Pikafish 常见的处理器/线程/NNUE 文本。原 UCI 行写 `raw`，结构化 `info` 保留，中文 PV 写 `pv_notation`。
- **判定/计时**：`budget=min(remaining, move_time)`，200ms 通信宽限；宽限内返回接受并按实际耗时扣时（不扣成负数），超时判 `time_forfeit`；非法着/无着判 `illegal_move`，引擎退出/握手失败判 `engine_error`。
- **导出**：`finish_complete` 对和棋检查 `record_draws`；`write_records` 根据结果从 `ResolvedConfig.record_dirs` 选目录（红胜/黑胜/和棋三个用户目录），对 `record_formats` 每项调用 `variant.render_record`；文件名 `<时间戳>_xiangqi_g<盘号>_<红id>_vs_<黑id>_<结果>.<ext>`，冲突加 `__2..`；返回实际写出的全部路径与所在目录；写失败记 error 日志而不中断整场。
- `ScoreBook`：以已选引擎初始化；每盘更新 games/wins/losses/draws/points/red_games/black_games；输出 `progress.scoreboard` 与 `MatchEnd.scoreboard`。

### 3.5 `src/config.rs` 与 `src/events.rs`

- `AppConfig { variant, engines, selected, game, output_dir, ui }`；`GameConfig` 有 `record_formats`（默认全 3）、`record_draws`（默认 true）、`record_dirs {red_win, black_win, draw}`；`initial_fen` 可选。`ResolvedConfig::to_config()` 会把 `record_dirs` 固化为绝对路径——运行快照写在临时目录，若不固化，CLI 会把相对棋谱目录解析到临时目录。**`AppConfig::default()` / `default_for()` 不检测任何随包引擎**：`engines`、`selected` 均空；`enginepk init --engine` 或窗口才登记用户自备的引擎。发布脚本不复制引擎目录，`dist/` 无 `engines/`。
- `GameConfig.swap_colors_each_game: bool` 默认 true：`ResolvedConfig::schedule()` 调 `build_schedule_with_swap`，同一对引擎下一次相遇时交换红黑；关闭后两侧始终为 `selected` 中靠前者执红。`build_schedule` 保留为默认交换行为。`UiConfig { language, theme, density, modules: Vec<ModulePref>, cloud_score_threshold, prevent_sleep }`；`language` 为 `zh-CN`/`en-US`/`ja-JP`/`ko-KR`/`vi-VN`/`th-TH`/`ru-RU`（默认 `zh-CN`）；`ModulePref { id, enabled, zone }`，`zone: left|main|right`。模块现为 **5 个**：`engines`（引擎管理与所选引擎参数一体化）、`board`、`thoughts`、`history`、`records`。默认布局：`engines`、`history`、`records` 在左侧栏，`board`、`thoughts` 在主区；`prevent_sleep=false`。`normalize_modules` 会移除旧 `parameters` 并把其 enabled 合并进 `engines`，补齐缺失/去重；`validate_structure` 校验。`RecordDirs` 在 `resolve(base_dir)` 解析为 `ResolvedRecordDirs { red_win: PathBuf, black_win: PathBuf, draw: PathBuf }`；`ResolvedConfig` 另带 `ui`。
- `sync_rule_options(&mut AppConfig) -> Vec<RuleOptionSync>`：遍历引擎 `known_options`，找组合枚举选项（名称含 `rule` / `repetition` / `规则` / `棋规` / `重复`）且值集合含当前 `RuleSet` 的别名（如 `ChineseRule`、`AsianRule`、`SkyRule`/`TianTianRule`、`WorldRule`、`ComputerRule`、`AllowChase`、`NoJudgement`；匹配先去大小写/连字符/空格）。命中则把实际 `var` 原样写入 `EngineConfig.custom_options[option]`，返回变更供 GUI 提示；CLI `run` 在 resolve 前调用，GUI 在探测成功、切换棋规、开始前调用。无匹配值不动用户原设置。`Draw Rule`/`Rule60MaxPly` 等不会被误匹配（后者非 combo，前者无棋规别名）。
- 模块标签：`engines` 引擎管理、`parameters` 引擎参数、`board` 棋盘、`thoughts` 思考过程、`history` 对局记录、`records` 棋谱导入与云库。
- 事件定义见 `src/events.rs`；JSONL 字段为 snake_case，`Color` 为 `red/black`，`RuleSet` 为 `chinese/asian/tian_tian/world/computer/allow_chase/no_judgement`。

### 3.6 `src/import.rs`

- `import_file(path) -> Result<Vec<ImportedPosition>, String>`，`ImportedPosition { source, index, name, result, start_fen, final_fen, moves, info: RecordInfo }`；文件上限 16MB，UTF-8。`RecordInfo` 携带红黑方、赛事、日期、终止原因、说明、棋规、结果文字等展示用元数据（可选）。
- `.fen`/普通文本：逐行 FEN；`.txt` 机斗文本棋谱读取“起始局面（FEN）/最终局面（FEN）/结果”行并解析“着法（中文纵线记谱）”段落（每行用 `parse_notation` 解析为合法着法，遇到无法识别的记号停止），否则按 FEN 行。
- `.json`：递归支持数组、`positions`、`games`/`records` 数组、单局对象（`initial_fen/start_fen/fen/final_fen` + `moves` 字符串或 `{iccs}`）+ FEN 字符串数组；应用合法 ICCS 着法到最终局面。
- `.pgn`：词法扫描标签、`{}` 注释、`;` 行注释、嵌套变化括号、NAG、多行；按结果记号和下一个 `Event` 边界切分多局（`Game` 等前导标签不会误切）；`InitialFEN/FEN` 起始，`Result` 记录，仅应用合法 ICCS 四字符坐标，遇到非坐标/非法着停止推进并保留此前局面。无坐标但有 FEN 标签的 PGN 仍可导入为局面。
- 未识别扩展名按内容依次尝试 JSON→PGN 或 FEN→TXT→PGN（启发式）。

### 3.7 `src/cloud.rs`

- 端点 `http://www.chessdb.cn/chessdb.php`，`queryall&learn=1&showall=1&json=1&board=<FEN>`；`ENGINEPK_CLOUD_ENDPOINT` 可覆盖（便于自建代理或本地测试）。
- `parse_cloud_response(source, fen, body) -> CloudResult` 纯函数：本地 FEN 校验；解析 `status`（`ok`→取 `moves[]` 中 `score` 最大且最靠前的 `uci`；`invalid*`→`Invalid`；`unknown`/无着→`Unknown`；非 JSON/网络→`Error`）；`score_side` 为行棋方视角，`score_red = side_to_move==Red ? score : -score`，`advantage=|score_red|`；`best_move_chinese` 用 `Xiangqi::pv_notation`。
- `CloudResult::passes_threshold(threshold)` 仅在 `Found && advantage >= threshold` 为真；`query_positions(items)` 顺序批量查询（`MAX_CLOUD_BATCH=32`），每请求 connect 4s/read 6s/write 4s，失败以 `Error` 结果返回不崩。
- GUI worker 线程调用，`WorkerMsg::CloudFinished { query_id, results }` 回传；旧查询结果（id 不匹配）忽略。

### 3.8 `src/gui`

- `app.rs`：`GuiApp` 保存配置、UCI 探测任务、运行子进程、棋盘状态、导入队列、云库结果；`apply_event` 是 JSONL → UI 唯一入口；`draw_board_canvas` 用 egui Painter 绘制棋盘并返回点击格子；棋盘历史最多 200 用于撤销；`sync_board_from_fen` 处理 GameStart/MovePlayed 实况同步（MovePlayed 时把上一局面推入历史）；摆棋直接改 `board_position.board` 并允许暂时不合法，切回走棋/设为起始前用 `XiangqiPosition::from_fen(to_fen())` 校验。河界文字使用河带中线的同一 y（`point(file, rank 4/5)` 加减 `0.5*s`），楚河在左、汉界在右；旧的单独品牌标题 `header` 已移除。
- **思考箭头状态**：`ThoughtState` 除文本/深度/评分外保存 `arrow: Option<ThinkingArrow>`、`arrow_label`（同一 `info` 的 `pv_notation[0]`）与 `arrow_depth`。`apply_event` 仅在 `Thinking` 为非 pondering、`multipv` 缺省或为 1、`info.pv` 非空且事件方等于当前行棋方时更新箭头，`ThinkingArrow::from_pv` 用 `XiangqiPosition::is_legal_for` 验证首着；无效则清空。`TurnStart { ponderhit:true }` 若此前处于 Pondering 则保留已验证的箭头，其余回合开始先清空；`MovePlayed` 结束走子方思考并清箭头，`Status(Paused/Stopping/Finished)`、`GameEnd`、`MatchEnd`、`finalize_run`、`MatchStart/GameStart` 与停止按钮均清除。`visible_thinking_arrow()` 只在 `Running/Pausing`、当前行棋方模式为 `Searching` 且箭头仍合法时返回；`draw_board_canvas` 传给 `draw_board_canvas_inner`，由 `paint_thinking_arrow` 在棋子/将军光环之上画阴影、箭杆、圆尾与三角头。预览窗口固定传 `None`。
- `src/thinking_arrow.rs`：公开纯数据 `ThinkingArrow { from, to }`，`from_uci`/`from_pv`/`is_legal_in`/`uci`；不依赖 egui，便于单元测试与后续复用。`src/gui/modules.rs::board_module` 在棋盘标题处显示“思考箭头：中文着法 · 深度 N”徽标；`thought_panel` 的文本流不变。
- `modules.rs`（`app` 的子模块）：`update()` 只创建一行高分顶设置栏 `TopBottomPanel::top("enginepk_menu_bar")` 再进入主区，不再创建 `header` 面板。`menu_bar` 最左直接贴图显示已解码的 `assets/icon.png` 与 EnginePK 字标，随后为“引擎/对战/联赛/棋谱/棋盘/主题/模块/系统”八个按钮；右侧用右向左布局依次放 Start/Pause/Stop、状态徽标（`phase.label()` + `phase.colors()`）、`对局 已完成 / 总数`、规则/局时提示，因此品牌、对局数、状态都在同一设置栏；`transport_strip` 已无 “enginepk-gui → enginepk CLI → UCI engines” 字样。`draw_settings_page`：点击顶部设置选项卡时，`update()` 跳过左/中主面板，改为在 `CentralPanel` 中渲染占满顶栏以下区域的设置页；内容用 `ScrollArea::max_height(ui.available_height()-10)` 随窗口高度滚动，不再使用受可用高度限制的浮层，所以底部选项不会被截断。顶栏的选项卡在设置页打开时仍可直接切换，页首有“收起设置”按钮。设置页内 Checkbox/ComboBox/DragValue/主题卡片直接响应；新增顶栏“联赛”选项卡（`MenuKind::League`）即时配置联赛编排。菜单内容编辑所有设置；“对战”含**后台思考**开关与“每局交换红黑方”，切换规则会调用 `sync_rule_options` 并在状态栏显示匹配结果；“系统”含界面语言（简体中文/English/日本語/한국어/Tiếng Việt/ไทย/Русский）与阻止睡眠开关。`render_side_zone`/`main_zone` 根据 `config.ui.modules` 的 enabled/zone 渲染五个模块：`module_engines` 标题为“引擎管理与参数”，逐个画引擎卡片；`engine_card` 在卡片内部对 `selected` 的引擎直接调用 `engine_settings`（无自身背景/边框/重复名称），所以线程数、Hash、后台思考和 UCI 选项内嵌在所选引擎卡内，取消勾选即收起；旧的独立 `engine_parameters_section` 已删除。`board_module` 含棋盘、模式/编辑调色板/撤销/重置/起始控制；`records_module` 含导入、列表、云库阈值与结果；`transport_strip` 显示进度、状态、提示。主题菜单调用 `theme::apply_theme` 即时切换。界面文本通过 `crate::i18n::t(zh,en)`/`pick`/`rule_label`/`rule_summary`/`module_label` 选择当前语言（`src/i18n.rs`，AtomicU8 当前语言，核心词条含日/韩/越/泰/俄翻译表，未列长说明回退英文；窗口启动时由 `ui.language` 设置，系统菜单切换即时生效）；配置键/事件/UCI 协议文本不翻译。`theme.rs::install_cjk_font` 会加载主 CJK 字体以及系统日/韩/泰/西里尔/越南语回退字体。
- **应用图标**：`src/gui/icon.rs` 用 `include_bytes!("../../assets/icon.png")` 嵌入原始 256×256 PNG，`png` crate 解码为 RGBA；`window_icon()` 传给 eframe `with_icon`（窗口/任务栏），`color_image()` 在 `GuiApp::new` 中上传为 `icon_texture`，`menu_bar` 与 `about_and_update_section` 用 `Painter::image` 贴图。`assets/icon.ico` 为同一原图的 7 档多尺寸 ICO；`build.rs` 在 Windows 目标上定位 `windres`（支持 `WINDRES`、目标架构前缀、PATH、本地 `.tools` 与常见安装位置，找不到时仅警告并保留运行时图标），把 `assets/enginepk.rc` 编译为 COFF 资源对象并通过 `cargo:rustc-link-arg-bins` 链接进两个 exe，资源管理器/快捷方式也显示图标。`assets/enginepk.rc`、`assets/icon.ico` 随发行包 `assets/` 一并分发。
- `THIRD_PARTY_NOTICES.md`：直接依赖新增 `png`（MIT OR Apache-2.0），仅用于解码内嵌品牌图标。
- `sleep.rs`：`SleepGuard { active, child }`；`set(true)` 在 Windows 调用 `SetThreadExecutionState(ES_CONTINUOUS|ES_SYSTEM_REQUIRED)`，macOS 启动 `caffeinate -i -w <pid>`，Linux 启动 `systemd-inhibit --what=idle:sleep --who=EnginePK --why=... --mode=block sleep infinity`；`set(false)` 用 `ES_CONTINUOUS` 恢复或 kill/wait 子进程，`Drop` 自动释放。GUI 启动时若配置 `ui.prevent_sleep=true` 则启用，系统菜单切换即时生效。
- `theme.rs`：`Palette` 结构（含 board/thought 专用色），四套 `palette(name)`，全局 `CURRENT` + `p()`；`apply_theme(ctx,name,density)` 重建 egui 样式；CJK 字体按 Win/macOS/Linux 候选与 `ENGINEPK_FONT` 环境变量加载。`card()` 使用当前调色板。
- `platform.rs`：`rfd::FileDialog` 跨平台选择引擎可执行文件、单个/多个棋谱文件、文件夹。
- **显示名称 / 续赛 / 历史 / 预览（本次增强）**：
  - 引擎显示名称：`confirm_add_engine` 仅当输入框为空或是文件名原样预填（`typed_name == stem`）时才把 id 放进 `auto_name_ids`；`handle_probe_result` 只对该集合内的引擎采用自报名称（且自报名为空时不覆盖）。引擎卡片的“改名”编辑 `rename_engine: Option<(id, draft)>`，保存写回 `EngineConfig.name` 并移出 `auto_name_ids`。
  - 任务存档：`session: Option<MatchSession>`、`session_dirty`、`last_session_save`。`apply_event` 在 Status/MatchStart/GameStart/MovePlayed/Progress 标脏，在 GameEnd/MatchEnd 立即 `save_session_now()`；`update` 每 0.6s 节流写盘，`on_exit`/`finalize_run` 再写一次。`restore_session` 还原历史、着法、棋盘、统计与当前盘；`resume_banner`（主区顶部）→ `resume_last_match` → `launch_run(snapshot, Some(ResumeState))`。`MatchSession.current_game` 保存完整 `moves`（`MoveChip` 增加 `uci`，不再有 120 步截断）与 `board_fen`。续赛运行时 `resuming=true`，`MatchEvent::MatchStart` 不再清空已恢复的历史/统计。
  - 历史显示：`history_card` 的着法列表改为独立可滚动 `ScrollArea`（`stick_to_bottom(true)`、`max_height(360)`），**全部着法**按回合两列显示；已完成对局取消 6 列 `Grid` + 150px 内嵌滚动，改为逐条卡片式条目（`#盘号 / 结果 / 步数 / 查看 / 红黑方 / 终止原因 · 说明`）直接展开在侧栏中，随侧栏外层滚动。
  - 预览：`preview: Option<RecordPreview { views: Vec<RecordView>, view_index, step, opened_from, auto_play, last_tick }>`；`record_preview_window` 是 `egui::Window`，用 `draw_board_canvas_inner(..., allow_input=false, max_cell)` 只读绘制；有 `⏮ ◀ ▶ ⏭`、自动播放（`update` 中每 650ms 前进一步）、可点击的中文着法表格、“把当前局面载入棋盘”（`load_board_position`）与“关闭预览”。`draw_board_canvas` 现在只是 `draw_board_canvas_inner(..., true, 42.0)` 的包装。
  - 历史棋谱与导入：`refresh_archive_records` 调 `record_view::scan_record_dirs` 扫三个棋谱目录（去重、修改时间新在前）；`records_module` 的导入列表每项加“预览”，并新增“历史棋谱”列表（刷新 + 查看）；`history_card` 的“查看”按 PGN→JSON→TXT 选文件，`open_record_file` 找不到原路径时按文件名在 `archive_records` 中找回；`current_initial_fen` 记录当前盘起始 FEN 供存档还原。

### 3.9 `src/session.rs`

- `MatchSession { version, status: active|completed|abandoned, config: AppConfig, total_games, finished_games, decided, draws, red_wins, black_wins, elapsed_ms, records, scoreboard, history: Vec<SessionGameRow>, current_game: Option<SessionCurrentGame>, saved_at }`，`#[serde(default)]` 向后兼容；`load` 对缺失/空文件返回 `Ok(None)`、损坏返回 `Err`（GUI 提示但保留原文件），`save` 先写 `.tmp` 再 rename，`delete` 容忍不存在；`sanitized` 修正越界计数；`can_resume()/remaining_games()/next_game_number()/resume_state()`。
- `SessionMove { ply, side, uci, notation, check }`、`SessionCurrentGame { game, round, total_games, red, black, initial_fen, moves, clocks_ms, board_fen, ended }`、`SessionGameRow`。
- `resolve_record_dir(base_dir, raw)`；`recover_legacy_temp_records(base_dir, game)` → `recover_records_from(legacy_root, base_dir, game)`（测试用后者指定目录）。

### 3.10 `src/record_view.rs`

- `RecordView { title, source, name, index, red, black, result, result_label, termination, detail, date, event, rule, initial_fen, final_fen, moves, notations, positions }`：`from_imported(&ImportedPosition)` 用 `apply_legal` 重放合法 ICCS 着法并生成 `positions`（长度 = moves + 1）与中文 `notations`；`from_file(path)` 支持多局（返回 `Vec<RecordView>`）；`step_count()/position_at(step)/last_move_at(step)`。
- `ArchivedRecord { path, file_name, category, modified, size }` 与 `scan_record_dirs(&[(label, &Path)])`：只收 `.pgn/.txt/.json`，同文件去重（扁平目录模式），修改时间新在前。

### 3.11 `src/update.rs`（版本显示与检查更新）

- 常量：`REPO_OWNER = "Gumingjie0312"`、`REPO_NAME = "EnginePK"`、`REPO_URL`、`RELEASES_URL`、`LATEST_RELEASE_API_URL = "https://api.github.com/repos/Gumingjie0312/EnginePK/releases/latest"`、`RELEASES_API_URL`、`CURRENT_VERSION = env!("CARGO_PKG_VERSION")`。
- 纯函数：`parse_version(text) -> Option<ParsedVersion { major, minor, patch, stable }>`（支持 `v0.3.0`、`0.2.1`、`0.3.0-rc.1`、旧式 `v0.1beta`；预发布排在同号正式版前）；`is_newer(latest, current) -> bool`；`platform_asset_needle()`（如 `-windows-x64.`）/`pick_download_asset(assets)`；`evaluate_release(&ReleaseInfo, current) -> UpdateInfo`；`parse_release_response(body, current)`（拒绝草稿/缺 `tag_name`/坏 JSON）。
- `UpdateInfo { current_version, latest_tag, latest_version, release_name, release_url, notes, published_at, prerelease, update_available, download_url: Option<String>, assets: Vec<ReleaseAsset> }`，`ReleaseInfo` 只声明 GitHub Releases 用到的子集（`#[serde(default)]` 容错）。
- 网络：`check_for_update()` → `check_from_url(&endpoint(), CURRENT_VERSION)`，`ureq` Agent（connect 6s / read 12s / write 6s，UA `EnginePK/<版本>`，`Accept: application/vnd.github+json`）。非 2xx 映射为中文说明（404 = 仓库还没有已发布的正式版；403 = 可能触发未认证速率限制；429 = 过于频繁）。`ENGINEPK_UPDATE_API` 环境变量可覆盖 URL（自建代理/测试；本地 HTTP 服务测试走这条路径）。TLS 由 `ureq` 的 `tls` feature（rustls + webpki-roots）提供。
- CLI：`enginepk check-update [--json]`（`main.rs::check_update_command`）——成功打印当前版本、最新 Release、是否有更新/发布页面/当前平台下载地址，`--json` 输出 `UpdateInfo`；失败 `Err(anyhow!("检查更新失败：…"))`（非零退出码），`--json` 时先输出 `{"error", "current_version", "repository"}`。
- GUI（`gui/app.rs` + `gui/modules.rs`）：`GuiApp { update_checking: bool, update_result: Option<Result<UpdateInfo, String>> }`；`WorkerMsg::UpdateFinished { result }` 由后台线程返回（`start_update_check()` 克隆 `worker_tx`/`ctx` 起线程调 `crate::update::check_for_update()`）；`poll_workers` 收到结果后取消 `update_checking` 并设置 `notice`（发现新版/已是最新/失败）。`update_checking` 为真时 `poll_workers` 以 80ms 周期 `request_repaint_after` 维持 spinner 动画。
- 顶栏 `menu_bar` 在 EnginePK 字标后显示 `v{CURRENT_VERSION}`（悬停说明与“系统”菜单入口）；`menu_system` 末尾调用 `about_and_update_section`：显示当前版本、`REPO_URL`、“复制仓库链接”、“检查更新”按钮（检查中 spinner + 文案）；`Some(Ok(info))` 且 `update_available` 时显示新版本号/发布时间/正文前 6 行摘要（`truncate_chars(…, 420)`）与“下载新版本 / 打开发布页面 / 复制下载链接”，已是最新显示提示与 Releases 页面按钮，`Some(Err)` 显示红色错误 + 重试建议。链接经 `gui/platform.rs::open_url(url)` 用系统默认浏览器打开（Windows `cmd /C start "" url`（CREATE_NO_WINDOW）；macOS `open`；其它 Unix `xdg-open`；只接受 http/https）。只查询，不自动下载/安装。

## 4. JSONL 事件契约

所有事件有 `type`；字段定义见 `src/events.rs`：

| type | 关键字段 |
|---|---|
| `status` | `state`: `initializing/running/pausing/paused/stopping/finished`, `game?`, `finished_games`, `total_games`, `message` |
| `match_start` | `software`, `version`, `variant`, `rule`, `total_games`, `time_control {game_time_ms,increment_ms,move_time_ms?,ponder}`, `engines[]`, `schedule[]` |
| `game_start` | `game`, `total_games`, `round`, `red`, `black`（EngineBrief: id/name/threads/hash_mb）, `rule`, `initial_fen`, `time_control` |
| `engine_ready` | `game`, `side`, `name`, `author`, `option_count`, `threads`, `hash_mb`, `ponder_supported`, `ponder_enabled` |
| `turn_start` | `game`, `ply`, `move_number`, `side`, `remaining_ms`, `move_time_ms?`, `budget_ms`, `ponderhit` |
| `thinking` | `game`, `side`, `name`, `ply`, `pondering`, `final_info`, **`raw`**, **`summary`**, **`pv_notation[]`**, `info?`（depth/seldepth/multipv/score/nodes/nps/hashfull/time_ms/pv） |
| `move_played` | `game`, `ply`, `move_number`, `side`, `uci`, `notation`, `fen`, `remaining_ms`, `elapsed_ms`, `captured`, `check`, `by_ponderhit` |
| `game_end` | `game`, `result`: `red_win/black_win/draw`, `winner?`, `reason`, `reason_label`, `detail`, `plies`, **`record_paths[]`**, `record_dir?`, `remaining_ms[2]` |
| `progress` | `finished_games`, `total_games`, `decided`, `draws`, `red_wins`, `black_wins`, `scoreboard[]` |
| `log` | `level`（debug/info/warn/error）, `message` |
| `match_end` | `total_games`, `finished_games`, `decided`, `draws`, `red_wins`, `black_wins`, `aborted`, `records[]`, `scoreboard[]`, `elapsed_ms` |
| `error` | `message`, `fatal`（保留） |

- 1 基计数：`game` 从 1 开始，`ply` 是半回合序号，`move_number=ceil(ply/2)`。
- stdout 只输出事件；人类模式是另一套中文格式。stdout 初始化阶段非 info 行/引擎 stderr 走 `log(debug)`。JSONL 写入线程每行 flush。
- 示例 `thinking.summary`: `NPS 1,142,200 · 推测步：车九退一 将5进1`；`pv_notation`: `["车九退一","将5进1"]`；`raw`: `info depth 2 seldepth 4 multipv 1 score cp 14 nodes 109 ... nps 1141200 ... pv a9a8 e8e9`（mock 示例）。

## 5. 棋盘、导入与云库数据流

```text
GameStart/MovePlayed ──sync_board_from_fen──▶ board_position / board_history / last_move
                                           └─▶ draw_board_canvas 每帧绘制（live 时控件只读）
用户点击棋子/目标格 ──handle_board_click──▶ 合法着则 apply_legal，或摆棋直接改 board
导入文件 ──import::import_file──▶ imported_positions[] ──初始/终局──▶ load_board_position
              └─ RecordView::from_imported ─▶ record_preview_window（只读回放，不污染主棋盘）
对局记录 / 历史棋谱“查看” ──RecordView::from_file──▶ record_preview_window
云库按钮 ──start_cloud_query──▶ 工作线程 cloud::query_positions ──CloudFinished──▶ cloud_results[]
                                                  └─ 按 |score_red| >= ui.cloud_score_threshold 过滤展示
云库结果“载入棋盘” ──load_board_position──▶ 棋盘可编辑 ──设为起始局面──▶ game.initial_fen
```

棋盘坐标：`board_position.board` 索引 `rank*9+file`（rank 0 红方底线，file 0 = a，8 = i）；绘制时屏幕 y 轴反向 `(9-rank)*s`。`draw_board_canvas` 的 `size = (available_width/10.2).clamp(27,42)`；UI 卡片先把棋盘居中；点击映射为最近交叉点（欧氏距离 ≤ 0.52*s 且 round 后在 a-i/0-9 内）。棋子字符来自 `notation::piece_short_name`。被将军的当前行棋方将/帅加 `red_soft` 光环。边沿编号只画上下两行，按红方视角右起为一：上沿中文数字 `九 八 七 六 五 四 三 二 一`，下沿阿拉伯数字 `9 8 7 6 5 4 3 2 1`；旧的 a–i、罗马数字与左侧 0–9 标签均已删除。河界文字使用河带中线（`point(2,4)-0.5s` 与 `point(6,5)+0.5s` 的 y 相同），均在中央河带内。

## 6. 新增棋种/协议检查清单

1. 在 `src/variant/<name>/` 实现本地类型和 `Variant`；外部只通过 FEN/走法字符串与 UCI 通信。
2. `judge` 按该棋种返回 `Verdict`；`pv_notation` 把 UCI 主变转为该棋种可读记谱（必须保证不合法着时优雅截断）；`render_record(Pgn/Txt/Json)` 返回相应文本。`RuleSet` 如不适用可在 UI/配置层过滤或忽略。
3. 在 `AnyVariant::from_id` 登记；CLI 顶层按 `resolved.variant` 分发到 `run_match::<Chess>(&Chess, …)`；`AppConfig::validate_structure/resolve` 的棋种白名单、`default_for`、GUI 规则下拉/棋盘模块按棋种扩展。
4. 若使用不同协议（如 UCCI）：新增 `engine/<protocol>.rs`，把 `GameSession` 中的发送/接收抽象成 transport trait；probe/mock 也可按协议扩展。
5. 在 `tests/` 添加棋种走法/循环、记录格式往返、导入/云库解析测试，再运行 `cargo test` 与跨目标 `cargo check`。

## 7. 跨平台与依赖

- Rust 依赖：`anyhow`、`chrono`、`clap`、`serde`/`serde_json`、`eframe`（egui/glow + x11/wayland）、`rfd`（原生文件对话框）、`ureq`（纯 HTTP 查询云库，无 TLS，可用 `ENGINEPK_CLOUD_ENDPOINT` 指向 HTTPS 代理）。Windows 无额外 `windows-sys` 直接依赖，原生对话框由 rfd 提供。
- `src/gui` 在所有桌面 OS 编译；GUI 子系统属性仅 Windows 启用（`#![cfg_attr(windows, windows_subsystem = "windows")]`）；子进程创建 `CREATE_NO_WINDOW` 仅 Windows；其余路径/进程/字体逻辑可移植。
- Release profile：`opt-level="s"`、`lto="thin"`、`codegen-units=1`、`strip=true`、`panic="abort"`。
- `.github/workflows/ci.yml` 三系统 `cargo fmt --check` + `cargo test --all-targets` + `cargo build --release --bins`；本地 Windows 主机运行测试与 GUI，Linux/macOS 交叉 `cargo check`（仅编译检查，未在目标 OS 启动窗口）。

## 8. 1.1.0 架构补充

- **批量统计**：`src/stats.rs` 提供纯函数 `rate_statistics`、`sprt_status`、`compute_stats` 与可序列化 `MatchStats`；`MatchEvent::Progress` / `MatchEnd` 带 `stats`。`MatchSummary`、`ResumeState.results`、`MatchSession.results` 保存 `GameRecord { red_id, black_id, result }`，保证续赛后逐对统计和 SPRT 连续。恰好两个已选引擎且 `game.sprt.enabled` 时，每盘后检查 `SprtDecision`，非 `Continue` 即提前结束并写出 `sprt_decision`。
- **开局库/随机开局**：`src/opening.rs` 解析文本开局库（FEN 行 / `moves ...` 行），`game_seed(seed, game_number)` 使用 SplitMix64 保持确定性；`random_opening` 从基础 FEN 走合法半回合。`run_match_with_resume` 每盘调用 `prepare_opening` 得到本盘 `initial_fen`/`opening` 标签，`GameSession::engine_position_command` 使用本盘 FEN。
- **UCCI**：`src/engine/protocol.rs` 定义 `Protocol`；`initialize_side` 按 `EngineConfig.protocol` 发送 `uci/ucci`、`ucinewgame` 可选；`go_command` 为 UCCI 生成 `go time/opptime/increment`；`parse_search_info_for` 兼容 UCCI 无 `cp` 评分；`probe_engine_with_protocol` 与 `mock-uci` 的 `ucci` 分支用于探测/端到端测试。
- **评估曲线**：`EvaluationPoint` 在 `handle_engine_line` 中对前台 `multipv 1` 评分转成红方视角，`GameSession.evaluations` 写入 `RecordMeta.evaluations` → JSON `evaluations` → `RecordView.evaluations`；GUI 统计模块实时绘图，预览窗口显示曲线和最大转折跳转。
- **日志诊断**：`src/engine_log.rs` 写 `records/logs/*.log` 与 `records/logs/crashes/*_crash.txt`；`GameSession::diagnose_crash` 在超时/非法着/EngineError 时发 `EngineDiagnostic`；GUI 诊断模块列出并可打开文件。`GameConfig.engine_logs`（默认 true）控制 `initialize_side` 是否创建 `EngineLog`；为 false 时 `slot.log` 为 None，所有日志写入/崩溃报告与 `EngineDiagnostic` 均短路且不创建 `logs/`。
- **GUI 性能**：`GuiApp.board_valid_cache` 按 FEN 缓存合法局面；`thought_panel` 用 `ScrollArea::show_rows` 虚拟化并固定最新行高亮；`poll_workers` 批量取出消息并合并同一方连续的 `Thinking` 事件。GUI 新增 `stats`、`diagnostics` 模块（共 7 个）。
- **发布/安装包**：`.github/workflows/release.yml` 的 `meta` job 从 `Cargo.toml` 读取版本，构建 job 产出 zip/tar.gz 后由 `scripts/package-linux.sh` 生成 `.deb`/`.rpm`、`scripts/package-macos.sh` 生成 `.app`+`.dmg`，release job 生成 `SHA256SUMS-<version>.txt`；Linux 启动器与 macOS `.app` 使用用户目录配置并通过 `ENGINEPK_CONFIG_DIR` 初始化。

## 9. 1.2.0 架构补充

- **思考箭头**：`ThoughtState` 同时保存当前搜索 `arrow`、已走出的 `last_arrow` 与后台预计应着 `ponder_arrow`；`GuiApp::displayed_arrows()` 生成两侧 `BoardArrow`，`paint_thinking_arrow` 支持透明度与虚线。`GuiApp::arrow_badge` 生成棋盘标题中的红/黑方着法标签；`last_arrow` 在 `MovePlayed` 时更新，`stop_thinking` 不清除它。
- **落子动画**：`BoardMoveAnimation { piece, from, to, started, duration }` 在 `sync_board_from_fen` / 手动走子时创建；`draw_board_canvas_inner` 跳过目标点上的静态棋子，用三次缓出曲线 + 轻微抬起 + 缩放绘制移动棋子，目标外圈显示落点；`update()` 在动画期间请求 16ms 重绘。预览窗口不播放动画。
- **思考流/NPS/悬停**：`Thinking` 事件现在计算 `last_nps`（`nps` 或 `nodes/time_ms`）、`last_predicted_fen`（顺序合法推演 PV），`ThoughtLine.predicted_fen` 保存每行终点局面；`compact_nps` 输出 k/M。NPS 框只出现在 `thought_panel`（红/黑方思考模块的头部右侧），左侧 `engine_card` 不显示 NPS 且内边距/字号/间距更紧凑、文件名并入元信息行。`hover_position_preview` 在提示框中复用 `draw_board_canvas_inner` 绘制 270px 迷你棋盘，用于 NPS 框、思考行、左侧 MoveChip（新增 `fen_after`）与复盘着法列表。`poll_workers` 合并连续 Thinking 时保留最后一条带结构化 `info` 的事件与最后一条总体事件，避免尾部 `info string` 覆盖 NPS/箭头。
- **双视角图**：`EvaluationPoint::plot_value_for(side)` / `display_for(side)` 提供两方视角；`draw_evaluation_chart` 在同一 `plot` 中画 `plot_value_for(Red)` 与 `plot_value_for(Black)` 两条镜像折线，带图例、网格、双向刻度与双方评分 tooltip；实时和复盘共用。
- **联赛**：`LeagueConfig` 挂在 `GameConfig.league`；`schedule::build_league_schedule` 用圆桌旋转法生成轮次（单循环/双循环，1..=4 legs）、第一循环贪心平衡执色并后续反转；`AppConfig::schedule`/`ResolvedConfig::schedule` 在联赛模式验证 `total_games == legs × pairs`；`GuiApp.match_schedule` 保存 MatchStart 的赛程，`league_module` 显示流程/设置/积分榜/赛程并调用同一 `start_match`。新增 `league` 模块 id（`MODULE_IDS.len()==8`，默认主区）。
- **原生视觉**：`theme::palette` 四套低饱和中性色；`apply_theme` 统一 widget 圆角 3、卡片 8、窗口 6、菜单 4，`card()` 为 8；按钮 `primary/secondary/danger` 为 4px 圆角、32/30px 高；`menu_button` 为扁平选项卡 + 选中底部细线；设置弹窗内容放入 `ScrollArea` 并在 `ResolvedConfig::to_config` 绝对化相对开局库路径。

## 10. 并行对局与联赛关系图

- **执行模型**：`GameConfig.parallel_games`（1..=8，默认 1）由 `match_runner::play_game_batch` 按“完整批次”并发执行。每盘 worker 有自己的 `play_one_game` / `GameSession`、独立 mpsc 控制通道、独立引擎进程与序列号；协调器把全局 Pause/Resume/Stop 广播给批次内仍存的槽位。`GameSession.status_finished_games` 使用批次开始前的基线（不再用 `game.number-1`），避免并行时 UI `finished_games` 虚高。整批全部结束后才按 `PreparedGame` 顺序提交结果、`Progress`、统计与 SPRT；两引擎/联赛共用同一调度。
- **GUI 并行状态**：`ParallelGameState` 按盘号保存 `red/black/initial_fen/board_position/board_last_move/last_moves/thoughts/evaluation_points/clocks/finished/result/result_label`；`current_game` 是焦点盘。`apply_event` 用 `event_game` 判断：焦点盘走原详细事件路径，后台盘走 `apply_background_event`（只更新该盘棋盘/着法/状态/结果，不动焦点 thoughts/last_moves）。`focus_parallel_game` 切换焦点时只复制该盘状态；`sync_parallel_focus` 在焦点事件后回写镜像。`completed_games` 以盘号为键，`Progress` 时 `rebuild_game_results` 只取 `<= finished_games` 的盘号按顺序重建 `game_results`（GameEnd 不再直接 push）；`history` 在每次 GameEnd 后按盘号排序；`MatchEnd` 以权威 `finished_games` 裁掉异常/停止时多出来的临时记录。并行总览 `parallel_overview` 位于棋盘模块上方。
- **联赛关系图**：`league_relation_graph` 由 `schedule` 收集唯一引擎名作圆环节点（分数来自 standings），`BTreeMap<(usize,usize),Vec<&ScheduledSummary>>` 分组；同一对多循环用 `bend=(idx-(legs-1)/2)*26` 的二次贝塞尔弧线错开。颜色取 results/live_games：红/蓝=红/黑胜、灰=和棋、亮蓝=进行中、暗灰=待赛；`point_to_segment_distance` 做连线悬停命中，tooltip 显示盘号/轮次/红黑/结果，点击返回盘号，由 `GuiApp::open_game_view` 决定 `focus_parallel_game`（内存中）或 `open_record_file`（已归档）；总览与联赛 fixture `live` 标志均取并行状态而不是只看焦点盘。
- **开局库格式与并行批次种子**：`opening.rs` 新增 `rusqlite` 读取 SQLite。XQB：`load_xqb_book` 读 `book.Key`，`xqb_key_to_fen` 按“空格 1 bit、棋子 1+4 bit”的 MSB 位流解成 90 格合法 FEN（大写=红方、red-to-move 规范局面）。OBK：`obk_zobrist(position)` 用 `src/opening/obk_zobrist.rs` 的 3584 项表（chess*256+c90_square；红方行棋 XOR PLAYER_RED）计算 `vkey`，`load_obk_book` 从 `base_fen` BFS：按 key 查 `bhobk` 行，`obmove` 高/低字节经 `(row+3)*16+(col+3)` 转棋盘坐标，`apply_legal` 得到子局面；只遍历可达位置，支持 `vkey` INTEGER/REAL 位模式/文本。`prepare_opening_with_seed_game(..., game_number, seed_game_number)` 在线程批次准备时由 `match_runner` 传 `pending_games[cursor].number`，同批每盘同 FEN/同随机走法；`prepare_opening` 仍按本盘盘号兼容顺序模式。
- **设置面板**：`settings_section` 统一生成 `panel_alt` 圆角描边分组卡片；`menu_match` 重排为赛制→开局方式→时间控制→对局选项→棋规说明。开局方式使用 `selectable_value` 三段按钮；模式参数（开局库路径/选择…/随机半回合数/种子）按模式显示并 `changed -> self.config.game` 即刻落盘。顶部菜单由 `draw_settings_page` 在 `CentralPanel` 中全高显示（无需浮层/点击外部关闭），`update()` 在 `open_menu.is_some()` 时用设置页替换左/中主面板。`MenuKind::League` 的 `menu_league` 使用局部副本编辑联赛 enabled/name/legs/parallel，帧末 `changed` 时立即写回 `config.game.league`、`parallel_games`，启用时把 `total_games` 设为 `league.total_games(count)`；主区 `league_module` 同样检测 `draft/applied` 差异后自动 `apply=true`，消除了必须另点“应用”才生效的问题。
- **记录查看与局势图**：`preferred_history_record_path(paths, archives)` 先按归档列表当前顺序找同路径条目（即下方“历史棋谱”的同一份），找不到再 `preferred_record_path`（JSON→PGN→TXT）。`draw_evaluation_chart(ui, points, current_step, clickable) -> Option<u32>`：统计面板传 `last_moves.len()`、预览传 `step`；评估点以 `ply-1` 作横轴，`max_step` 至少包含当前步，`current_point` 取不大于当前步的最近点；琥珀竖针+红蓝圆环+右上角双方 `display_for` 分数。`Sense::click` + `response.clicked()` 由指针 x 反算目标 step 返回；预览直接改 `preview.step`，统计模块在 `theme::card` 闭包外调用 `open_current_game_review_at` 构造当前盘 `RecordView`（从 `last_moves.fen_after` 重建 positions、评估点齐全）打开 `RecordPreview`，不回写主棋盘。所有 `hover_position_preview` 调用链追加 `on_hover_cursor(PointingHand)`，只改光标。
- **停止确认**：`GuiApp.stop_confirm_open` 由顶部“停止”按钮置位，`stop_confirm_window` 绘制无标题栏居中 Window（继续对战 / 停止并保存进度）；确认后 `perform_stop` 先把 `session.status` 置为 Active 并 `save_session_now()`（sync_session 写入已完成成绩/棋谱/当前盘 moves/board），再发送 CLI `stop`、进入 Stopping；`running` 结束或 phase 完成后窗口自动消失。当前盘若未完成会在续赛从该盘初始局面重开（`finished_games` 推进语义不变）。

## 11. 局势图平滑

- `smooth_chart_curve(&[Pos2]) -> Vec<Pos2>`：PCHIP（Fritsch–Carlson）单调三次 Hermite，先计算相邻节点斜率、用端点修正与内部加权调和平均控制切线，每段采样 12 点后逐段画线。曲线严格经过真实节点、不越出相邻节点 y 值域，避免在正值节点间过冲/下探到 0 的假节点。`draw_evaluation_chart` 入口按 ply 排序并去重，节点圆点仍画在原始位置。

## 12. 停止模式与未完成棋谱续下

- `perform_stop(save_record: bool)` 先 `send_control("stop")`：保存路径在此后仍为 Running 时 `save_session_now()`（clock_display 扣当前思考时间），再进入 Stopping；不保存路径把 `session=None`、`session_dirty=false` 并删除 `match_session.json`。`GameSession::abort_outcome`/`stop_all_engine_search` 给 Red/Black 所有非 Idle 搜索（前台或 ponder）发 `stop` 并清空 search 模式；`shutdown_engines` 在 quit 前再发一次 stop。
- `PartialGameResume { game, initial_fen, moves: Vec<ResumeMove>, clocks_ms, evaluations }` 存入 `ResumeState.partial_games`（serde default，旧续赛 JSON 兼容）；`MatchSession.partial_games: Vec<SessionCurrentGame>` 由 `sync_session` 从焦点 top-level 快照 + `parallel_games` 非 finished 状态收集（当前盘用 clock_display，背景盘用各自 clocks；当前盘避免重复；`focus_completed` 看 completed_games/history/parallel finished），`resume_state()` 对旧存档回退 `current_game` 并过滤 ended/空棋谱。
- `run_match_with_resume` 建 `partial_by_game`；批次准备对对应盘读取保存的 initial_fen/已走着法并 `validate_partial_moves`，不重抽开局；`GameStart` 增 `resume_moves/resume_evaluations/resume_clocks_ms`。`GameSession::new` 返回 Result，用 `variant.parse_move/apply_move` 重放并填充 positions/moves/move_texts/clocks/evaluations；GUI 用 `move_chips_from_resume` 恢复 last_moves/fen_after/棋盘/评估/时间，状态栏显示“继续未完成棋谱”，并延迟首次自动保存到 GameStart 到达之后；`restore_session` 同时重建并行总览的未完成盘。未完成棋谱不写归档文件；正常完成时 `write_records` 拥有全部着法。

## 13. 列表收起、日志置底、并行状态与 early ponder

- `default_module_prefs` 把 `diagnostics` 放到最后；`AppConfig::normalize_modules` 在读取旧配置时把已在任意位置的 `diagnostics` 再移动到末尾。`GuiApp.collapsed_sections: HashSet<String>` 仅运行时保存收起状态；统一 `collapse_toggle_button` 输出 ASCII 箭头：`>` 展开 / `v` 收起（悬停提示中文/英文说明）。已接入：`engines.list`、`thoughts.panels`、`history.scoreboard`、`history.moves`、`history.completed`、`board.parallel`、`records.imported`、`records.archive`、`records.cloud`、`league.standings`、`league.fixtures`。
- `parallel_overview(&mut self)`：按 `(finished, game)` 排序（进行中在前）；进行中行琥珀色边框/`● 进行中`，已完成行 `panel_alt` 填充/`✓ 已完成` 徽标+结果；标题汇总 `● 进行中 X 盘 · ✓ 已完成 Y 盘`。`history_card` 的着法 Grid：字号 13.2/12.0、行距 [12,5]、`max_height(360)`。
- **Pikafish 2026 early ponder**：`GameSession.early_ponder_best: [Option<BestMove>;2]`。`wait_active` 收到非行棋方但 `search_modes == Ponder` 且 serial 当前的 bestmove 时暂存（新皮卡鱼在必杀/已判负局面会 `go ponder` 后立刻返回）。下一轮 `play()`：预测命中且有 early best → 不发 ponderhit，直接作为 `ActiveResult::Best`；预测错误/暂停/停止/`start_search` 均清理，不再对已空闲引擎等 stale bestmove。`enter_pause_if_requested` 与 `stop_all_engine_search` 同步清理。mock 增加 `--early-ponder-at N`；回归 `early_ponder_bestmove_is_kept_for_the_next_turn`。另修复 `poll_workers` Thinking 合并 key 加入 game。
- 文档中旧描述“续赛从该盘起始局面重开”已由第 12 节替代：现在续存 `partial_games`，从当前盘面/剩余时间/评估继续。
