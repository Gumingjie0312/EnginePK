# 更新日志 / Changelog

## 1.3.4 — 2026-12-22

- **修复左侧“棋谱导入”无法选开局库**：文件选择器的过滤里加入 `.xqb` / `.obk` / `.book`；导入时 `.xqb` / `.obk` 自动按开局库解码（XQB 的 `book` 表、OBK 的 `bhobk` 表），解码出的每个局面作为一条导入项，名称带 `XQB` / `OBK` 与库内 memo。此前只有“对战设置 → 开局库文件”能选这些文件。TXT / FEN / PGN / JSON 行为不变。
- **测试**：**105 项通过、2 项忽略**（新增 `opening_book_xqb_and_obk_files_import_as_positions`）。

## 1.3.3 — 2026-12-22

- **并行总览列出全部对局**：不再只保留最近 16 盘；本次对局任务里的每一盘（进行中与已完成，按盘号排序）都列在并行对局卡片中，可点“查看”切换。
- **积分榜与 Elo 实时更新**：GUI 在每收到一个 `GameEnd` 时，按已完成（`completed_games`）的全部盘立即重算积分榜与 `match_stats`（Elo / 置信区间 / LOS 等），不再等待 Progress 的已完成前缀或整批结束；Progress 到达时再以官方值刷新，保持一致。
- **测试**：**104 项通过、2 项忽略**。

## 1.3.2 — 2026-12-22

- **并行对局滚动补位**：`parallel_games` > 1 时不再等整批全部结束。任意一盘结束后立即开始赛程里的下一盘（始终最多 N 盘在跑）；成绩仍按赛程顺序提交（已完成前缀），后面的盘先结束会先缓冲。SPRT 按顺序提交后判定并停止仍在跑的对局。开局仍按每 N 盘一组统一（同组共用同一开局种子）。
- 引擎结果在关闭引擎（quit 最多等 450ms）之前就交给调度器，补位不再被收尾等待拖慢。
- **测试**：**104 项通过、2 项忽略**（新增 `parallel_rolling_starts_next_game_when_one_finishes`）。

## 1.3.1 — 2026-12-22

- **规则审查与判例回归**：复核 7 套棋规的终局判定顺序、循环分类（将 / 捉）、重复次数与自然限着计数。联赛第 16 盘「红方长捉判负」符合简化中规定义（红方两步均形成新的合法吃子威胁：红车捉黑象、红象解除牵制后捉黑车；黑方一将一闲），不是裁决 bug。新增 `chinese_long_chase_counts_check_evasion_and_unpin_threats` 回归测试。
- **若犯规则强行变招**：对战设置 → 对局选项新增复选框「若犯规则强行变招」（默认关闭），CLI 新增 `--force-change-move`。开启后长将 / 长捉 / 循环违例不直接判负：拒绝该着并通过 UCI `go ... searchmoves` 让犯例方另选合法着法（犯例方是下一手时则禁止其刚才的着法）；没有替代着法或引擎不支持 searchmoves 仍返回被禁着法时回退按规则判负。
- **测试**：**102 项通过、2 项联网忽略**。

## 1.3.0 — 2026-12-22

停止对战三分支（含立即停引擎与未完成棋谱续下）、列表收起开关、日志置底、并行状态区分与新版皮卡鱼超时修复。

