//! 端到端测试：通过真实 CLI 子进程启动内置 UCI 模拟引擎，覆盖调度、计时、
//! Ponder、多种棋规终局、思考摘要、多格式棋谱分类归档与异常判负。

use enginepk::config::AppConfig;
use enginepk::record_view::RecordView;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

static NEXT_ID: AtomicU32 = AtomicU32::new(1);

fn temp_case(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "enginepk-flow-{}-{}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed),
        name
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn cli_exe() -> &'static str {
    env!("CARGO_BIN_EXE_enginepk")
}

fn mock_engine(id: &str, name: &str, args: &[&str]) -> Value {
    json!({
        "id": id,
        "name": name,
        "path": cli_exe(),
        "args": std::iter::once("mock-uci").chain(args.iter().copied()).collect::<Vec<_>>(),
        "threads": 1,
        "hash_mb": 16
    })
}

fn base_config(dir: &Path, engines: Vec<Value>, selected: &[&str], game: Value) -> Value {
    let mut game = game;
    let defaults = json!({
        "total_games": 1,
        "rule": "chinese",
        "game_time_sec": 30,
        "increment_sec": 0,
        "move_time_sec": 0,
        "ponder": false,
        "startup_timeout_sec": 10,
        "max_plies": 100,
        "record_formats": ["pgn", "txt", "json"],
        "record_draws": true,
        "record_dirs": {
            "red_win": "records/red_win",
            "black_win": "records/black_win",
            "draw": "records/draw"
        }
    });
    if let (Some(target), Some(defaults)) = (game.as_object_mut(), defaults.as_object()) {
        for (key, value) in defaults {
            target.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
    json!({
        "variant": "xiangqi",
        "engines": engines,
        "selected": selected,
        "game": game,
        "output_dir": dir.join("records").to_string_lossy()
    })
}

fn run_case(dir: &Path, config: &Value, extra: &[&str]) -> (bool, Vec<Value>, String) {
    let config_path = dir.join("config.json");
    fs::write(&config_path, serde_json::to_string_pretty(config).unwrap()).unwrap();
    let output = Command::new(cli_exe())
        .arg("--config")
        .arg(&config_path)
        .arg("run")
        .arg("--events")
        .arg("jsonl")
        .args(extra)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let events: Vec<Value> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap_or_else(|e| panic!("bad event {line}: {e}")))
        .collect();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    (output.status.success(), events, stderr)
}

fn of_type<'a>(events: &'a [Value], kind: &str) -> Vec<&'a Value> {
    events
        .iter()
        .filter(|event| event["type"] == kind)
        .collect()
}

fn record_paths(value: &Value) -> Vec<PathBuf> {
    value["record_paths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|path| PathBuf::from(path.as_str().unwrap()))
        .collect()
}

fn by_ext<'a>(paths: &'a [PathBuf], extension: &str) -> &'a PathBuf {
    paths
        .iter()
        .find(|path| path.extension().map_or(false, |ext| ext == extension))
        .unwrap_or_else(|| panic!("missing .{extension} in {paths:?}"))
}

fn files_under(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, &mut out);
    out.sort();
    out
}

