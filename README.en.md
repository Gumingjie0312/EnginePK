# EnginePK（机斗）

<img src="assets/icon.png" width="72" height="72" align="right" alt="EnginePK icon">

[简体中文](README.md) | **English**

**Cross-platform Xiangqi (Chinese chess) UCI engine match runner: native window + standalone CLI.**  
**EnginePK** is the English name and **机斗** is the Chinese name. Native Rust window for Windows / Linux / macOS. No engines are bundled.

> Current version **1.3.0** · See [CHANGELOG.md](CHANGELOG.md) for changes · Full test report: [docs/TEST_REPORT.md](docs/TEST_REPORT.md).

![EnginePK main window: single-row settings bar, empty engine list, Xiangqi file coordinates](docs/screenshots/gui-main.png)

![Real-match NPS and Chinese principal variations, using an external engine added by the user](docs/screenshots/gui-thinking.png)

![Engine thinking arrow: captured with the built-in UCI mock simulator; the board heading reads “思考箭头：炮八进七 · 深度 2” and a jade arrow points to the first move of the engine's principal variation](docs/screenshots/gui-thinking-arrow.png)

![Batch statistics and engine diagnostics in 1.1.0 (built-in mock engines): Elo difference, confidence interval, LOS and head-to-head results, with random-opening info and raw engine logs in the sidebar](docs/screenshots/gui-stats-1.1.png)

![After closing and reopening: the “Resume last match” banner, with history, moves, board and score restored](docs/screenshots/gui-resume-banner.png)

![Record preview: step/auto-play, click a Chinese move to jump, or load the position onto the board](docs/screenshots/gui-record-preview.png)

![Match history: all moves scroll, and every finished game is listed inline with a “View” button](docs/screenshots/gui-history-list.png)

![Version display & update check: “System → About & Updates” shows the version (this capture is from v0.3.0) and the GitHub Releases check result](docs/screenshots/gui-update-check.png)

## Highlights

- **No bundled engines**: no engine binaries, neural-network weights or opening books are used, downloaded or included. Register engines yourself with “＋ Add engine” (at least two participant profiles). Each engine has its own Threads, Hash, pondering and all engine-specific UCI options.
- **Reliable matches**: multi-engine round robin, exact total game count, base time / increment / move-time cap, native pondering, pause / resume / stop, and losses for timeouts, illegal moves or engine crashes.
- **Readable thinking stream & NPS**: thinking rows show only the Chinese principal variation (e.g. “炮二平五 马8进7 …”); the red and black thinking modules each have their own live NPS box formatted compactly as `1.56M` / `256k` (the left engine cards no longer duplicate it). Hover the NPS box or a thinking row for a mini-board of the predicted end-of-PV position. Raw protocol lines remain in JSONL `raw`.
- **Both engines' arrows**: red and black preferred-move arrows are drawn together. The side to move gets an opaque solid arrow; the other side gets a dashed reference arrow (its predicted reply while pondering). Pieces glide from the source to the target intersection and ease into place, with a target landing ring. Board headings show each side's move and depth; arrows clear on pause, stop or game end.
- **Batch statistics & SPRT**: the statistics panel shows games/wins/draws/losses, score rate, Elo difference (relative to 50%), confidence interval, error half-width and LOS for each engine, plus head-to-head Elo. SPRT supports ELO0 / ELO1 / alpha / beta and ends the whole match early when a boundary is crossed with exactly two engines. The confidence level is configurable (default 95%).
- **Engine League**: a new top-bar **League tab** enables round-robin scheduling, sets the league name, chooses 1–4 legs per pair and the parallel count; ticking “Enable round-robin league scheduling” takes effect immediately and sets total games to legs × pairs (no separate Apply step), and can start the league directly. The main-area Engine League module shows the live standings table (rank/played/wins/draws/losses/points), champion, completed results and the live game; league controls there also auto-apply immediately. A **match graph** draws engines as nodes and every game as a clickable line (multiple legs as separate arcs; red/blue = Red/Black win, grey = draw, bright blue = live). Hover shows the game number/result; clicking a line opens that game — in-memory games switch the main board, archived games open the record preview.
- **Several games at once**: `game.parallel_games` (1–8, default 1) or CLI `--parallel-games N`, also available in the Match menu and the Engine League module. Each batch starts N games simultaneously, every game with its own engine processes, board, moves, clocks, logs and serials; results are committed in schedule order so scores/statistics never depend on completion order. An overview above the board shows each game, its last move/status and the “View” switch; the focused game's events never mix with background games. Works for two-engine matches and multi-engine leagues. SPRT is evaluated after the full batch is committed.
- **Opening book & random openings**: text books with one FEN per line (optional `#` label) or `moves h2e2 h9g7 ...` lines, plus **XQB** (standard SQLite `book` table; full position keys are decoded to legal FENs) and **OBK** (Binhe `bhobk` table; positions are reconstructed by traversing from the start position with the compatible Zobrist table; unencrypted standard books) import, and the file chooser now filters `.xqb/.obk`. Random openings play N legal plies. Sequential selection is deterministic per game number, reproducible by seed and stable across resume. **A parallel batch shares one opening**: every game in the batch uses the book entry or random seed selected by the batch's first game number (same FEN and same random plies); non-first games get a “shared in this batch” label, and the next batch reseeds from its first game number. Relative book paths are resolved against the config directory before being written into the GUI run snapshot. The Match menu uses three segmented buttons — **Off (initial position) / Opening book / Random opening** — with mode-specific fields and immediate config writes. CLI: `--opening-mode`, `--opening-book`, `--random-plies`, `--opening-seed`; see `samples/sample_openings.txt`.
- **UCCI protocol**: probing (`enginepk probe --protocol ucci`) and games support UCI and UCCI; UCCI uses `ucci/ucciok`, `go time/opptime/increment` and integer scores without the `cp` keyword; pondering is disabled for UCCI. A protocol selector is available when adding an engine.
- **Dual-perspective graph & review**: the foreground top-line evaluation after every ply is recorded in JSON as `evaluations`; the statistics panel and record preview draw both perspectives on one graph — the red line rises when Red is better, the blue line rises when Black is better — with both scores and best move on hover, and a jump to the largest swing. **Smooth without false zero dips**: the curves use PCHIP monotone cubic Hermite interpolation, pass exactly through every real node, and never dip to 0 between positive nodes; real nodes remain marked by red/blue dots. **The needle follows the position**: the x-axis counts moves already played; live graphs move with played moves and preview graphs with the replay step; an amber vertical line marks the current step, red/blue rings mark the current values, and the top-right corner shows the current score from both perspectives. If the engine has not produced a new score yet, the nearest previous score is shown. **Click any chart position/needle** to jump to that step: the record preview moves directly to it; in the statistics panel it opens a read-only “current game” preview at that step (without changing the live board or interrupting the match). Clickable charts show a hand cursor.
- **Engine logs & crash diagnostics**: raw per-engine communication is written to `records/logs/`; timeouts, crashes and illegal moves produce a report in `records/logs/crashes/` with reason, exit status and recent output. The “Engine logs & diagnostics” module opens logs, crash reports and the folder directly. It is always placed last and can be collapsed; all other growing lists (engines, thinking streams, standings, move list, finished games, parallel overview, imported positions, archived records, cloud results, league standings/fixtures) have a consistent arrow-only toggle (`>` expand / `v` collapse, with a tooltip). The left move list is larger (13.2px moves, 12px numbers, 360px scroll area instead of 150px). Parallel-game rows clearly distinguish `● In progress` (amber border, listed first) from `✓ Finished` (muted fill + result), with both counts summarized. Logging can be turned off with the “Record engine logs” checkbox in the Match menu or the diagnostics module (on by default; locked during a match), or with CLI `--no-engine-logs`; with it off, new games write no engine logs or crash-report files.
- **Seven simplified rule sets**: Chinese, Asian, **TianTian**, World, Computer contest, no-perpetual-check-only, and no-repetition-ruling.
- **Game archive**: export PGN / TXT / JSON for each game at the same time. Red wins, Black wins and draws go to three user-selected folders (draw records are saved by default and can be disabled).
- **Resume the last match & stop confirmation**: match progress is saved continuously to `match_session.json` next to `config.json`. Reopening restores history, moves, board and score; “Resume last match” continues the remaining games with the task's own engines, rules, clocks and record folders. Clicking Stop opens a **confirmation dialog**: `Keep playing` / `Stop & save progress` / `Stop without saving records`. Confirming immediately sends `stop` to every thinking engine (every game in a parallel batch). **Stop & save progress** writes completed results plus every in-progress game record snapshot (initial position, played moves, remaining clocks, evaluations) into the task file; resuming continues directly from each current board, clock and evaluation without replaying the game from the start (all parallel games are restored), and the finished record is exported normally with every move. **Stop without saving** discards the current task file and unfinished games (deleting `match_session.json`); complete records already archived stay on disk. Unfinished games are not archived as complete records.
- **Open and preview archived records**: every row in Match History has a “View” button, and the “Archived records” list shows PGN / JSON / TXT files found in the Red-win / Black-win / Draw folders. The preview shows both sides, result, termination and Chinese move notation; step or auto-play, click a move to jump, or load the previewed position onto the board. Chinese notation in TXT records is parsed for replay too.
- **Custom engine display names**: a display name entered when adding an engine is kept after probing instead of being overwritten by the engine's self-reported name; “Rename” on the engine card changes it at any time and saves it to `config.json`.
- **Native-style UI & layout**: Graphite / Midnight / Warm Umber / Light low-saturation neutral themes, comfortable/compact densities, flat top-bar tabs with a thin selected underline, consistent 3–8px radii, subtle borders and tighter spacing. The left engine cards are more compact (file name folded into the metadata line, smaller padding and gaps, parameters expand only when selected); the red/black thinking modules each carry their own NPS box and predicted-position hover. Move chips in the left move list and review move list both show the resulting position on hover. Match settings are regrouped into five titled cards — **Format → Opening → Time control → Game options → Rule summary**. Clicking a top settings tab now opens a **full-height settings page below the top bar** (scrollable with the window; no more clipped floating dropdown). Modules can still be enabled, disabled and moved freely.
- **Multilingual interface**: switch in System between **简体中文 / English / 日本語 / 한국어 / Tiếng Việt / ไทย / Русский**. Core interface strings are localized; longer untranslated descriptions fall back to English in non-Chinese languages. The choice is stored as `ui.language`, applies immediately and persists. Extra system fonts for Japanese, Korean, Thai, Cyrillic and Vietnamese are loaded automatically as fallbacks.
- **Version display & update check**: the current version (now `v1.3.0`) is shown next to the EnginePK mark in the top bar; the System menu's “About & Updates” section shows the version and a link to the [GitHub repository](https://github.com/Gumingjie0312/EnginePK). “Check for updates” queries GitHub Releases (`api.github.com/repos/Gumingjie0312/EnginePK/releases/latest`) in the background and compares versions: when a newer release exists it shows the tag, publish time and release-notes excerpt plus Download / Release page / Copy link buttons; up-to-date and error states are reported too. It only checks — nothing is downloaded or installed automatically. The CLI has the same check: `enginepk check-update [--json]`.
- **New icon**: a minimal rounded jade tile with a single ivory Chinese-chess ring and one gold centre dot, with no text or decoration. Rather than an approximated vector drawing, the original [`assets/icon.png`](assets/icon.png) is embedded at build time and decoded for the window / taskbar icon, top-bar mark and System → About & Updates. A multi-resolution [`assets/icon.ico`](assets/icon.ico) is also embedded as a Windows executable resource, so Explorer, shortcuts and the taskbar show the branded icon.
- **Interactive board**: live match sync; when idle, click legal moves, undo/reset, freely place/erase pieces, or use the current legal position as the starting position.
- **Import & cloud database**: import PGN (multiple games), JSON, FEN and TXT individually, in batch or by drag and drop; load initial or final positions onto the board. Query the Xiangqi cloud database and filter unbalanced positions with a Red-perspective score-gap threshold.
- **Swap Red/Black each game**: on by default; whenever the same pair of engines meets again their colours are swapped (so with two engines, every game swaps). Disable it in Match settings to keep the earlier selected engine on Red.
- **Automatic engine rule-option matching**: when an engine exposes a rule enum option (for example `Repetition Rule` or `Rule Set`), probing it or changing EnginePK's rule selects the corresponding value in that engine's own UCI options (matching ignores case, hyphens and spaces; if no value matches, the existing setting is kept).
- **Prevent device sleep**: enable it in System to stop idle system sleep while EnginePK is running; turning it off or exiting restores normal behaviour. Uses `SetThreadExecutionState` on Windows, `caffeinate` on macOS and `systemd-inhibit` on Linux.

## Quick start (Windows x64)

1. Download the package for your platform from [GitHub Releases v1.3.0](https://github.com/Gumingjie0312/EnginePK/releases/tag/v1.3.0): Windows x64 `enginepk-1.3.0-windows-x64.zip`; Linux x64 `.deb` (`enginepk_1.3.0_amd64.deb`), `.rpm` or `.tar.gz`; macOS `.dmg` or `.tar.gz`. A local build is also available in [`dist/`](dist/).
2. Run `enginepk-gui.exe`. The engine list is empty on first launch; keep `enginepk-gui.exe` and `enginepk.exe` in the same folder.
3. In the left **Engines & Parameters** panel click “＋ Add engine”, choose a Xiangqi **UCI** engine executable of your own, then click “Add & probe”. At least **two participant profiles** must be added and selected before “Start Match” is enabled. Select an engine card and its Threads, Hash, pondering and engine-specific UCI options expand **inside that card**.
4. The top bar is a **single settings row**: `EnginePK` followed by Engines / Match / Records / Board / Theme / Modules / System menus on the left; Games finished/total, phase badge and Start/Pause/Resume/Stop on the right. Settings popups never dim the background, do not block the rest of the menus, and their controls respond immediately.
5. Finished games are filed under `records/red_win`, `records/black_win` and `records/draw` by result (the folders, formats and draw-record saving are configurable in Records).
6. Scroll down the left sidebar for **Match History** and **Import & Cloud DB**. The old `enginepk-gui → enginepk CLI → UCI engines` caption has been removed from the top-right area.

The board uses **Xiangqi-style file coordinates**: from Red's viewpoint the files are numbered 1–9 from right to left. The top edge uses Chinese numerals (`九 八 七 六 五 四 三 二 一`), while the bottom edge uses Arabic numerals (`9 8 7 6 5 4 3 2 1`). Chess-style a–i letters, Roman numerals and left-side 0–9 labels are not used.

## Common settings

Everything is stored in `config.json` and saved automatically after window changes.

- **Match**: total games, rule set, base time, increment, move-time cap, **pondering**, swap colors each game.
- **Records**: red-win / black-win / draw output folders, PGN/TXT/JSON formats, save draw records.
- **System**: interface language (简体中文 / English / 日本語 / 한국어 / Tiếng Việt / ไทย / Русский) and prevent device sleep (only blocks idle automatic sleep; manual sleep and forced display-off are not blocked. Effective while the program runs; released when disabled or when exiting).
- **Engines & Parameters (one card)**: add, re-probe, remove or select engines; each selected engine's Threads, Hash, pondering setting and all UCI-specific options are embedded in its own card and expand/collapse with the checkbox.
- **Match History (complete and scrollable)**: all plies of the current game are kept (no “last 28” / 120-ply truncation) in a scrollable list that follows the newest move and scrolls up to earlier ones. Finished games are listed inline, newest first, each with both sides, result, plies, termination reason and a “View” button instead of a clipped, fixed-height table.

### Automatic engine rule-option mapping

When a probed engine has a rule enum option, these EnginePK rules select the following values automatically (case, hyphen and space variants are also normalized):

| EnginePK rule | Common UCI value selected automatically |
|---|---|
| Chinese | `ChineseRule` / `Chinese` |
| Asian | `AsianRule` / `Asian` |
| TianTian | `SkyRule` / `TianTianRule` / `Sky` (for example Pikafish's `Repetition Rule` uses `SkyRule`) |
| World | `WorldRule` / `World` |
| Computer contest | `ComputerRule` / `Computer` |
| No perpetual check | `AllowChase` |
| No repetition ruling | `NoJudgement` / `NoJudgment` |

Rule enum options are recognized when their name contains `rule` / `repetition` / `规则` / `棋规` / `重复`; if an engine has several candidates, the first matching enum wins. CLI `run` also synchronizes before starting, and the GUI reports the matched result in the notice bar. If no corresponding value exists, the engine's original setting is left untouched. This synchronization only changes the engine's search preference; EnginePK still adjudicates independently according to the selected simplified rule set.

## The seven rule sets at a glance

All are explicitly **simplified deterministic versions**, not certified official referees; complex cases such as perpetual chase of an unprotected piece, check-and-chase combinations and false-root cases are not fully implemented. See [docs/RULES.md](docs/RULES.md) for the detailed Chinese specification.

| Rule (config code) | Main points |
|---|---|
| Chinese `chinese` | Third occurrence: perpetual check / check-chase loop > perpetual chase > idle; the heavier offender loses, equal responsibility is a draw. |
| Asian `asian` | At the second occurrence one-sided perpetual check or chasing one fixed piece may be penalized; otherwise the third occurrence is a draw. |
| **TianTian `tian_tian`** | One side's one-piece perpetual check is limited to 6 rounds, two pieces 12, three or more 18; chasing one fixed piece is limited to 6; one-piece check/chase alternation to 12 and multi-piece to 18; mutual 6 perpetual checks or mutual 6 chases of the same piece are a draw; perpetual check against perpetual chase forbids the checking side's move; a non-check/non-chase position drawn on its fifth occurrence; 400 total plies (200 rounds) is a draw. |
| World `world` | Third occurrence: only pure perpetual check or chasing the same piece is penalized; mixed check/chase etc. allowed. |
| Computer contest `computer` | Third occurrence: pure perpetual check > pure perpetual chase > mixed check/chase > idle; heavier offender loses, equal is a draw. |
| No perpetual check `allow_chase` | At the second occurrence one-sided pure perpetual check may be penalized; other repetitions draw on the third occurrence. |
| No repetition ruling `no_judgement` | No loop responsibility is judged; play continues until the 60-move natural rule or the safety ply limit. |

Shared rules: checkmate or stalemate loses; 60 moves without capture is a draw (checks and replies beyond the tenth check per side are not counted); insufficient attacking material is a draw; default safety limit is 4000 plies. The TianTian rule is a simplified implementation based on Tencent's public rules/customer-support explanation; details of 6/12/18, same-piece chase, alternating check/chase, recalculation after capture and fivefold repetition are in [docs/RULES.md](docs/RULES.md) (Chinese).

## Command line

`enginepk.exe` sits next to the GUI (drop `.exe` on Linux/macOS):

```powershell
.\enginepk.exe --config .\my.json validate
.\enginepk.exe --config .\my.json run --events human --games 4 --rule tian-tian
```

Global options: `--config <FILE>` selects the configuration (when omitted, `config.json` is searched in the current folder, the executable folder and the parent development folder in that order); `-h/--help`; `-V/--version`.

| Subcommand | Purpose and arguments |
|---|---|
| `run` | Run a match using the configuration; options are listed below. |
| `validate` | Validate configuration, engine paths, rules etc. and print the complete pairing order produced by the current `swap_colors_each_game`. |
| `engines` | List configured engines, selected state, Threads/Hash and engine-specific option counts. |
| `probe --path <EXE> [--arg <ARG>]… [--timeout-sec 15] [--json]` | Launch and probe a UCI engine's id and all options; `--json` prints versioned JSON. |
| `init [--output <FILE>] [--force] [--engine <EXE>]…` | Generate a configuration. Without `--engine` the engine list is empty; repeated `--engine` entries register selected engines as absolute paths without copying the files. |
| `mock-uci <simulator args>` | A UCI simulator for GUI demos and automated tests only — **not a chess engine** and never preconfigured. |
| `check-update [--json]` | Query the latest stable GitHub Release and compare it with the current version: prints the current version, latest tag, whether an update is available, release page and matching platform download URL (`--json` for machine-readable output). Query only — no download or install. Network/rate-limit/404 errors exit non-zero with a message. Set `ENGINEPK_UPDATE_API` to override the request URL (proxy/tests). |

`run` options (override values from the config):

| Option | Meaning |
|---|---|
| `--events human\|jsonl` | Default `human`: Chinese terminal log. `jsonl`: one event per line, used by the window. In JSONL, `thinking.summary` carries NPS plus the Chinese PV, and `game_end.record_paths` lists every archive file for that game. |
| `--games <N>` | Override total game count. |
| `--rule <RULE>` | Override rule: `chinese`, `asian`, `tian-tian`, `world`, `computer`, `allow-chase`, `no-judgement`. |
| `--game-time <SEC>` | Initial base time per side in seconds. |
| `--increment <SEC>` | Increment per move in seconds; 0 means none. |
| `--move-time <SEC>` | Hard per-move limit in seconds; 0 means the game clock is the only limit. |
| `--ponder` | Force pondering on (native UCI ponder / ponderhit / stop flow); turn it off in the config or window instead. |
| `--engines <ID,ID,...>` | Override participating engine IDs and order; affects pairing order and colours when swapping is disabled. |
| `--fen <FEN>` | Override the starting position (six-field Xiangqi FEN for endgames/custom positions). |
| `--max-plies <N>` | Override the safety ply limit (default 4000, reaching it is a draw). |
| `--record-dir <DIR>` | Override the record root folder; automatically split into `red_win/black_win/draw` subfolders. |
| `--record-formats <FORMATS>` | Comma-separated export formats, e.g. `pgn,json`; choose from `pgn,txt,json`. |
| `--no-draw-records` | Do not save draw records (statistics only); by default draws are archived in the chosen formats too. |
| `--flat-records` | Do not split by result; write every record directly into the output folder. |
| `--resume <FILE>` | Resume: read a resume-state JSON (finished game count, scoreboard, records …), skip the finished games and play only the remaining ones with cumulative stats. “Resume last match” in the window writes this file for you. |

While `run` is active, type `pause`, `resume`, `stop` (or `quit`) and press Enter in the terminal; pondering also stops during a pause. Environment variables: `ENGINEPK_CLOUD_ENDPOINT` overrides the cloud database URL (default `http://www.chessdb.cn/chessdb.php`); `ENGINEPK_FONT` selects a custom UI font file. Detailed CLI help is available with `enginepk <subcommand> --help`.

Engines in the configuration are always registered by the user; `engines: []` and `selected: []` are the empty defaults. Newer fields:

```json
"game": { "swap_colors_each_game": true, "rule": "chinese" },
"ui": { "language": "zh-CN", "prevent_sleep": false }
```

Other fields (`record_formats`, `record_draws`, `record_dirs`, `ui.modules` etc.) are described in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) (Chinese) and [config.json](config.json).

## Board and data

- **Board coordinates**: Chinese numerals on the top edge, Arabic numerals on the bottom edge, both numbered from Red's right to left. The river labels “楚 河” and “汉 界” sit in the centre of the river band between ranks 4 and 5. During a game the board is read-only and follows CLI events; when idle you can click legal moves, edit positions, undo, reset or set/clear a custom starting position.
- **Records**: PGN (ICCS plus Chinese annotations), TXT (Chinese-notation moves and start/end FEN), JSON (`enginepk.xiangqi.record/v1`, with per-move coordinates, Chinese notation and FEN). Draws are archived by default; the three user folders hold red wins, black wins and draws.
- **Import**: PGN (multiple games, InitialFEN/FEN, comments and variations), JSON (records/arrays/FEN tables), FEN lists and TXT (EnginePK TXT records with Chinese notation now replay their full move list); list entries can be previewed and can load their initial or final position onto the board, and files can be dragged in.
- **Record preview**: “View” on a Match History row, an import-list entry or an archived record opens a read-only preview window: step/auto-play the board, click any Chinese move to jump to it, or load the previewed position onto the board — without disturbing a running match. Match History “View” now shares the Archived-records selection order and the same preview window (newest matching archive record first; fall back to JSON, then PGN/TXT), so both buttons open the same record content, evaluation graph and replay functions. Every move/thought text with a mini-position hover (left move list, thought stream, review move list, NPS box, etc.) shows a hand/link cursor; this is only a cursor style — clicking the text itself does not navigate.
- **Cloud database**: query the current board or batch-query final positions from imported games (up to 32 per batch). Cloud scores use the side-to-move perspective; EnginePK converts them to Red's perspective as `score_red`, keeps only unbalanced positions with `|score_red| >= threshold`, and shows the best cloud move in Chinese notation. It filters existing positions only and never enumerates the whole database.

## Build and verification

```powershell
cargo test
cargo fmt --all -- --check
cargo build --release --bins
```

- Automated tests: **100 passed, 2 ignored** (the live cloud test and the live GitHub Releases check). Coverage includes seven rules, league scheduling, config defaults/validation, records/import parsing, pondering, PNG icon decoding, resume, session persistence, previews, version comparison and update checks; 1.1.0 adds statistics, openings, UCCI, evaluation curves, logs and the logging switch; 1.2.0 adds league validation, GUI-snapshot opening regressions, parallel commit order, XQB/OBK import, a shared-opening test for parallel batches, PCHIP chart smoothing and resuming multiple partially played games from their current positions.
- Verified by running the Windows release: empty-engine default window, single-row settings bar, the seven-rule dropdown and selection, adding an external engine and auto-selecting `ChineseRule` / switching to TianTian and auto-selecting `SkyRule`, clickable settings without dimming (pondering/theme/system sleep), board coordinates and river, real Pikafish one-move mate (`--rule tian-tian`) and full games (ponder hit, timeout loss, three-format archive), the integrated engine-and-parameters card and seven-language fonts.
- Windows is the full test / window-run host. Linux `x86_64-unknown-linux-gnu` and macOS `x86_64-apple-darwin` pass `cargo check --bins` (the window was not launched on those systems). CI: [`.github/workflows/ci.yml`](.github/workflows/ci.yml).
- Linux build packages (Ubuntu/Debian example): `build-essential pkg-config libgl1-mesa-dev libx11-dev libxi-dev libxcursor-dev libxrandr-dev libxkbcommon-dev libwayland-dev libfontconfig1-dev fonts-noto-cjk`. On macOS install Xcode Command Line Tools; Apple Silicon should rebuild with `aarch64-apple-darwin`.

## Automated GitHub Releases

`.github/workflows/release.yml` runs on every `v*` tag push or manual `workflow_dispatch` (the version is read from `Cargo.toml`; a tag such as `v1.3.0` can be entered for manual runs):

1. `release.yml` builds four targets in parallel: Windows x64, Windows ARM64, Linux x64 and Linux ARM64. Windows artifacts are `.zip`; Linux also ships `.tar.gz`, `.deb` (`dpkg-deb`) and `.rpm` (`rpmbuild`). Every package contains both binaries, Chinese and English READMEs, the clean default config, icon, docs and samples; `scripts/package-linux.sh` reproduces the packaging.
2. Windows x64 and Linux x64 run the full `cargo test --locked --all-targets` suite first; ARM64 targets are built natively or cross-compiled.
3. After all builds succeed, `softprops/action-gh-release` creates the GitHub Release and uploads the archives, `.deb` / `.rpm` packages and `SHA256SUMS-<version>.txt`. The current version is tagged **`v1.3.0`** (Cargo SemVer `1.3.0`); earlier versions are `v1.2.0`, `v1.1.0`, `v1.0.0`, `v0.3.0`, `v0.2.0` and the first public beta `v0.1beta` (`0.1.0-beta`).
4. macOS Apple Silicon / Intel are built by the separate `Release macOS` (`workflow_dispatch`) workflow, which appends `.tar.gz`, `.dmg` and `SHA256SUMS-macos-<version>.txt` to the existing Release. GitHub macOS runner queueing therefore no longer blocks Windows / Linux publishing; when a runner is available, run Actions → Release macOS → Run workflow with the tag (e.g. `v1.3.0`). The main release can still be triggered from Actions → Release → Run workflow or a tag push. Release page: <https://github.com/Gumingjie0312/EnginePK/releases>.

## Boundaries and licenses

- **No bundled engines**: the release contains no engine binaries or NNUE weights. Engines you add remain governed by their own licenses (for example Pikafish is GPL-3.0 and has NNUE weight terms).
- **Simplified rules**: none of the rule sets, including TianTian, is a complete official referee or Tencent's official implementation. “Forced move” notices are replaced with direct loss and not every platform rule case is covered.
- **Protocols and formats**: UCI only; records are PGN/TXT/JSON, not XQF; the cloud database is an external network service and a failed query does not affect local features.
- **Cross-platform**: releases provide Windows x64/ARM64 zip, Linux x64/ARM64 (tar.gz, deb, rpm) and macOS arm64/x64 (tar.gz, dmg). Preventing sleep on Linux needs `systemd-inhibit`; the window needs an OpenGL driver. Linux packages keep configuration in `~/.config/enginepk/config.json`; the macOS `.app` initializes `~/Library/Application Support/EnginePK/config.json` on first launch. Statistics are approximation methods (normal-approximation confidence intervals and trinomial SPRT with fixed draw rate); SPRT applies to exactly two engines.

Source code is released under the [MIT License](LICENSE). See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md), [docs/RULES.md](docs/RULES.md) for rule boundaries and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for architecture, events and extension points.