- **停止对战三分支与立即停思考**：点击“停止”弹出 `继续对战` / `停止并保存进度` / `停止对战并不保存记录`。确认后先向 CLI 发送 stop，runner 的 `abort_outcome` / `stop_all_engine_search` 立刻对所有前台、后台思考引擎发送 `stop`（并行批次每盘都停），`shutdown_engines` 在 `quit` 前再发一次。**保存**把已完成成绩与所有未完成棋谱快照写入 `match_session.json`；**不保存**删除该存档且不写入任何未完成记录，已归档的完整棋谱保留。
- **未完成棋谱续下**：新增 `PartialGameResume`（盘号、初始局面、已走着法、剩余时间、评估）与 `ResumeState.partial_games`（serde default，兼容旧续赛 JSON）；`MatchSession.partial_games` 可同时保存并行批次多盘，旧存档回退 `current_game`。runner 重放既有着法恢复 positions/moves/clocks/evaluations，`GameStart` 增 `resume_moves/resume_evaluations/resume_clocks_ms`；GUI 从各盘当前盘面、剩余时间与评估继续，完成时导出包含全部着法的完整棋谱。
- **新版皮卡鱼（Pikafish 2026）超时修复**：该引擎在必杀/已判负局面会于 `go ponder` 后立即返回 bestmove；旧 runner 把它当“非行棋方 bestmove”丢弃，之后预测不中发 stop 再也等不到第二条，导致 `步时超时` / `停止后台思考超时`。新增 `early_ponder_best` 暂存：预测命中直接采用（不再对已空闲引擎发 ponderhit），预测错误/暂停/停止/重新搜索时丢弃，不再等待 stale bestmove。mock 引擎新增 `--early-ponder-at`。
- **并行思考隔离**：`poll_workers` 的 Thinking 合并键加入盘号 `(run_id, game, side)`；后台盘的评估写入各自 `evaluation_points`，切换或续下该盘仍能看到局势图。
- **列表收起与日志置底**：`diagnostics` 模块固定排最后（旧配置由 `normalize_modules` 自动迁移）；新增统一纯箭头开关（`>` 展开 / `v` 收起，悬停有说明），覆盖引擎列表、思考过程、对局记录中的积分榜/着法记录/已完成对局、并行总览、导入局面、历史棋谱、云库结果、联赛积分榜与赛程。
- **并行状态区分**：并行总览进行中的盘排前，琥珀色边框 + `● 进行中`；已完成盘灰底/灰绿边框 + `✓ 已完成` 与结果；标题汇总“进行中 X 盘 · 已完成 Y 盘”。
- **着法记录放大**：左侧着法记录字号 11.8→13.2、步号 10.8→12.0、行距 3→5，滚动区 150→360px，可同时看到更多着法。
- **文档与截图**：重写中英文 README（只保留使用方法与工作原理，删除冗长功能清单）；更新 1.3.0 界面截图（主界面、对局、并行总览、联赛、统计、棋谱预览、停止确认、对战设置）；GitHub Release 下载表改为每个安装包的直链。
- **测试**：**100 项通过、2 项联网忽略**；新增 `session_resume_state_carries_partial_games_and_legacy_current_game`、`parallel_partial_games_resume_from_current_position_and_clocks`、`early_ponder_bestmove_is_kept_for_the_next_turn`，并新增模块顺序（诊断置底）断言。

## 1.2.0 — 2026-12-21

多盘并行对局、联赛编排与对战关系图、停止确认与任务保存、全页设置界面和交互修复。