#[test]
fn probe_and_play_ucci_engine_end_to_end() {
    let output = Command::new(cli_exe())
        .args([
            "probe",
            "--protocol",
            "ucci",
            "--path",
            cli_exe(),
            "--arg",
            "mock-uci",
            "--json",
            "--timeout-sec",
            "5",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "probe ucci failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let info: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(info["name"].as_str().unwrap().contains("UCCI"), "{info}");
    assert!(!info["options"].as_array().unwrap().is_empty());

    let dir = temp_case("ucci-game");
    let mut red = mock_engine(
        "ucci-red",
        "UCCI 红方",
        &["--script", "d8e8", "--delay-ms", "0"],
    );
    red["protocol"] = json!("ucci");
    let black = mock_engine("uci-black", "UCI 黑方", &["--delay-ms", "0"]);
    let config = base_config(
        &dir,
        vec![red, black],
        &["ucci-red", "uci-black"],
        json!({"initial_fen": MATE_IN_ONE_FEN, "move_time_sec": 10}),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "UCCI 对局失败：{stderr}");
    assert_eq!(of_type(&events, "game_end")[0]["result"], "red_win");
    let logs: Vec<String> = fs::read_dir(dir.join("records").join("logs"))
        .unwrap()
        .flatten()
        .filter(|entry| entry.path().extension().and_then(|ext| ext.to_str()) == Some("log"))
        .map(|entry| fs::read_to_string(entry.path()).unwrap())
        .collect();
    assert!(logs.len() >= 2);
    assert!(
        logs.iter()
            .any(|text| text.contains("> ucci") && text.contains("> go time")),
        "红方日志应包含 UCCI 握手与 go time：{}",
        logs.join("\n---\n")
    );
}

#[test]
fn random_opening_and_book_are_reproducible_and_reported() {
    // 随机开局：同一配置两次运行得到相同的每盘初始局面，且不同于标准开局。
    let run_random =
        |tag: &str| -> Vec<String> {
            let dir = temp_case(tag);
            let config = base_config(
                &dir,
                vec![
                    mock_engine("r", "红", &["--delay-ms", "0"]),
                    mock_engine("b", "黑", &["--delay-ms", "0"]),
                ],
                &["r", "b"],
                json!({
                    "total_games": 2,
                    "max_plies": 4,
                    "opening": {"mode": "random", "random_plies": 2, "seed": 12345}
                }),
            );
            let (ok, events, stderr) = run_case(&dir, &config, &[]);
            assert!(ok, "随机开局运行失败：{stderr}");
            let starts = of_type(&events, "game_start");
            assert_eq!(starts.len(), 2);
            for start in &starts {
                assert!(
                    start["opening"]
                        .as_str()
                        .unwrap_or("")
                        .starts_with("随机开局"),
                    "{start}"
                );
            }
            let fens: Vec<String> = starts
                .iter()
                .map(|start| start["initial_fen"].as_str().unwrap().to_string())
                .collect();
            assert!(fens.iter().all(|fen| fen
                != "rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C5C1/9/RNBAKABNR w - - 0 1"));
            let _ = fs::remove_dir_all(&dir);
            fens
        };
    assert_eq!(run_random("random-open-a"), run_random("random-open-b"));

    // 开局库：从 moves 行解析 FEN，并在 GameStart.opening 中报告标签。
    let dir = temp_case("book-open");
    let book = dir.join("book.txt");
    fs::write(
        &book,
        "moves h2e2 h9g7 # 中炮对屏风马\nmoves b0c2 h9g7 | 起马局\n",
    )
    .unwrap();
    let config = base_config(
        &dir,
        vec![
            mock_engine("r", "红", &["--delay-ms", "0"]),
            mock_engine("b", "黑", &["--delay-ms", "0"]),
        ],
        &["r", "b"],
        json!({
            "total_games": 2,
            "max_plies": 4,
            "opening": {"mode": "book", "book_path": book.to_string_lossy()}
        }),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "开局库运行失败：{stderr}");
    let starts = of_type(&events, "game_start");
    for start in &starts {
        assert!(start["opening"]
            .as_str()
            .unwrap_or("")
            .starts_with("开局库"));
    }
}

#[test]
fn gui_resolved_snapshot_runs_random_and_relative_book_openings() {
    // GUI 把运行快照写到临时目录；这里模拟 AppConfig::resolve().to_config()
    // 后把快照放到另一个目录运行 CLI，覆盖“随机开局不生效”与相对开局库失联。
    for (tag, opening, expected_prefix) in [
        (
            "gui-random",
            json!({"mode": "random", "random_plies": 4, "seed": 20261221}),
            "随机开局",
        ),
        (
            "gui-book",
            json!({"mode": "book", "book_path": "book.txt"}),
            "开局库",
        ),
    ] {
        let base = temp_case(tag);
        fs::write(
            base.join("book.txt"),
            "moves h2e2 h9g7 # 中炮对屏风马\nmoves b0c2 h9g7 | 起马局\n",
        )
        .unwrap();
        let config_value = base_config(
            &base,
            vec![
                mock_engine("r", "红方", &["--delay-ms", "0"]),
                mock_engine("b", "黑方", &["--delay-ms", "0"]),
            ],
            &["r", "b"],
            json!({"total_games": 2, "max_plies": 4, "opening": opening}),
        );
        let app: AppConfig = serde_json::from_value(config_value).unwrap();
        let resolved = app.resolve(&base).unwrap();
        let snapshot = resolved.to_config();
        if let Some(path) = snapshot.game.opening.book_path.as_deref() {
            assert!(
                Path::new(path).is_absolute(),
                "快照中的开局库路径必须已按配置目录解析：{path}"
            );
        }
        // 模拟 GUI 的临时运行快照目录（与配置目录不同）。
        let run_dir = temp_case(&format!("{tag}-run"));
        let snapshot_path = run_dir.join("config.json");
        fs::write(
            &snapshot_path,
            serde_json::to_string_pretty(&snapshot).unwrap(),
        )
        .unwrap();
        let output = Command::new(cli_exe())
            .arg("--config")
            .arg(&snapshot_path)
            .arg("run")
            .arg("--events")
            .arg("jsonl")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let events: Vec<Value> = stdout
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert!(
            output.status.success(),
            "{tag} failed: {}\n{}",
            String::from_utf8_lossy(&output.stderr),
            stdout
        );
        let starts = of_type(&events, "game_start");
        assert_eq!(starts.len(), 2, "{tag}: {stdout}");
        for start in starts {
            assert!(
                start["opening"]
                    .as_str()
                    .unwrap_or("")
                    .starts_with(expected_prefix),
                "{tag}: 开局未生效 {start}"
            );
        }
    }
}

#[test]
fn sprt_stops_match_early_and_reports_statistics() {
    let dir = temp_case("sprt");
    let config = base_config(
        &dir,
        vec![
            mock_engine("strong", "强方", &["--script", "d8e8", "--delay-ms", "0"]),
            mock_engine("weak", "弱方", &["--delay-ms", "0"]),
        ],
        &["strong", "weak"],
        json!({
            "initial_fen": MATE_IN_ONE_FEN,
            "total_games": 100,
            "swap_colors_each_game": false,
            "move_time_sec": 10,
            "record_formats": ["json"],
            "sprt": {"enabled": true, "elo0": 0.0, "elo1": 50.0, "alpha": 0.05, "beta": 0.05}
        }),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "SPRT 运行失败：{stderr}");
    let end = of_type(&events, "match_end")[0];
    assert_eq!(end["aborted"], false);
    assert!(end["finished_games"].as_u64().unwrap() < 100);
    assert_eq!(end["stats"]["sprt"]["decision"], "accept_h1");
    let final_progress = of_type(&events, "progress").last().copied().unwrap();
    assert_eq!(final_progress["stats"]["engines"][0]["score_rate"], 1.0);
    assert!(
        final_progress["stats"]["engines"][0]["games"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(final_progress["stats"]["pairs"][0]["a_score_rate"], 1.0);
    assert_eq!(final_progress["stats"]["engines"][0]["elo"], Value::Null);
    let last_status = of_type(&events, "status").last().copied().unwrap();
    assert_eq!(last_status["state"], "finished");
    assert!(last_status["message"].as_str().unwrap().contains("SPRT"));
}

#[test]
fn game_json_records_evaluations_for_review() {
    let dir = temp_case("eval-json");
    let config = mate_config(&dir);
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "{stderr}");
    let end = of_type(&events, "game_end")[0];
    let paths = record_paths(end);
    let json_path = by_ext(&paths, "json").clone();
    let value: Value = serde_json::from_str(&fs::read_to_string(&json_path).unwrap()).unwrap();
    let evals = value["evaluations"]
        .as_array()
        .expect("JSON 棋谱应包含 evaluations");
    assert!(!evals.is_empty());
    assert!(evals[0]["ply"].as_u64().unwrap() >= 1);
    assert!(evals[0]["cp"].is_number() || evals[0]["mate"].is_number());
    let views = RecordView::from_file(&json_path).unwrap();
    assert!(
        !views[0].evaluations.is_empty(),
        "导入 JSON 后应带回评估曲线"
    );
}

#[test]
fn engine_crash_writes_log_and_crash_diagnostic() {
    let dir = temp_case("crash-log");
    let config = base_config(
        &dir,
        vec![
            mock_engine(
                "red",
                "会崩溃的红方",
                &["--crash-at", "1", "--delay-ms", "0"],
            ),
            mock_engine("black", "黑方", &["--delay-ms", "0"]),
        ],
        &["red", "black"],
        json!({"initial_fen": MATE_IN_ONE_FEN, "move_time_sec": 10, "record_formats": ["json"]}),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "{stderr}");
    let end = of_type(&events, "game_end")[0];
    assert_eq!(end["reason"], "engine_error");
    let diagnostics = of_type(&events, "engine_diagnostic");
    let crash = diagnostics
        .iter()
        .find_map(|item| item["crash_path"].as_str())
        .expect("崩溃后应发出带 crash_path 的诊断事件");
    let crash_path = Path::new(crash);
    assert!(crash_path.is_file(), "崩溃报告应存在：{crash}");
    let text = fs::read_to_string(crash_path).unwrap();
    assert!(text.contains("原因："), "{text}");
    assert!(text.contains("退出状态："), "{text}");
    assert!(text.contains("最近"), "{text}");
    let logs: Vec<PathBuf> = fs::read_dir(dir.join("records").join("logs"))
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("log"))
        .collect();
    assert!(logs.len() >= 2, "每方都应有一份引擎日志：{logs:?}");
}

#[test]
fn engine_logs_switch_off_writes_no_logs_or_crash_reports() {
    let dir = temp_case("no-engine-logs");
    let (ok, events, stderr) = run_case(
        &dir,
        &base_config(
            &dir,
            vec![
                mock_engine("red", "红方", &["--crash-at", "1", "--delay-ms", "0"]),
                mock_engine("black", "黑方", &["--delay-ms", "0"]),
            ],
            &["red", "black"],
            json!({
                "initial_fen": MATE_IN_ONE_FEN,
                "move_time_sec": 10,
                "engine_logs": false,
                "record_formats": ["json"]
            }),
        ),
        &[],
    );
    assert!(ok, "{stderr}");
    assert_eq!(of_type(&events, "game_end")[0]["reason"], "engine_error");
    assert!(
        !dir.join("records").join("logs").exists(),
        "关闭引擎日志后不应创建 logs/ 目录（包括崩溃诊断）"
    );
    for diagnostic in of_type(&events, "engine_diagnostic") {
        assert!(
            diagnostic["log_path"].is_null() && diagnostic["crash_path"].is_null(),
            "关闭日志后不应发出带日志/崩溃路径的诊断事件：{diagnostic}"
        );
    }
    // CLI --no-engine-logs 也能覆盖配置并关闭记录。
    let dir2 = temp_case("no-engine-logs-cli");
    let config = base_config(
        &dir2,
        vec![
            mock_engine("red", "红方", &["--delay-ms", "0"]),
            mock_engine("black", "黑方", &["--delay-ms", "0"]),
        ],
        &["red", "black"],
        json!({"initial_fen": MATE_IN_ONE_FEN, "move_time_sec": 10, "record_formats": ["json"]}),
    );
    let (ok, events, stderr) = run_case(&dir2, &config, &["--no-engine-logs"]);
    assert!(ok, "{stderr}");
    assert!(of_type(&events, "game_end")[0]["result"].is_string());
    assert!(
        !dir2.join("records").join("logs").exists(),
        "--no-engine-logs 不应写日志目录"
    );
}

#[test]
fn parallel_batches_are_interleaved_but_committed_in_schedule_order() {
    // 两引擎对战：--parallel-games 3，一批同时起三盘；结果仍按盘号 1,2,3,4,5 提交。
    let dir = temp_case("parallel-two-engine");
    let config = base_config(
        &dir,
        vec![
            mock_engine("strong", "强方", &["--script", "d8e8", "--delay-ms", "25"]),
            mock_engine("weak", "弱方", &["--delay-ms", "25"]),
        ],
        &["strong", "weak"],
        json!({
            "initial_fen": MATE_IN_ONE_FEN,
            "total_games": 5,
            "swap_colors_each_game": false,
            "move_time_sec": 10,
            "record_formats": ["json"],
            "opening": {"mode": "off"}
        }),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &["--parallel-games", "3"]);
    assert!(ok, "parallel two-engine failed: {stderr}");
    let starts = of_type(&events, "game_start");
    let ends = of_type(&events, "game_end");
    assert_eq!(starts.len(), 5);
    assert_eq!(ends.len(), 5);
    let first_end = events
        .iter()
        .position(|event| event["type"] == "game_end")
        .unwrap();
    let started_before_first_end = events[..first_end]
        .iter()
        .filter(|event| event["type"] == "game_start")
        .count();
    assert!(
        started_before_first_end >= 3,
        "parallel 3 应先在第一批启动至少三盘，而不是一盘结束后才开下一盘：{started_before_first_end}"
    );
    let mut started_games: Vec<u64> = starts
        .iter()
        .map(|start| start["game"].as_u64().unwrap())
        .collect();
    started_games.sort();
    assert_eq!(started_games, vec![1, 2, 3, 4, 5]);
    let mut ended_games: Vec<u64> = ends
        .iter()
        .map(|end| end["game"].as_u64().unwrap())
        .collect();
    ended_games.sort();
    assert_eq!(ended_games, vec![1, 2, 3, 4, 5]);
    // 每盘的红色 ID 始终为 strong（关闭交换），不能因并行而串到另一盘。
    for start in &starts {
        assert_eq!(start["red"]["id"], "strong", "{start}");
        assert_eq!(start["black"]["id"], "weak", "{start}");
    }
    for end in &ends {
        assert_eq!(end["result"], "red_win", "{end}");
        assert_eq!(end["record_paths"].as_array().unwrap().len(), 1, "{end}");
    }
    let progress: Vec<u64> = of_type(&events, "progress")
        .iter()
        .map(|event| event["finished_games"].as_u64().unwrap())
        .collect();
    assert_eq!(
        progress,
        vec![1, 2, 3, 4, 5],
        "并行批次也必须按赛程顺序提交 Progress，不能按完成先后跳号"
    );
    let end = of_type(&events, "match_end")[0];
    assert_eq!(end["finished_games"], 5);
    assert_eq!(end["aborted"], false);
    assert_eq!(end["scoreboard"][0]["engine_id"], "strong");
    assert_eq!(end["scoreboard"][0]["points"], 5.0);
    assert_eq!(end["scoreboard"][0]["games"], 5);
    let paths: BTreeSet<String> = ends
        .iter()
        .map(|end| end["record_paths"][0].as_str().unwrap().to_string())
        .collect();
    assert_eq!(paths.len(), 5, "并行对局的棋谱路径必须彼此独立");

    // 三引擎单循环联赛：legs=1 => 3 轮 3 场；parallel_games=2 先同时下 2 盘。
    let dir = temp_case("parallel-league");
    let engines = ["a", "b", "c"]
        .iter()
        .map(|id| {
            mock_engine(
                id,
                &format!("联赛{id}"),
                &["--script", "d8e8", "--delay-ms", "30"],
            )
        })
        .collect::<Vec<_>>();
    let config = base_config(
        &dir,
        engines,
        &["a", "b", "c"],
        json!({
            "initial_fen": MATE_IN_ONE_FEN,
            "total_games": 3,
            "move_time_sec": 10,
            "record_formats": ["json"],
            "parallel_games": 2,
            "league": {"enabled": true, "name": "并行测试联赛", "legs": 1}
        }),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "parallel league failed: {stderr}");
    let starts = of_type(&events, "game_start");
    let ends = of_type(&events, "game_end");
    assert_eq!(starts.len(), 3);
    assert_eq!(ends.len(), 3);
    let first_end = events
        .iter()
        .position(|event| event["type"] == "game_end")
        .unwrap();
    let started_before_first_end = events[..first_end]
        .iter()
        .filter(|event| event["type"] == "game_start")
        .count();
    assert!(
        started_before_first_end >= 2,
        "联赛 parallel 2 应先同时启动前两盘"
    );
    let progress: Vec<u64> = of_type(&events, "progress")
        .iter()
        .map(|event| event["finished_games"].as_u64().unwrap())
        .collect();
    assert_eq!(progress, vec![1, 2, 3]);
    let match_end = of_type(&events, "match_end")[0];
    assert_eq!(match_end["finished_games"], 3);
    assert_eq!(match_end["aborted"], false);
    assert_eq!(match_end["scoreboard"].as_array().unwrap().len(), 3);
    assert_eq!(
        match_end["scoreboard"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["games"].as_u64().unwrap())
            .sum::<u64>(),
        6,
        "三盘各记两个引擎，不能重复或丢盘"
    );
    let start = of_type(&events, "match_start")[0];
    assert_eq!(start["schedule"].as_array().unwrap().len(), 3);
    assert_eq!(start["total_games"], 3);
}

const MATE_IN_ONE_FEN: &str = "4k4/1N1R1R3/9/9/9/9/4P4/9/9/4K4 w - - 0 1";
const CHECK_LOOP_FEN: &str = "4k4/R8/9/9/9/9/9/9/9/5K3 w - - 0 1";
const CHECK_RED_SCRIPT: &str = "a8a9,a9a8,a8a9,a9a8";
const CHECK_BLACK_SCRIPT: &str = "e9e8,e8e9,e9e8,e8e9";
// 两个边兵避免双方无进攻子力提前和棋，专门检验士的往返循环。
const SHUFFLE_FEN: &str = "3a1k3/9/9/p8/9/9/P8/9/9/3AK4 w - - 0 1";

fn mate_config(dir: &Path) -> Value {
    base_config(
        dir,
        vec![
            mock_engine("red", "脚本红方", &["--script", "d8e8", "--delay-ms", "1"]),
            mock_engine("black", "脚本黑方", &["--delay-ms", "1"]),
        ],
        &["red", "black"],
        json!({"initial_fen": MATE_IN_ONE_FEN, "move_time_sec": 10}),
    )
}

fn shuffle_config(dir: &Path, extra_game: Value) -> Value {
    let mut game = json!({
        "initial_fen": SHUFFLE_FEN,
        "record_draws": true
    });
    if let (Some(target), Some(extra)) = (game.as_object_mut(), extra_game.as_object()) {
        for (key, value) in extra {
            target.insert(key.clone(), value.clone());
        }
    }
    base_config(
        dir,
        vec![
            mock_engine(
                "red",
                "红士",
                &[
                    "--style",
                    "first",
                    "--script",
                    "d0e1,e1d0,d0e1,e1d0",
                    "--delay-ms",
                    "1",
                ],
            ),
            mock_engine(
                "black",
                "黑士",
                &[
                    "--style",
                    "first",
                    "--script",
                    "d9e8,e8d9,d9e8,e8d9",
                    "--delay-ms",
                    "1",
                ],
            ),
        ],
        &["red", "black"],
        game,
    )
}

#[test]
fn decisive_and_draw_games_export_three_formats_to_result_folders() {
    // 一步杀：红方 d8e8 车六平五 将死，写入 records/red_win。
    let dir = temp_case("mate");
    let config = mate_config(&dir);
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "stderr: {stderr}");
    let end = of_type(&events, "game_end")[0];
    assert_eq!(end["result"], "red_win");
    assert_eq!(end["reason"], "checkmate");
    assert_eq!(end["plies"], 1);
    let paths = record_paths(end);
    assert_eq!(paths.len(), 3);
    let extensions: BTreeSet<String> = paths
        .iter()
        .map(|p| p.extension().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        extensions,
        BTreeSet::from(["pgn".into(), "txt".into(), "json".into()])
    );
    let red_dir = dir.join("records").join("red_win");
    assert!(paths
        .iter()
        .all(|p| p.is_file() && p.parent() == Some(red_dir.as_path())));
    assert_eq!(PathBuf::from(end["record_dir"].as_str().unwrap()), red_dir);

    let pgn = fs::read_to_string(by_ext(&paths, "pgn")).unwrap();
    assert!(pgn.contains("[Result \"1-0\"]"));
    assert!(pgn.contains("[Variant \"Xiangqi\"]"));
    assert!(pgn.contains("1. d8e8 {车六平五} 1-0"));
    assert!(pgn.contains("[Event \"机斗引擎对战\"]"));
    let txt = fs::read_to_string(by_ext(&paths, "txt")).unwrap();
    assert!(txt.contains("机斗 · 中国象棋棋谱"));
    assert!(txt.contains("车六平五"));
    assert!(txt.contains("结果：红胜（1-0）"));
    assert!(txt.contains("最终局面（FEN）："));
    let json: Value =
        serde_json::from_str(&fs::read_to_string(by_ext(&paths, "json")).unwrap()).unwrap();
    assert_eq!(json["result"], "1-0");
    assert_eq!(json["result_label"], "红胜");
    assert_eq!(json["termination_code"], "checkmate");
    assert_eq!(json["moves"][0]["iccs"], "d8e8");
    assert_eq!(json["moves"][0]["chinese"], "车六平五");
    assert_eq!(of_type(&events, "move_played")[0]["notation"], "车六平五");
    let summary = of_type(&events, "match_end")[0];
    assert_eq!(summary["finished_games"], 1);
    assert_eq!(summary["decided"], 1);
    assert_eq!(summary["draws"], 0);
    assert_eq!(summary["records"].as_array().unwrap().len(), 3);
    let _ = fs::remove_dir_all(dir);

    // 三次重复和棋：默认同样导出三种格式，但进入独立的 draw 文件夹。
    let dir = temp_case("draw");
    let config = shuffle_config(&dir, json!({}));
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "stderr: {stderr}");
    let end = of_type(&events, "game_end")[0];
    assert_eq!(end["result"], "draw");
    assert_eq!(end["reason"], "threefold_repetition");
    let paths = record_paths(end);
    assert_eq!(paths.len(), 3);
    let draw_dir = dir.join("records").join("draw");
    assert!(paths
        .iter()
        .all(|p| p.is_file() && p.parent() == Some(draw_dir.as_path())));
    assert_eq!(PathBuf::from(end["record_dir"].as_str().unwrap()), draw_dir);
    let pgn = fs::read_to_string(by_ext(&paths, "pgn")).unwrap();
    assert!(pgn.contains("[Result \"1/2-1/2\"]"));
    assert!(pgn.contains("[Termination \"三次重复 · 和棋\"]"));
    let json: Value =
        serde_json::from_str(&fs::read_to_string(by_ext(&paths, "json")).unwrap()).unwrap();
    assert_eq!(json["result"], "1/2-1/2");
    assert_eq!(json["result_label"], "和棋");
    assert_eq!(json["move_count"], 8);
    assert!(end["remaining_ms"]
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v.as_u64().unwrap() > 0));
    assert_eq!(of_type(&events, "move_played").len(), 8);
    let summary = of_type(&events, "match_end")[0];
    assert_eq!(summary["draws"], 1);
    assert_eq!(summary["decided"], 0);
    assert_eq!(summary["records"].as_array().unwrap().len(), 3);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn parallel_batch_shares_one_random_opening_and_next_batch_reseeds() {
    let dir = temp_case("parallel-shared-opening");
    let config = base_config(
        &dir,
        vec![
            mock_engine("a", "甲", &["--delay-ms", "0"]),
            mock_engine("b", "乙", &["--delay-ms", "0"]),
        ],
        &["a", "b"],
        json!({
            "total_games": 4,
            "parallel_games": 2,
            "move_time_sec": 10,
            "max_plies": 8,
            "record_formats": ["json"],
            "opening": {"mode": "random", "random_plies": 4, "seed": 123456}
        }),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "parallel shared opening failed: {stderr}");
    let mut starts = of_type(&events, "game_start");
    starts.sort_by_key(|start| start["game"].as_u64().unwrap());
    assert_eq!(starts.len(), 4);
    assert_eq!(
        starts[0]["initial_fen"], starts[1]["initial_fen"],
        "同一并行批次的随机开局 FEN 必须一致"
    );
    assert_eq!(
        starts[0]["opening"]
            .as_str()
            .unwrap()
            .replace("（本批统一）", ""),
        starts[1]["opening"]
            .as_str()
            .unwrap()
            .replace("（本批统一）", "")
    );
    assert_eq!(starts[2]["initial_fen"], starts[3]["initial_fen"]);
    assert_eq!(
        starts[2]["opening"]
            .as_str()
            .unwrap()
            .replace("（本批统一）", ""),
        starts[3]["opening"]
            .as_str()
            .unwrap()
            .replace("（本批统一）", "")
    );
    assert!(starts[0]["opening"].as_str().unwrap().contains("随机开局"));
    assert!(
        !starts[0]["opening"].as_str().unwrap().contains("本批统一"),
        "批首盘保持原始标签"
    );
    assert!(
        starts[1]["opening"].as_str().unwrap().contains("本批统一"),
        "同批后续盘应标出与批首共用同一随机开局"
    );
    assert!(starts[3]["opening"].as_str().unwrap().contains("本批统一"));
    let end = of_type(&events, "match_end")[0];
    assert_eq!(end["finished_games"], 4);
    assert_eq!(end["aborted"], false);
}

