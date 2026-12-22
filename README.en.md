# EnginePK

<img src="assets/icon.png" width="72" height="72" align="right" alt="EnginePK icon">

[简体中文](README.md) | [English](README.en.md)

**A cross-platform Xiangqi (Chinese chess) UCI / UCCI engine match runner: native window + standalone CLI.** It ships no engines — bring your own to run batch matches, leagues and record reviews.

> Current version **1.3.4** · [Changelog](CHANGELOG.md) · [Test report](docs/TEST_REPORT.md) · [Download the latest release](https://github.com/Gumingjie0312/EnginePK/releases/latest)

![EnginePK main window](docs/screenshots/gui-main.png)

## Quick start

1. Download and unpack the package for your platform from [Releases](https://github.com/Gumingjie0312/EnginePK/releases/latest); on Windows run `enginepk-gui.exe` (keep `enginepk.exe`, the CLI, in the same folder).
2. In **Engines & Parameters** on the left click **＋ Add engine** and pick a Xiangqi engine executable (UCI or UCCI); its options are probed automatically. Add and select at least **two engines**.
3. Choose the rule set, time control and opening mode in the top bar, then click **Start Match**.
4. Finished games are archived to `records/red_win`, `records/black_win` and `records/draw` (PGN / TXT / JSON). Click **View** in **Match history** to step through a record.

![Live match: parallel overview, board arrows and thinking streams](docs/screenshots/gui-match.png)

## How it works

EnginePK has no playing strength of its own — it is the **referee + scheduler**:

1. **Window and CLI are separate**: the native window (Rust + egui) only handles configuration and display; every match is executed by the CLI next to it, `enginepk run --events jsonl`.
2. **Engine processes**: for each game the CLI starts two engine processes (Red and Black) and talks UCI / UCCI: `position` → `go` → `bestmove`, plus `go ponder` / `ponderhit` / `stop` when pondering is enabled.
3. **Adjudication and clocks**: EnginePK validates each move, applies the selected (simplified) rule set and deducts game time / increment / move-time limit; timeouts, illegal moves and engine exits lose the game.
4. **Event stream**: match events (`GameStart`, `Thinking`, `MovePlayed`, `GameEnd`, `Progress`, …) are sent to the window as JSONL and also written to records and engine logs.
5. **Parallel games**: `parallel_games` 1–8; up to N games run at once, each with its own engine processes, position, clock and log. As soon as one game finishes the next scheduled game starts immediately (rolling refill); results are still committed in schedule order.
6. **Resume**: progress and unfinished games are saved in `match_session.json` next to `config.json`; after **Stop & save progress**, **Resume last match** continues from each current board, clock and evaluation.

## Features

- **Engines**: UCI / UCCI; per-engine threads, Hash, pondering and all native UCI options; automatic rule-option matching.
- **Formats**: multi-engine round robins, league scheduling (1–4 legs, up to 8 parallel games), colors swapped every game.
- **Time control**: game time, increment, move-time limit; native ponder / ponderhit / stop; pause / resume / stop.
- **Statistics**: Elo difference, 95% confidence interval, LOS, head-to-head; SPRT early stop (exactly two engines).
- **Openings**: custom FEN, text / XQB / OBK opening books, random openings; openings are shared within each group of `parallel_games` games.
- **Records**: PGN / TXT / JSON; in-app preview with step/auto replay, archived records, import (PGN / JSON / FEN / TXT, plus XQB / OBK opening books), cloud database queries.
- **Logs**: raw per-engine communication in `records/logs/`; timeout / crash reports in `records/logs/crashes/`.
- **UI**: 4 themes, 7 languages, modules can be toggled and moved; growing sections have `>` / `v` collapse toggles.

## Everyday controls

- **Top bar**: `Engines / Match / League / Records / Board / Theme / Modules / System` menus; game progress and Start / Pause / Stop on the right.
- **Stop confirmation** (three choices): `Keep playing`; `Stop & save progress` (immediately stops every thinking engine and saves finished results plus all in-progress games, so the next resume continues from the current boards); `Stop without saving` (discards the task session and unfinished games; complete archived records stay on disk).
- **Parallel overview**: lists **every game** in the current match (including previously finished ones, in game-number order); `● In progress` and `✓ Finished` (with result) are distinguished by badge, color and background; **View** switches the main board. Standings and Elo are recomputed immediately from all finished games — no waiting for a batch or prefix commit.
- **Left match history**: standings, the move list (scrollable) and finished games can all be collapsed.
- **Force a different move on rule violation**: under Match settings → Game options, a repetition violation (perpetual check / chase) stops being an immediate loss — the move is rejected and the offender must choose another legal move (`go ... searchmoves`); with no alternative, or when an engine ignores searchmoves, the normal loss applies. CLI: `--force-change-move`.
- **Settings page**: the top menus open full-page settings (format → opening → time → match options → rule explanation).

![Parallel games: in-progress and finished badges](docs/screenshots/gui-parallel.png)

![League: standings, match graph and fixtures](docs/screenshots/gui-league.png)

![Batch statistics and evaluation graph](docs/screenshots/gui-stats.png)

![Record preview](docs/screenshots/gui-record-preview.png)

More screens: [stop confirmation](docs/screenshots/gui-stop-confirm.png) · [match settings](docs/screenshots/gui-settings.png)

## Rules

| Rule set (config code) | Summary |
|---|---|
| Chinese `chinese` | 3rd repetition: perpetual check / chase-check cycle > perpetual chase > idle; the heavier side loses, otherwise draw. |
| Asian `asian` | At the 2nd occurrence, a single side's perpetual check or chase of the same piece can be penalised; otherwise the 3rd repetition draws. |
| TianTian `tian_tian` | Single-piece perpetual check 6 moves, two pieces 12, three or more 18; chase of the same piece 6; alternating check/chase 12 (multi-piece 18); non-check/non-chase 5th occurrence draws; 400 plies draws. |
| World `world` | 3rd occurrence: only pure perpetual check or chase of the same piece is penalised; alternating check/chase is allowed. |
| Computer `computer` | 3rd occurrence: pure check > pure chase > mixed check/chase > idle; the heavier side loses, otherwise draw. |
| Check only `allow_chase` | At the 2nd occurrence, only a single side's pure perpetual check is penalised; other cycles draw at the 3rd. |
| No judgement `no_judgement` | No cycle liability; only the 60-move no-capture rule and the safety ply limit apply. |

Common: checkmate / stalemate loses; 60 moves without capture (checks and replies are excluded) draws; no attacking material draws; safety limit 4000 plies by default. All are **simplified** implementations, not an official referee — see [docs/RULES.md](docs/RULES.md).

## Command line

`enginepk` (Windows: `enginepk.exe`) lives next to the GUI:

```powershell
.\enginepk.exe --config .\config.json validate
.\enginepk.exe --config .\config.json run --events human --games 4 --rule tian-tian
.\enginepk.exe probe --path .\my-engine.exe --json
```

Subcommands: `run`, `validate`, `engines`, `probe`, `init`, `check-update`, `mock-uci` (a demo/test simulator, not a playing engine).

Common `run` options: `--games`, `--rule`, `--game-time`, `--increment`, `--move-time`, `--ponder`, `--parallel-games`, `--league`, `--engines`, `--fen`, `--record-dir`, `--record-formats`, `--resume`; see `enginepk run --help` for everything. While running, type `pause` / `resume` / `stop` in the terminal.

## Files and data

| Path | Contents |
|---|---|
| `config.json` | Engines, settings and UI state (window changes are saved automatically) |
| `match_session.json` | Unfinished match task, used by **Resume last match** |
| `records/red_win` `records/black_win` `records/draw` | Archived records by result (PGN / TXT / JSON) |
| `records/logs/`, `records/logs/crashes/` | Raw engine communication logs and crash diagnostics |

## Build and test

```powershell
cargo build --release --bins
cargo test
```

Automated tests: **105 passed, 2 ignored** (the live cloud database and live GitHub Releases checks). See [docs/TEST_REPORT.md](docs/TEST_REPORT.md) and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Boundaries and licenses

- No engines or NNUE weights are bundled; engines and weights are supplied by the user under their own licenses.
- Rule sets are simplified; only UCI / UCCI are supported; the cloud database needs a network connection.
- Source code is under the [MIT License](LICENSE); third-party notices: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