- **引擎日志开关**：新增 `GameConfig.engine_logs`（默认 `true`）。可在「对战」设置或「引擎日志与诊断」模块勾选“记录引擎日志”（对局中禁用，下一场新对局起生效），CLI 增加 `--no-engine-logs`。关闭后新对局不会创建 `logs/`、引擎原始日志或 `logs/crashes/` 崩溃诊断文件。
- **双方箭头与落子动画**：棋盘同时绘制红黑双方首选着箭头（当前行棋方实线，另一方虚线参考；后台思考显示预计应着）；落子从起点滑到目标交点、缓出落定并显示目标外圈落点；手动走子同样有动画。
- **双视角局势图**：同一张图绘制红方视角与黑方视角两条镜像折线；实时统计与棋谱复盘共用，悬停同时显示双方评分与最佳着法。
- **NPS 与预测局面悬停**：NPS 独立框放在红/黑方思考模块中（k/M 紧凑显示），左侧引擎卡片不显示 NPS 并缩小内边距/字号、文件名并入元信息行；思考流不再显示“NPS · 推测步：”前缀；悬停思考条目/NPS 框显示主变终点迷你棋盘；左侧着法记录与复盘着法列表悬停显示该步之后的局面。
- **引擎联赛**：新增 `GameConfig.league { enabled, name, legs }`、`build_league_schedule` 圆桌轮转与 `--league --league-name --league-legs`；新增主区「引擎联赛」模块（流程提示、应用联赛设置、开始联赛、实时积分榜/冠军/分轮赛程与结果）。总盘数必须等于循环次数×组合数，否则给出明确错误。
- **停止确认、立即停思考与未完成棋谱续下**：点击“停止”弹出确认框：`继续对战` / `停止并保存进度` / `停止对战并不保存记录`。确认后先向 CLI 发送 stop；runner 的 `abort_outcome`/`shutdown_engines` 立刻向所有前台、后台思考引擎发送 `stop` 再 `quit`，不再等当前步走完。**保存**时把已完成成绩及所有未完成棋谱快照（`PartialGameResume`：盘号、初始局面、已走着法、剩余时间、评估）写入 `match_session.json`；可同时保存并行批次多盘。下次“继续上次对局”让 runner 重放既有着法恢复 positions/moves/clocks/evaluations，`GameStart` 带 `resume_moves/resume_evaluations/resume_clocks_ms`，GUI 从各自当前盘面续下（不是从头重开），完成时导出包含全部着法的完整棋谱。**不保存**时删除 `match_session.json` 并停用会话，不写入任何未完成记录；已归档的完整棋谱保留。
- **设置面板重构、全页显示与顶部“联赛”选项卡**：顶部设置不再使用固定高度浮层，点任一设置选项卡会在顶栏以下显示占满主区域的设置页（`draw_settings_page`），内容高度随窗口并整体滚动，所有赛制/开局/时间/对局选项/棋规说明都完整可见。新增顶部“联赛”选项卡：启用联赛轮转编排、名称、循环次数（1～4）与并行盘数都可直接设置；勾选“启用联赛轮转编排”立即生效并把总盘数自动设为 循环次数 × 组合数，无需再点“应用”。主区域“引擎联赛”模块内的复选框/名称/赛制/并行盘数也改为修改即自动应用，消除“点启用没反应”。对战设置仍为 赛制 → 开局方式 → 时间控制 → 对局选项 → 棋规说明 五个分组卡片；开局方式为“关闭（初始局面）/ 开局库 / 随机开局”三段按钮。移除浮层后，ComboBox 选项点击更不会被外部点击逻辑误关。
- **对局记录的查看与下方历史棋谱统一**：左侧“对局记录”行的“查看”现在与下方“历史棋谱”列表共用归档文件选取顺序（按归档列表最新修改优先；找不到时优先 JSON、其次 PGN/TXT）和同一个 `open_record_file` 预览窗口，不再因优先取 PGN 而缺少 JSON 的评估曲线等复盘界面。顺手修复 `tests/config_ui.rs` 在 Linux/macOS 上把 `D:/...` 当绝对路径导致的发布 CI 失败（改用系统临时目录）。
- **局势图跟随局面 + 竖针/当前分数**：`draw_evaluation_chart(ui, points, current_step, clickable)` 新增当前步与可点击参数，横轴改按已走步数（评估点 `ply-1`）显示；统计面板传 `last_moves.len()`，棋谱复盘传回放 `step`。图上绘制琥珀色竖针（当前点红/蓝圆环）并在右上角显示当前分数（红/黑方视角）；尚未拿到新评估时显示最近一步分数，悬停仍显示任意点详情。
- **局势图点击跳转与着法手形光标**：状态图 `Sense::click`，点击任意位置直接跳到该步（预览窗口改 `preview.step`；统计模块调用 `open_current_game_review_at` 用当前盘着法/FEN/评估构造临时只读 `RecordView`，打开“当前对局”预览并定位到该步，不修改主棋盘）。所有带迷你局面悬停的着法/思考文字（左侧着法记录、思考流、复盘着法、NPS 框）加上 `on_hover_cursor(PointingHand)`，只改鼠标样式，点击文字不跳转。
- **局势图平滑曲线**：`draw_evaluation_chart` 先按 ply 排序去重，再用 Fritsch–Carlson 单调三次 Hermite（PCHIP）插值把节点连成平滑曲线；曲线经过每个真实节点且不过冲/下探到 0（正值区间不会出现假的 0 节点）；节点圆点、当前竖针、悬停与点击跳转保持原位置和功能。
- **对局记录积分榜不再撑宽左侧栏**：把并排的引擎积分 chip 改为每个引擎一行；宽侧栏时引擎名可截断（悬停看全名）并以固定列显示积分/胜和负，窄侧栏时自动折成“名字 + 战绩”两行，长引擎名不再迫使左侧模块保持很宽。
- **多盘并行与联赛关系图**：新增 `GameConfig.parallel_games`（1..=8，默认 1）与 `--parallel-games N`，对战菜单和联赛模块均可设置；每批 N 盘各自独立引擎进程/局面/计时/日志/序列号，批次全部完成后协调器按赛程顺序提交 Progress/积分/统计，两引擎与多引擎联赛均适用。主棋盘上方新增并行总览（每盘状态、最后一步、“查看”聚焦）；联赛模块新增可点击的对战关系图（节点=引擎、连线=对局，多循环弧线错开、按结果/进行中着色，悬停显示盘号/结果，点击进入该盘：内存盘切主棋盘、归档盘开棋谱预览）。
- **原生化视觉**：石墨/夜蓝/暖褐/浅色低饱和中性主题，统一小圆角、细描边、扁平顶栏选项卡与底部选中线，紧凑间距；菜单内容可滚动，避免底部开局设置被挤出屏幕。
- **开局修复**：GUI 临时运行快照把相对开局库路径解析为绝对路径，避免把配置目录相对路径交给临时目录而找不到开局库；新增 GUI 快照下随机开局与相对开局库的端到端回归测试；修复思考事件合并丢失最后带 `info` 的事件（导致箭头/NPS 停在旧值或为空）。
- **XQB / OBK 开局库导入**：新增 `rusqlite`（bundled SQLite）依赖；`.xqb` 读取标准 `book` 表并按 90 格局面位流键解码出合法 FEN（验证参考示例的完整局面键）；`.obk` 读取 `bhobk` 表、使用兼容的 Zobrist 表（`src/opening/obk_zobrist.rs`，初始局面键与公开已知值一致）从起始局面 BFS 遍历出所有可达开局，支持未加密的标准库与 `vkey` 的 INTEGER/REAL/文本形态。文件选择器增加 XQB/OBK 过滤；文本 FEN/moves 仍兼容。
- **并行批次统一开局/随机种子**：`prepare_opening_with_seed_game` 按批首盘号取种子，同批所有对局共享同一个开局库条目或同一随机走法序列（同一 FEN，标签注明“本批统一”），下一批重新按批首抽取；顺序模式保持每盘按盘号抽取。两引擎与联赛共用此逻辑。
- **发布流程**：`release.yml` 构建 Windows/Linux 四目标并直接发布 Release；macOS 两目标移入独立的 `release-macos.yml`（workflow_dispatch，可用时把 `.tar.gz/.dmg/SHA256SUMS-macos` 补传到已有 Release），不再因为 GitHub macOS runner 排队而阻塞 Windows/Linux Release。
- **并行思考隔离修正**：`poll_workers` 的 Thinking 合并键加入盘号 `(run_id, game, side)`，避免同帧并行多盘同侧思考流被误合并错盘；后台盘的 Thinking 评估也更新到自己的 `evaluation_points`，停止保存后切换/续下仍能看到该盘局势图。
- **列表收起与并行状态区分**：引擎日志与诊断模块固定移到最后（旧配置由 `normalize_modules` 自动迁移）；可增长区块增加统一的纯箭头开关（`>` 展开 / `v` 收起，悬停有说明）：引擎列表、思考过程、对局记录中的积分榜/着法记录/已完成对局、并行对局总览、导入局面列表、历史棋谱、云库结果、联赛积分榜与赛程。并行对局总览的进行中盘排前，用琥珀色边框 + `● 进行中` 徽标；已完成盘用灰底/灰绿边框 + `✓ 已完成` 徽标和结果，标题同时汇总“进行中 X 盘 · 已完成 Y 盘”。左侧着法记录字号加大（着法 11.8→13.2、步号 10.8→12.0、行距 3→5）且滚动区高度 150→360，能同时看到更多着法。
- **Pikafish 2026 后台思考提前返回 bestmove 修复**：新皮卡鱼在必杀/已判负等局面会在 `go ponder` 后立刻返回 bestmove，而旧 runner 把它当“非行棋方 bestmove”丢弃，之后预测不中发 stop 再也等不到第二条，出现 `步时超时` 或 `停止后台思考超时`。`GameSession` 新增 `early_ponder_best` 暂存；预测命中直接采用（不再给已空闲引擎发 ponderhit），预测错误/暂停/停止时丢弃且不等待 stale bestmove，并新增 mock 引擎 `--early-ponder-at` 与 `early_ponder_bestmove_is_kept_for_the_next_turn` 回归测试。
- **测试**：**100 项通过、2 项联网忽略**；新增 `session_resume_state_carries_partial_games_and_legacy_current_game`、`parallel_partial_games_resume_from_current_position_and_clocks`、`early_ponder_bestmove_is_kept_for_the_next_turn`；此前的平滑/联赛/并行/XQB/OBK 等回归测试仍通过。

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