#[test]
fn record_formats_folders_and_draw_toggle_are_user_configurable() {
    // 用户指定红胜文件夹 + 只选 PGN/JSON 两种格式。
    let dir = temp_case("custom-win");
    let mut config = mate_config(&dir);
    config["game"]["record_formats"] = json!(["pgn", "json"]);
    config["game"]["record_dirs"] = json!({
        "red_win": "custom/我的红胜",
        "black_win": "custom/黑胜",
        "draw": "custom/和棋"
    });
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "stderr: {stderr}");
    let end = of_type(&events, "game_end")[0];
    let paths = record_paths(end);
    assert_eq!(paths.len(), 2);
    let red_dir = dir.join("custom").join("我的红胜");
    assert!(paths
        .iter()
        .all(|p| p.is_file() && p.parent() == Some(red_dir.as_path())));
    assert!(paths.iter().any(|p| p.extension().unwrap() == "pgn"));
    assert!(paths.iter().any(|p| p.extension().unwrap() == "json"));
    assert!(!paths.iter().any(|p| p.extension().unwrap() == "txt"));
    assert!(files_under(&dir.join("custom").join("黑胜")).is_empty());
    assert!(files_under(&dir.join("custom").join("和棋")).is_empty());
    let _ = fs::remove_dir_all(dir);

    // 关闭“保存和棋”后，和棋不产生任何文件，也不计入 records。
    let dir = temp_case("no-draw");
    let config = shuffle_config(
        &dir,
        json!({
            "record_formats": ["txt"],
            "record_draws": false,
            "record_dirs": {"red_win": "w", "black_win": "l", "draw": "custom-draw"}
        }),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "stderr: {stderr}");
    let end = of_type(&events, "game_end")[0];
    assert_eq!(end["result"], "draw");
    assert_eq!(record_paths(end).len(), 0);
    assert!(end["record_dir"].is_null());
    let summary = of_type(&events, "match_end")[0];
    assert_eq!(summary["draws"], 1);
    assert_eq!(summary["records"].as_array().unwrap().len(), 0);
    assert!(!dir.join("custom-draw").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn ponder_hits_and_think_summaries_show_nps_and_chinese_pv() {
    let dir = temp_case("ponder");
    let config = base_config(
        &dir,
        vec![
            mock_engine(
                "red",
                "长将红方",
                &[
                    "--style",
                    "first",
                    "--script",
                    CHECK_RED_SCRIPT,
                    "--delay-ms",
                    "2",
                ],
            ),
            mock_engine(
                "black",
                "应将黑方",
                &[
                    "--style",
                    "first",
                    "--script",
                    CHECK_BLACK_SCRIPT,
                    "--delay-ms",
                    "2",
                ],
            ),
        ],
        &["red", "black"],
        json!({"initial_fen": CHECK_LOOP_FEN, "ponder": true}),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "stderr: {stderr}");
    let moves = of_type(&events, "move_played");
    let ucis: Vec<&str> = moves.iter().map(|m| m["uci"].as_str().unwrap()).collect();
    assert_eq!(
        ucis,
        ["a8a9", "e9e8", "a9a8", "e8e9", "a8a9", "e9e8", "a9a8", "e8e9"]
    );
    assert!(
        moves.iter().any(|m| m["by_ponderhit"] == true),
        "开启 Ponder 且预测正确时应至少有一次 ponderhit"
    );
    let thinking = of_type(&events, "thinking");
    assert!(thinking.iter().any(|line| line["pondering"] == true));
    assert!(thinking.iter().any(|line| line["pondering"] == false));
    // 原始 UCI 行仍保留在 raw 里供调试，但面向用户的 summary 必须是 NPS + 中文推测步。
    let first_pv = thinking
        .iter()
        .find(|line| !line["pv_notation"].as_array().unwrap().is_empty())
        .expect("应有带主变的 info 行");
    assert!(first_pv["raw"].as_str().unwrap().starts_with("info "));
    let first_summary = first_pv["summary"].as_str().unwrap();
    assert!(first_summary.starts_with("NPS "), "{first_summary}");
    assert!(first_summary.contains("推测步："), "{first_summary}");
    assert!(first_summary.contains("车九进一 将5进1"), "{first_summary}");
    assert!(
        !first_summary.contains("a8a9"),
        "摘要不应直接展示 UCI 坐标：{first_summary}"
    );
    assert_eq!(first_pv["pv_notation"][0], "车九进一");
    assert_eq!(first_pv["pv_notation"][1], "将5进1");
    let info_string = thinking
        .iter()
        .find(|line| line["info"].is_null())
        .expect("mock 会输出 info string");
    let human = info_string["summary"].as_str().unwrap();
    assert!(!human.starts_with("info string"), "{human}");
    assert!(human.starts_with("引擎信息："), "{human}");

    let end = of_type(&events, "game_end")[0];
    assert_eq!(end["result"], "black_win");
    assert_eq!(end["reason"], "perpetual_check");
    let paths = record_paths(end);
    assert_eq!(paths.len(), 3);
    let black_dir = dir.join("records").join("black_win");
    assert!(paths
        .iter()
        .all(|p| p.parent() == Some(black_dir.as_path())));
    let pgn = fs::read_to_string(by_ext(&paths, "pgn")).unwrap();
    assert!(pgn.contains("[Result \"0-1\"]"));
    assert!(pgn.contains("[Termination \"长将判负\"]"));
    assert!(pgn.contains("4. a9a8 {车九退一} e8e9 {将5退1} 0-1"));
    assert_eq!(of_type(&events, "progress")[0]["scoreboard"][1]["wins"], 1);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn asian_rule_decides_single_side_perpetual_check_at_second_occurrence() {
    let dir = temp_case("asian");
    let config = base_config(
        &dir,
        vec![
            mock_engine(
                "red",
                "长将红方",
                &["--script", CHECK_RED_SCRIPT, "--delay-ms", "1"],
            ),
            mock_engine(
                "black",
                "应将黑方",
                &[
                    "--style",
                    "first",
                    "--script",
                    CHECK_BLACK_SCRIPT,
                    "--delay-ms",
                    "1",
                ],
            ),
        ],
        &["red", "black"],
        json!({"initial_fen": CHECK_LOOP_FEN, "rule": "asian"}),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "stderr: {stderr}");
    let end = of_type(&events, "game_end")[0];
    assert_eq!(end["reason"], "perpetual_check");
    assert_eq!(end["plies"], 4, "亚规简化版第二次出现循环时即判长将方负");
    let paths = record_paths(end);
    assert_eq!(paths.len(), 3);
    assert!(by_ext(&paths, "pgn").is_file());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn tian_tian_rule_runs_via_cli_and_ends_after_seventh_check() {
    let dir = temp_case("tian-tian");
    let config = base_config(
        &dir,
        vec![
            mock_engine(
                "red",
                "长将红方",
                &[
                    "--style",
                    "first",
                    "--script",
                    "a8a9,a9a8,a8a9,a9a8,a8a9,a9a8,a8a9",
                    "--delay-ms",
                    "1",
                ],
            ),
            mock_engine(
                "black",
                "应将黑方",
                &[
                    "--style",
                    "first",
                    "--script",
                    "e9e8,e8e9,e9e8,e8e9,e9e8,e8e9,e9e8,e8e9,e9e8,e8e9,e9e8,e8e9",
                    "--delay-ms",
                    "1",
                ],
            ),
        ],
        &["red", "black"],
        json!({"initial_fen": CHECK_LOOP_FEN, "rule": "tian_tian"}),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "stderr: {stderr}");
    let end = of_type(&events, "game_end")[0];
    assert_eq!(end["result"], "black_win");
    assert_eq!(end["reason"], "perpetual_check");
    assert_eq!(end["plies"], 13, "天天象棋一子长将允许6次将军，第7次判负");
    let paths = record_paths(end);
    assert_eq!(paths.len(), 3);
    assert!(paths
        .iter()
        .all(|p| p.is_file() && p.parent() == Some(dir.join("records/black_win").as_path())));
    let pgn = fs::read_to_string(by_ext(&paths, "pgn")).unwrap();
    assert!(pgn.contains("[GameRule \"天天象棋规则（简化） (tian_tian)\"]"));
    assert!(pgn.contains("[Termination \"长将判负\"]"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn other_rule_presets_run_end_to_end() {
    // 世规/程序竞赛规/只禁长将/不判循环作为配置值可通过 CLI 正常执行。
    let expectations: [(&str, Option<&str>, u32, &str); 4] = [
        ("world", Some("perpetual_check"), 8, "black_win"),
        ("computer", Some("perpetual_check"), 8, "black_win"),
        ("allow_chase", Some("perpetual_check"), 4, "black_win"),
        ("no_judgement", None, 10, "draw"),
    ];
    for (rule, reason, plies, result) in expectations {
        let dir = temp_case(rule);
        let config = base_config(
            &dir,
            vec![
                mock_engine(
                    "red",
                    "红",
                    &[
                        "--style",
                        "first",
                        "--script",
                        CHECK_RED_SCRIPT,
                        "--delay-ms",
                        "1",
                    ],
                ),
                mock_engine(
                    "black",
                    "黑",
                    &[
                        "--style",
                        "first",
                        "--script",
                        CHECK_BLACK_SCRIPT,
                        "--delay-ms",
                        "1",
                    ],
                ),
            ],
            &["red", "black"],
            json!({"initial_fen": CHECK_LOOP_FEN, "rule": rule, "record_draws": false}),
        );
        if rule == "no_judgement" {
            let (ok, events, stderr) = run_case(&dir, &config, &["--max-plies", "10"]);
            assert!(ok, "stderr: {stderr}");
            let end = of_type(&events, "game_end")[0];
            assert_eq!(end["reason"], "move_limit");
            assert_eq!(end["plies"], 10);
            assert_eq!(end["result"], "draw");
            // 未判决的盘面无论重复多少次，都不会出现循环判负。
            assert!(of_type(&events, "game_end").len() == 1);
        } else {
            let (ok, events, stderr) = run_case(&dir, &config, &[]);
            assert!(ok, "stderr: {stderr}");
            let end = of_type(&events, "game_end")[0];
            assert_eq!(end["reason"], reason.unwrap(), "rule {rule}");
            assert_eq!(end["plies"], plies, "rule {rule}");
            assert_eq!(end["result"], result, "rule {rule}");
        }
        let _ = fs::remove_dir_all(dir);
    }
}

#[test]
fn illegal_move_crash_and_timeout_are_forfeits_with_records() {
    let dir = temp_case("illegal");
    let config = base_config(
        &dir,
        vec![
            mock_engine("a", "非法甲", &["--illegal-at", "1"]),
            mock_engine("b", "正常乙", &["--delay-ms", "1"]),
        ],
        &["a", "b"],
        json!({"move_time_sec": 10}),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "stderr: {stderr}");
    let end = of_type(&events, "game_end")[0];
    assert_eq!(end["result"], "black_win");
    assert_eq!(end["reason"], "illegal_move");
    assert!(end["detail"].as_str().unwrap().contains("a9j9"));
    let paths = record_paths(end);
    assert_eq!(paths.len(), 3);
    assert!(paths
        .iter()
        .all(|p| p.is_file() && p.parent() == Some(dir.join("records/black_win").as_path())));
    let _ = fs::remove_dir_all(dir);

    let dir = temp_case("crash");
    let config = base_config(
        &dir,
        vec![
            mock_engine("a", "崩溃甲", &["--crash-at", "1"]),
            mock_engine("b", "正常乙", &["--delay-ms", "1"]),
        ],
        &["a", "b"],
        json!({"move_time_sec": 10}),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "stderr: {stderr}");
    let end = of_type(&events, "game_end")[0];
    assert_eq!(end["result"], "black_win");
    assert_eq!(end["reason"], "engine_error");
    assert_eq!(record_paths(end).len(), 3);
    assert!(record_paths(end).iter().all(|p| p.is_file()));
    let _ = fs::remove_dir_all(dir);

    // 局时 1 秒 + 200ms 通信宽限；甲每步睡 1400ms，应超时判负。
    let dir = temp_case("timeout");
    let config = base_config(
        &dir,
        vec![
            mock_engine("a", "慢甲", &["--delay-ms", "1400"]),
            mock_engine("b", "正常乙", &["--delay-ms", "1"]),
        ],
        &["a", "b"],
        json!({"game_time_sec": 1}),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "stderr: {stderr}");
    let end = of_type(&events, "game_end")[0];
    assert_eq!(end["result"], "black_win");
    assert_eq!(end["reason"], "time_forfeit");
    assert!(end["detail"].as_str().unwrap().contains("局时超时"));
    assert_eq!(record_paths(end).len(), 3);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn three_engines_play_exactly_total_games_with_pairwise_schedule() {
    let dir = temp_case("three");
    let config = base_config(
        &dir,
        vec![
            mock_engine("a", "甲", &["--style", "first", "--delay-ms", "1"]),
            mock_engine("b", "乙", &["--style", "last", "--delay-ms", "1"]),
            mock_engine("c", "丙", &["--style", "random", "--delay-ms", "1"]),
        ],
        &["a", "b", "c"],
        json!({"total_games": 3, "max_plies": 4, "rule": "asian", "record_draws": true}),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "stderr: {stderr}");
    let starts = of_type(&events, "game_start");
    assert_eq!(starts.len(), 3, "三盘必须恰好三盘");
    let pairs: Vec<(&str, &str)> = starts
        .iter()
        .map(|g| {
            (
                g["red"]["id"].as_str().unwrap(),
                g["black"]["id"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(pairs, [("a", "b"), ("a", "c"), ("b", "c")]);
    let ends = of_type(&events, "game_end");
    assert_eq!(ends.len(), 3);
    for end in &ends {
        assert_eq!(end["result"], "draw");
        let paths = record_paths(end);
        assert_eq!(paths.len(), 3);
        assert!(paths
            .iter()
            .all(|p| p.parent() == Some(dir.join("records/draw").as_path())));
    }
    let summary = of_type(&events, "match_end")[0];
    assert_eq!(summary["finished_games"], 3);
    assert_eq!(summary["draws"], 3);
    assert_eq!(summary["records"].as_array().unwrap().len(), 9);
    let board = summary["scoreboard"].as_array().unwrap();
    assert_eq!(board.len(), 3);
    for row in board {
        // 三引擎单循环：每个引擎分别与另外两个引擎各下一盘。
        assert_eq!(row["games"], 2);
        assert_eq!(row["draws"], 2);
        assert_eq!(row["points"], 1.0);
    }
    assert_eq!(files_under(&dir.join("records/draw")).len(), 9);
    assert!(files_under(&dir.join("records/red_win")).is_empty());
    assert!(files_under(&dir.join("records/black_win")).is_empty());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn probe_command_returns_structured_uci_options() {
    let output = Command::new(cli_exe())
        .args(["probe", "--path", cli_exe(), "--arg", "mock-uci", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let info: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(info["name"], "EnginePKMock 0.1");
    let options = info["options"].as_array().unwrap();
    assert!(options
        .iter()
        .any(|o| o["name"] == "Threads" && o["max"] == 256));
    assert!(options
        .iter()
        .any(|o| o["name"] == "Style" && o["type"] == "combo"));
    assert!(options
        .iter()
        .any(|o| o["name"] == "Reset Counter" && o["type"] == "button"));
}

fn next_matching(
    rx: &Receiver<Value>,
    deadline: Instant,
    predicate: impl Fn(&Value) -> bool,
) -> Option<Value> {
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return None;
        }
        match rx.recv_timeout(remaining) {
            Ok(event) if predicate(&event) => return Some(event),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
}

fn wait_child(mut child: std::process::Child, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn write_control_config(dir: &Path, config: &Value) -> PathBuf {
    let path = dir.join("config.json");
    fs::write(&path, serde_json::to_string_pretty(config).unwrap()).unwrap();
    path
}

fn spawn_controlled(
    config_path: &Path,
) -> (
    std::process::Child,
    std::process::ChildStdin,
    Receiver<Value>,
) {
    let mut child = Command::new(cli_exe())
        .arg("--config")
        .arg(config_path)
        .args(["run", "--events", "jsonl"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel::<Value>();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if let Ok(event) = serde_json::from_str::<Value>(&line) {
                if tx.send(event).is_err() {
                    break;
                }
            }
        }
    });
    (child, stdin, rx)
}

#[test]
fn stdin_pause_stops_pondering_until_resume_and_stop_aborts_cleanly() {
    let dir = temp_case("controls");
    let config = base_config(
        &dir,
        vec![
            mock_engine(
                "red",
                "长将红方",
                &[
                    "--style",
                    "first",
                    "--script",
                    CHECK_RED_SCRIPT,
                    "--delay-ms",
                    "120",
                ],
            ),
            mock_engine(
                "black",
                "应将黑方",
                &[
                    "--style",
                    "first",
                    "--script",
                    CHECK_BLACK_SCRIPT,
                    "--delay-ms",
                    "120",
                ],
            ),
        ],
        &["red", "black"],
        json!({"initial_fen": CHECK_LOOP_FEN, "ponder": true, "total_games": 1}),
    );
    let config_path = write_control_config(&dir, &config);
    let (child, mut stdin, rx) = spawn_controlled(&config_path);

    // 让至少一着发生（此时另一方在后台思考），然后暂停。
    assert!(
        next_matching(&rx, Instant::now() + Duration::from_secs(6), |e| {
            e["type"] == "move_played"
        })
        .is_some(),
        "第一着应在超时前出现"
    );
    stdin.write_all(b"pause\n").unwrap();
    stdin.flush().unwrap();
    let paused = next_matching(&rx, Instant::now() + Duration::from_secs(4), |e| {
        e["type"] == "status" && e["state"] == "paused"
    });
    assert!(paused.is_some(), "应进入 paused 状态");

    // 暂停稳定后至少 650ms：不能再有思考流或着法（后台思考必须已停止）。
    let quiet_until = Instant::now() + Duration::from_millis(650);
    loop {
        let remaining = quiet_until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match rx.recv_timeout(remaining) {
            Ok(event) => {
                let kind = event["type"].as_str().unwrap_or("");
                assert!(
                    kind != "thinking" && kind != "move_played",
                    "暂停期间不应继续产生 {kind} 事件：{event}"
                );
            }
            Err(_) => break,
        }
    }

    stdin.write_all(b"resume\n").unwrap();
    stdin.flush().unwrap();
    let end = next_matching(&rx, Instant::now() + Duration::from_secs(12), |e| {
        e["type"] == "match_end"
    });
    let end = end.expect("恢复后应在超时前结束");
    assert_eq!(end["aborted"], false);
    assert_eq!(end["finished_games"], 1);
    assert_eq!(end["decided"], 1);
    assert_eq!(end["records"].as_array().unwrap().len(), 3);
    drop(stdin);
    assert!(wait_child(child, Duration::from_secs(3)));
    assert_eq!(files_under(&dir.join("records/black_win")).len(), 3);
    let _ = fs::remove_dir_all(&dir);

    // 再跑一次：暂停后直接 Stop，进程应及时退出，当前盘不记录。
    let dir = temp_case("stop");
    let mut config = config;
    config["output_dir"] = json!(dir.join("records").to_string_lossy());
    let config_path = write_control_config(&dir, &config);
    let (child, mut stdin, rx) = spawn_controlled(&config_path);
    assert!(
        next_matching(&rx, Instant::now() + Duration::from_secs(6), |e| {
            e["type"] == "status" && e["state"] == "running"
        })
        .is_some()
    );
    stdin.write_all(b"pause\n").unwrap();
    stdin.flush().unwrap();
    assert!(
        next_matching(&rx, Instant::now() + Duration::from_secs(4), |e| {
            e["type"] == "status" && e["state"] == "paused"
        })
        .is_some()
    );
    stdin.write_all(b"stop\n").unwrap();
    stdin.flush().unwrap();
    let end = next_matching(&rx, Instant::now() + Duration::from_secs(5), |e| {
        e["type"] == "match_end"
    })
    .expect("停止后应发出 match_end");
    assert_eq!(end["aborted"], true);
    assert_eq!(end["finished_games"], 0);
    assert!(end["records"].as_array().unwrap().is_empty());
    drop(stdin);
    assert!(
        wait_child(child, Duration::from_secs(3)),
        "停止后 CLI 应及时退出"
    );
    // 未完成的对局不应产生棋谱；但引擎原始日志（records/logs）是允许的。
    assert!(files_under(&dir.join("records"))
        .iter()
        .all(|path| !matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("pgn" | "json" | "txt")
        )));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn early_ponder_bestmove_is_kept_for_the_next_turn() {
    // Pikafish 2026 在必杀/已判负局面会在 `go ponder` 后立即返回 bestmove。
    // 这个 bestmove 必须在对手行棋期间暂存，预测命中时直接采用，不能当成
    // “非行棋方 bestmove”丢掉，否则之后会等不到第二条而超时。
    let dir = temp_case("early-ponder");
    let config = base_config(
        &dir,
        vec![
            mock_engine(
                "red",
                "提前返回红",
                &[
                    "--style",
                    "first",
                    "--delay-ms",
                    "20",
                    "--early-ponder-at",
                    "1",
                ],
            ),
            mock_engine(
                "black",
                "提前返回黑",
                &[
                    "--style",
                    "first",
                    "--delay-ms",
                    "20",
                    "--early-ponder-at",
                    "1",
                ],
            ),
        ],
        &["red", "black"],
        json!({
            "total_games": 1,
            "ponder": true,
            "max_plies": 30,
            "move_time_sec": 1,
            "game_time_sec": 30
        }),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "early ponder match failed: {stderr}");
    let end = of_type(&events, "match_end");
    assert_eq!(end.len(), 1);
    assert_eq!(end[0]["aborted"], false);
    assert_eq!(end[0]["finished_games"], 1);
    assert!(
        events.iter().all(|event| event["type"] != "error"),
        "应直接采用提前返回的 bestmove，不产生超时：{events:?}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn force_change_move_rejects_perpetual_check_move_and_continues() {
    let dir = temp_case("force-change");
    let config = base_config(
        &dir,
        vec![
            mock_engine(
                "red",
                "长将红方",
                &[
                    "--style",
                    "first",
                    "--script",
                    CHECK_RED_SCRIPT,
                    "--delay-ms",
                    "1",
                ],
            ),
            mock_engine(
                "black",
                "应将黑方",
                &[
                    "--style",
                    "first",
                    "--script",
                    CHECK_BLACK_SCRIPT,
                    "--delay-ms",
                    "1",
                ],
            ),
        ],
        &["red", "black"],
        json!({
            "initial_fen": CHECK_LOOP_FEN,
            "force_change_move": true,
            "max_plies": 20
        }),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "stderr: {stderr}");
    let moves = of_type(&events, "move_played");
    assert!(
        moves.len() > 8,
        "长将违例着法被拒绝后应继续对局，实际只走了 {} 步",
        moves.len()
    );
    assert!(
        events.iter().any(|event| {
            event["type"] == "log" && event["message"].as_str().unwrap_or("").contains("强行变招")
        }),
        "应有“若犯规则强行变招”的日志提示"
    );
    let end = of_type(&events, "game_end")[0];
    assert_ne!(
        end["reason"], "perpetual_check",
        "启用强行变招后不应直接按长将判负"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn force_change_move_rejects_the_movers_long_chase_and_retries() {
    // 联赛第 16 盘的实际循环：红方长捉（红车捉黑象、红象捉黑车），
    // 第 8 步由红方走成第三次重复——犯例方就是刚走子的一方。
    let dir = temp_case("force-change-chase");
    let config = base_config(
        &dir,
        vec![
            mock_engine(
                "red",
                "长捉红方",
                &[
                    "--style",
                    "first",
                    "--script",
                    "d0e0,e0d0,d0e0,e0d0",
                    "--delay-ms",
                    "1",
                ],
            ),
            mock_engine(
                "black",
                "循环黑方",
                &[
                    "--style",
                    "first",
                    "--script",
                    "c4d4,d4c4,c4d4,d4c4",
                    "--delay-ms",
                    "1",
                ],
            ),
        ],
        &["red", "black"],
        json!({
            "initial_fen": "R1b1kab2/4a4/9/9/6p1C/2r1P4/P3c4/4B4/4A4/3K1AB2 b - - 4 30",
            "force_change_move": true,
            "max_plies": 20
        }),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "stderr: {stderr}");
    let moves = of_type(&events, "move_played");
    assert!(
        moves.len() > 8,
        "长捉违例着法被拒绝后应继续对局，实际只走了 {} 步",
        moves.len()
    );
    assert!(
        events.iter().any(|event| {
            event["type"] == "log" && event["message"].as_str().unwrap_or("").contains("强行变招")
        }),
        "应有“若犯规则强行变招”的日志提示"
    );
    let end = of_type(&events, "game_end")[0];
    assert_ne!(
        end["reason"], "perpetual_chase",
        "启用强行变招后不应直接按长捉判负"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn parallel_rolling_starts_next_game_when_one_finishes() {
    // 滚动并行：3 引擎单循环（第 1 盘 B-C 慢、第 2 盘 A-C 快、第 3 盘 A-B），
    // 并行 2 时第 2 盘先结束，应立即补上第 3 盘，而不是等第 1 盘（慢）也结束。
    let dir = temp_case("parallel-rolling");
    let engines = vec![
        mock_engine("a", "快甲", &["--script", "d8e8", "--delay-ms", "1"]),
        mock_engine("b", "慢乙", &["--script", "d8e8", "--delay-ms", "150"]),
        mock_engine("c", "快丙", &["--script", "d8e8", "--delay-ms", "1"]),
    ];
    let config = base_config(
        &dir,
        engines,
        &["a", "b", "c"],
        json!({
            "initial_fen": MATE_IN_ONE_FEN,
            "total_games": 3,
            "move_time_sec": 10,
            "record_formats": ["json"],
            "parallel_games": 2,
            "league": {"enabled": true, "name": "滚动测试", "legs": 1}
        }),
    );
    let (ok, events, stderr) = run_case(&dir, &config, &[]);
    assert!(ok, "rolling parallel failed: {stderr}");
    let starts = of_type(&events, "game_start");
    let ends = of_type(&events, "game_end");
    assert_eq!(starts.len(), 3);
    assert_eq!(ends.len(), 3);
    let pos = |kind: &str, game: u64| {
        events
            .iter()
            .position(|event| event["type"] == kind && event["game"] == game)
            .unwrap_or_else(|| panic!("missing {kind} for game {game}"))
    };
    let end2 = pos("game_end", 2);
    let start3 = pos("game_start", 3);
    let end1 = pos("game_end", 1);
    assert!(end2 < start3, "第 2 盘结束后才启动第 3 盘");
    assert!(
        start3 < end1,
        "第 3 盘应在第 1 盘结束前就启动（滚动补位，不等整批结束）"
    );
    let progress: Vec<u64> = of_type(&events, "progress")
        .iter()
        .map(|event| event["finished_games"].as_u64().unwrap())
        .collect();
    assert_eq!(progress, vec![1, 2, 3], "成绩仍按赛程顺序提交");
    let end = of_type(&events, "match_end")[0];
    assert_eq!(end["finished_games"], 3);
    assert_eq!(end["aborted"], false);
    let _ = fs::remove_dir_all(dir);
}
