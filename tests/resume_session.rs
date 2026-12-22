//! 续赛与对局任务存档：CLI `run --resume` 只下剩余盘次并累计成绩；
//! 窗口任务存档可读写、可判断是否可续赛；旧版临时目录里的棋谱可找回。

use enginepk::config::{AppConfig, GameConfig};
use enginepk::events::{GameResult, ResumeMove, ScoreRow};
use enginepk::match_runner::{PartialGameResume, ResumeState};
use enginepk::session::{
    recover_records_from, MatchSession, SessionCurrentGame, SessionGameRow, SessionMove,
    SessionStatus, SESSION_FILE_NAME, SESSION_SCHEMA_VERSION,
};
use enginepk::variant::Color;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT_ID: AtomicU32 = AtomicU32::new(1);

fn temp_case(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "enginepk-resume-{}-{}-{}",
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

/// 两个模拟引擎按脚本走成三次重复和棋（每盘 8 步，很快结束）。
fn shuffle_config(dir: &Path, total_games: u32) -> Value {
    json!({
        "variant": "xiangqi",
        "engines": [
            mock_engine(
                "red",
                "红士",
                &["--style", "first", "--script", "d0e1,e1d0,d0e1,e1d0", "--delay-ms", "1"]
            ),
            mock_engine(
                "black",
                "黑士",
                &["--style", "first", "--script", "d9e8,e8d9,d9e8,e8d9", "--delay-ms", "1"]
            )
        ],
        "selected": ["red", "black"],
        "game": {
            "total_games": total_games,
            "rule": "chinese",
            "swap_colors_each_game": true,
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
            },
            "initial_fen": "3a1k3/9/9/p8/9/9/P8/9/9/3AK4 w - - 0 1"
        },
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
fn resume_runs_only_remaining_games_and_carries_cumulative_stats() {
    let dir = temp_case("resume-cli");
    let baseline_dir = dir.join("baseline");
    fs::create_dir_all(&baseline_dir).unwrap();
    let config = shuffle_config(&baseline_dir, 4);
    let (ok, baseline, stderr) = run_case(&baseline_dir, &config, &[]);
    assert!(ok, "stderr: {stderr}");
    let baseline_starts = of_type(&baseline, "game_start");
    assert_eq!(baseline_starts.len(), 4, "基准：完整下完 4 盘");
    let baseline_ends = of_type(&baseline, "game_end");
    assert_eq!(baseline_ends.len(), 4);
    let baseline_end = of_type(&baseline, "match_end")[0].clone();
    assert_eq!(baseline_end["finished_games"], 4);

    // 用基准跑的第 1 盘事件构造“上次已完成 1 盘”的续赛状态。
    let progress = of_type(&baseline, "progress");
    let scoreboard: Vec<ScoreRow> =
        serde_json::from_value(progress[0]["scoreboard"].clone()).unwrap();
    let first_records: Vec<String> = baseline_ends[0]["record_paths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_string())
        .collect();
    assert_eq!(first_records.len(), 3);
    let resume = ResumeState {
        finished_games: 1,
        decided: progress[0]["decided"].as_u64().unwrap() as u32,
        draws: progress[0]["draws"].as_u64().unwrap() as u32,
        red_wins: progress[0]["red_wins"].as_u64().unwrap() as u32,
        black_wins: progress[0]["black_wins"].as_u64().unwrap() as u32,
        records: first_records.clone(),
        scoreboard: scoreboard.clone(),
        elapsed_ms: 4321,
        results: Vec::new(),
        partial_games: Vec::new(),
    };
    resume.validate(4).unwrap();

    let resumed_dir = dir.join("resumed");
    fs::create_dir_all(&resumed_dir).unwrap();
    let config2 = shuffle_config(&resumed_dir, 4);
    let resume_file = dir.join("resume.json");
    fs::write(&resume_file, serde_json::to_string_pretty(&resume).unwrap()).unwrap();
    let (ok, events, stderr) = run_case(
        &resumed_dir,
        &config2,
        &["--resume", resume_file.to_str().unwrap()],
    );
    assert!(ok, "stderr: {stderr}");

    let starts = of_type(&events, "game_start");
    assert_eq!(starts.len(), 3, "已完成第 1 盘：续赛只下第 2~4 盘");
    let numbers: Vec<u64> = starts
        .iter()
        .map(|event| event["game"].as_u64().unwrap())
        .collect();
    assert_eq!(numbers, vec![2, 3, 4], "盘号接着上次继续");
    // 每局交换红黑方的编排与完整跑的第 2~4 盘完全一致。
    for (resumed, baseline) in starts.iter().zip(baseline_starts.iter().skip(1)) {
        assert_eq!(resumed["red"]["id"], baseline["red"]["id"]);
        assert_eq!(resumed["black"]["id"], baseline["black"]["id"]);
        assert_eq!(resumed["round"], baseline["round"]);
    }

    let progresses = of_type(&events, "progress");
    let finished: Vec<u64> = progresses
        .iter()
        .map(|event| event["finished_games"].as_u64().unwrap())
        .collect();
    assert_eq!(finished, vec![2, 3, 4], "Progress 是累计值");
    assert_eq!(of_type(&events, "game_end").len(), 3);

    let end = of_type(&events, "match_end")[0];
    assert_eq!(end["finished_games"], 4);
    assert_eq!(end["aborted"], false);
    assert_eq!(end["decided"], baseline_end["decided"]);
    assert_eq!(end["draws"], baseline_end["draws"]);
    assert_eq!(end["red_wins"], baseline_end["red_wins"]);
    assert_eq!(end["black_wins"], baseline_end["black_wins"]);
    assert!(
        end["elapsed_ms"].as_u64().unwrap() >= 4321,
        "总用时接上续赛基数"
    );

    let final_scores: Vec<ScoreRow> = serde_json::from_value(end["scoreboard"].clone()).unwrap();
    let baseline_scores: Vec<ScoreRow> =
        serde_json::from_value(baseline_end["scoreboard"].clone()).unwrap();
    assert_eq!(final_scores.len(), baseline_scores.len());
    for (a, b) in final_scores.iter().zip(baseline_scores.iter()) {
        assert_eq!(a.engine_id, b.engine_id);
        assert_eq!(a.games, b.games);
        assert_eq!(a.wins, b.wins);
        assert_eq!(a.losses, b.losses);
        assert_eq!(a.draws, b.draws);
        assert_eq!(a.red_games, b.red_games);
        assert_eq!(a.black_games, b.black_games);
        assert!((a.points - b.points).abs() < 1e-9);
    }
    let records: Vec<String> = end["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_string())
        .collect();
    assert_eq!(records.len(), 12, "上次 3 份 + 新下 3 盘 × 3 种格式");
    assert_eq!(&records[..first_records.len()], &first_records[..]);
    for record in &records[first_records.len()..] {
        assert!(Path::new(record).is_file(), "新棋谱应已写出：{record}");
        assert!(
            record.starts_with(resumed_dir.to_string_lossy().as_ref()),
            "新棋谱应写入续赛任务自己的目录：{record}"
        );
    }
    let logs_dir = resumed_dir.join("records").join("logs");
    let record_files = files_under(&resumed_dir.join("records"))
        .into_iter()
        .filter(|path| !path.starts_with(&logs_dir))
        .count();
    assert_eq!(
        record_files, 9,
        "只新写出剩余 3 盘 × 3 种格式（引擎日志另存于 records/logs）"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn resume_rejects_inconsistent_or_completed_state() {
    let dir = temp_case("resume-invalid");
    let config = shuffle_config(&dir, 2);
    let resume_file = dir.join("resume.json");

    // 已完成全部盘次：没有可继续的盘次。
    let completed = ResumeState {
        finished_games: 2,
        decided: 2,
        draws: 0,
        red_wins: 1,
        black_wins: 1,
        ..Default::default()
    };
    assert!(completed.validate(2).is_ok());
    fs::write(&resume_file, serde_json::to_string(&completed).unwrap()).unwrap();
    let (ok, _events, stderr) =
        run_case(&dir, &config, &["--resume", resume_file.to_str().unwrap()]);
    assert!(!ok, "已完成的任务不应被接受为续赛");
    assert!(stderr.contains("没有剩余对局可继续"), "stderr: {stderr}");

    // 计数自相矛盾：拒绝。
    let bad = ResumeState {
        finished_games: 1,
        decided: 0,
        draws: 0,
        ..Default::default()
    };
    fs::write(&resume_file, serde_json::to_string(&bad).unwrap()).unwrap();
    let (ok, _events, stderr) =
        run_case(&dir, &config, &["--resume", resume_file.to_str().unwrap()]);
    assert!(!ok);
    assert!(stderr.contains("续赛状态不一致"), "stderr: {stderr}");

    // finished_games 超过总盘数：拒绝。
    let too_many = ResumeState {
        finished_games: 3,
        decided: 3,
        draws: 0,
        red_wins: 3,
        black_wins: 0,
        ..Default::default()
    };
    fs::write(&resume_file, serde_json::to_string(&too_many).unwrap()).unwrap();
    let (ok, _events, stderr) =
        run_case(&dir, &config, &["--resume", resume_file.to_str().unwrap()]);
    assert!(!ok);
    assert!(
        stderr.contains("续赛状态不一致") || stderr.contains("已完成"),
        "stderr: {stderr}"
    );

    // 文件不是合法 JSON：给出明确错误而不是 panic。
    fs::write(&resume_file, "{ not json").unwrap();
    let (ok, _events, stderr) =
        run_case(&dir, &config, &["--resume", resume_file.to_str().unwrap()]);
    assert!(!ok);
    assert!(stderr.contains("续赛状态 JSON 无效"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn match_session_roundtrips_and_reports_resumability() {
    let dir = temp_case("session-io");
    let path = dir.join(SESSION_FILE_NAME);
    assert!(
        MatchSession::load(&path).unwrap().is_none(),
        "文件不存在时没有存档"
    );

    let mut session = MatchSession {
        version: SESSION_SCHEMA_VERSION,
        status: SessionStatus::Active,
        total_games: 4,
        finished_games: 1,
        decided: 1,
        draws: 0,
        red_wins: 1,
        black_wins: 0,
        elapsed_ms: 12345,
        records: vec!["a.pgn".into()],
        ..Default::default()
    };
    session.scoreboard.push(ScoreRow {
        engine_id: "red".into(),
        name: "红士".into(),
        games: 1,
        wins: 1,
        losses: 0,
        draws: 0,
        points: 1.0,
        red_games: 1,
        black_games: 0,
    });
    session.history.push(SessionGameRow {
        game: 1,
        red: "红士".into(),
        black: "黑士".into(),
        result: GameResult::RedWin,
        reason_label: "超时判负".into(),
        detail: "黑方超时".into(),
        plies: 39,
        record_paths: vec!["a.pgn".into(), "a.txt".into(), "a.json".into()],
        record_dir: Some("records/red_win".into()),
    });
    session.current_game = Some(SessionCurrentGame {
        game: 2,
        round: 1,
        total_games: 4,
        red: None,
        black: None,
        initial_fen: "rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C5C1/9/RNBAKABNR w - - 0 1".into(),
        moves: vec![SessionMove {
            ply: 1,
            side: Color::Red,
            uci: "b2e2".into(),
            notation: "炮八平五".into(),
            check: false,
        }],
        clocks_ms: [29_000, 30_000],
        board_fen: "rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C2C4/9/RNBAKABNR b - - 1 1".into(),
        evaluations: Vec::new(),
        ended: false,
    });
    session.save(&path).unwrap();
    assert!(path.is_file());
    assert!(
        !dir.join("match_session.json.tmp").exists(),
        "临时文件应已替换"
    );

    let loaded = MatchSession::load(&path).unwrap().unwrap();
    assert_eq!(loaded.status, SessionStatus::Active);
    assert!(loaded.can_resume());
    assert_eq!(loaded.remaining_games(), 3);
    assert_eq!(loaded.next_game_number(), 2);
    assert_eq!(loaded.finished_games, 1);
    assert_eq!(loaded.elapsed_ms, 12345);
    assert_eq!(loaded.history, session.history);
    assert_eq!(loaded.scoreboard, session.scoreboard);
    assert_eq!(loaded.current_game, session.current_game);
    let state = loaded.resume_state();
    assert_eq!(state.finished_games, 1);
    assert_eq!(state.decided, 1);
    assert_eq!(state.red_wins, 1);
    assert_eq!(state.records, vec!["a.pgn".to_string()]);
    assert_eq!(state.scoreboard, session.scoreboard);
    assert_eq!(state.elapsed_ms, 12345);

    // 完成 / 放弃的状态不可再续赛，但存档仍能读出用于显示。
    let mut done = loaded.clone();
    done.status = SessionStatus::Completed;
    assert!(!done.can_resume());
    done.save(&path).unwrap();
    let loaded_done = MatchSession::load(&path).unwrap().unwrap();
    assert_eq!(loaded_done.status, SessionStatus::Completed);
    assert!(!loaded_done.can_resume());
    assert_eq!(loaded_done.history.len(), 1);

    let mut abandoned = loaded.clone();
    abandoned.status = SessionStatus::Abandoned;
    abandoned.save(&path).unwrap();
    let loaded_abandoned = MatchSession::load(&path).unwrap().unwrap();
    assert_eq!(loaded_abandoned.status, SessionStatus::Abandoned);
    assert!(!loaded_abandoned.can_resume());

    // 损坏的存档返回错误而不是 panic；空白文件视为没有存档。
    fs::write(&path, "{ not json").unwrap();
    assert!(MatchSession::load(&path).is_err());
    fs::write(&path, "  \n").unwrap();
    assert!(MatchSession::load(&path).unwrap().is_none());

    MatchSession::delete(&path).unwrap();
    assert!(!path.exists());
    MatchSession::delete(&path).unwrap(); // 已不存在也不报错
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn old_temp_records_are_recovered_into_configured_record_folders() {
    let dir = temp_case("legacy-recover");
    let legacy = dir.join("legacy-temp").join("records");
    fs::create_dir_all(legacy.join("red_win")).unwrap();
    fs::create_dir_all(legacy.join("draw")).unwrap();
    fs::write(legacy.join("red_win").join("old.pgn"), "pgn").unwrap();
    fs::write(legacy.join("red_win").join("old.txt"), "txt").unwrap();
    fs::write(legacy.join("draw").join("draw.json"), "{}").unwrap();
    fs::write(legacy.join("red_win").join("ignore.bin"), "bin").unwrap();

    let base = dir.join("install");
    fs::create_dir_all(&base).unwrap();
    let game = GameConfig::default(); // records/red_win · records/black_win · records/draw

    // 目标已存在同名文件时不覆盖。
    fs::create_dir_all(base.join("records").join("red_win")).unwrap();
    fs::write(
        base.join("records").join("red_win").join("old.pgn"),
        "newer",
    )
    .unwrap();

    let copied = recover_records_from(&legacy, &base, &game);
    assert_eq!(
        copied, 2,
        "应复制 old.txt 与 draw.json；不覆盖已存在的 old.pgn，也忽略非棋谱文件"
    );
    assert_eq!(
        fs::read_to_string(base.join("records").join("red_win").join("old.pgn")).unwrap(),
        "newer"
    );
    assert_eq!(
        fs::read_to_string(base.join("records").join("red_win").join("old.txt")).unwrap(),
        "txt"
    );
    assert_eq!(
        fs::read_to_string(base.join("records").join("draw").join("draw.json")).unwrap(),
        "{}"
    );
    assert!(!base
        .join("records")
        .join("red_win")
        .join("ignore.bin")
        .exists());
    // 再次运行不会重复复制（目标已存在），也不会报错。
    assert_eq!(recover_records_from(&legacy, &base, &game), 0);
    // 旧版临时目录不存在时直接返回 0。
    assert_eq!(recover_records_from(&dir.join("nope"), &base, &game), 0);

    // 绝对路径的棋谱目录同样适用。
    let abs_target = dir.join("absolute-draw");
    let mut abs_game = GameConfig::default();
    abs_game.record_dirs.red_win = dir.join("abs-red").to_string_lossy().into_owned();
    abs_game.record_dirs.black_win = dir.join("abs-black").to_string_lossy().into_owned();
    abs_game.record_dirs.draw = abs_target.to_string_lossy().into_owned();
    assert_eq!(recover_records_from(&legacy, &base, &abs_game), 3);
    assert!(dir.join("abs-red").join("old.txt").is_file());
    assert!(abs_target.join("draw.json").is_file());

    let _ = fs::remove_dir_all(dir);
}

#[test]
fn app_config_is_not_confused_with_session_config() {
    // 存档里的配置快照是 AppConfig（含绝对棋谱目录）；确认能正常序列化再读取。
    let mut config = AppConfig::default();
    config.game.total_games = 3;
    let session = MatchSession {
        config: config.clone(),
        total_games: 3,
        ..Default::default()
    };
    let text = serde_json::to_string(&session).unwrap();
    let back: MatchSession = serde_json::from_str(&text).unwrap();
    assert_eq!(back.config.game.total_games, 3);
    assert_eq!(back.version, SESSION_SCHEMA_VERSION);
    // 旧存档缺字段时按默认值补齐（serde default）。
    let minimal: MatchSession = serde_json::from_value(
        json!({"total_games": 2, "finished_games": 1, "decided": 1, "red_wins": 1}),
    )
    .unwrap();
    assert_eq!(minimal.version, SESSION_SCHEMA_VERSION);
    assert_eq!(minimal.status, SessionStatus::Active);
    assert!(minimal.can_resume());
}

#[test]
fn session_resume_state_carries_partial_games_and_legacy_current_game() {
    let initial_fen = "rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C5C1/9/RNBAKABNR w - - 0 1";
    let partial = |game: u32| SessionCurrentGame {
        game,
        round: 1,
        total_games: 4,
        red: None,
        black: None,
        initial_fen: initial_fen.into(),
        moves: vec![SessionMove {
            ply: 1,
            side: Color::Red,
            uci: "b2e2".into(),
            notation: "炮八平五".into(),
            check: false,
        }],
        clocks_ms: [12_000, 13_000],
        board_fen: "rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C2C4/9/RNBAKABNR b - - 1 1".into(),
        evaluations: Vec::new(),
        ended: false,
    };
    let mut session = MatchSession {
        total_games: 4,
        current_game: Some(partial(2)),
        partial_games: vec![partial(1), partial(2)],
        ..Default::default()
    };
    let state = session.resume_state();
    assert_eq!(
        state
            .partial_games
            .iter()
            .map(|game| game.game)
            .collect::<Vec<_>>(),
        vec![1, 2],
        "并行批次的所有未完成盘都要随续赛状态保存，且当前盘不重复"
    );
    assert_eq!(state.partial_games[0].moves[0].uci, "b2e2");
    assert_eq!(state.partial_games[0].clocks_ms, [12_000, 13_000]);

    // 旧版 session 只有 current_game：仍能从它构造未完成棋谱续下。
    session.partial_games.clear();
    let legacy = session.resume_state();
    assert_eq!(legacy.partial_games.len(), 1);
    assert_eq!(legacy.partial_games[0].game, 2);
    assert_eq!(legacy.partial_games[0].initial_fen, initial_fen);
    // 若这盘已经结束，则不再当成未完成棋谱。
    session.current_game.as_mut().unwrap().ended = true;
    assert!(session.resume_state().partial_games.is_empty());
}

#[test]
fn parallel_partial_games_resume_from_current_position_and_clocks() {
    let dir = temp_case("resume-partial-parallel");
    let baseline_dir = dir.join("baseline");
    fs::create_dir_all(&baseline_dir).unwrap();
    let mut config = shuffle_config(&baseline_dir, 3);
    config["game"]["parallel_games"] = json!(3);
    let (ok, baseline, stderr) = run_case(&baseline_dir, &config, &[]);
    assert!(ok, "baseline failed: {stderr}");
    let baseline_starts = of_type(&baseline, "game_start");
    let baseline_ends = of_type(&baseline, "game_end");
    assert_eq!(baseline_starts.len(), 3);
    assert_eq!(baseline_ends.len(), 3);

    let mut partial_games = Vec::new();
    for game in 1..=3u64 {
        let moves: Vec<&Value> = baseline
            .iter()
            .filter(|event| event["type"] == "move_played" && event["game"] == game)
            .collect();
        assert!(moves.len() >= 3, "第 {game} 盘基准至少应走出 3 步");
        let start = baseline_starts
            .iter()
            .find(|event| event["game"] == game)
            .unwrap();
        let resume_moves: Vec<ResumeMove> = moves
            .iter()
            .take(2)
            .map(|event| ResumeMove {
                ply: event["ply"].as_u64().unwrap() as u32,
                side: serde_json::from_value(event["side"].clone()).unwrap(),
                uci: event["uci"].as_str().unwrap().to_string(),
                notation: event["notation"].as_str().unwrap().to_string(),
                check: event["check"].as_bool().unwrap(),
            })
            .collect();
        partial_games.push(PartialGameResume {
            game: game as u32,
            initial_fen: start["initial_fen"].as_str().unwrap().to_string(),
            moves: resume_moves,
            clocks_ms: [15_000, 16_000],
            evaluations: Vec::new(),
        });
    }
    let resume = ResumeState {
        finished_games: 0,
        partial_games,
        ..Default::default()
    };
    resume.validate(3).unwrap();

    let resumed_dir = dir.join("resumed");
    fs::create_dir_all(&resumed_dir).unwrap();
    let mut config2 = shuffle_config(&resumed_dir, 3);
    config2["game"]["parallel_games"] = json!(3);
    let resume_file = dir.join("partial-resume.json");
    fs::write(&resume_file, serde_json::to_string_pretty(&resume).unwrap()).unwrap();
    let (ok, events, stderr) = run_case(
        &resumed_dir,
        &config2,
        &["--resume", resume_file.to_str().unwrap()],
    );
    assert!(ok, "partial resume failed: {stderr}");
    let starts = of_type(&events, "game_start");
    assert_eq!(starts.len(), 3);
    for start in &starts {
        let game = start["game"].as_u64().unwrap();
        assert_eq!(
            start["resume_moves"].as_array().unwrap().len(),
            2,
            "第 {game} 盘应带着已保存的两步续下"
        );
        let original = baseline_starts
            .iter()
            .find(|event| event["game"] == game)
            .unwrap();
        assert_eq!(start["initial_fen"], original["initial_fen"]);
    }
    for game in 1..=3u64 {
        let resumed_move = events
            .iter()
            .find(|event| {
                event["type"] == "move_played" && event["game"] == game && event["ply"] == 3
            })
            .unwrap();
        assert_eq!(
            resumed_move["ply"], 3,
            "续赛第 {game} 盘应从第 3 步接着下，而不是从头重下"
        );
        assert!(
            !events.iter().any(|event| {
                event["type"] == "move_played"
                    && event["game"] == game
                    && (event["ply"] == 1 || event["ply"] == 2)
            }),
            "续赛第 {game} 盘不应重放已保存的前两步"
        );
        let first_turn = events
            .iter()
            .find(|event| event["type"] == "turn_start" && event["game"] == game)
            .unwrap();
        let side: Color = serde_json::from_value(first_turn["side"].clone()).unwrap();
        let expected = if side == Color::Red { 15_000 } else { 16_000 };
        assert_eq!(
            first_turn["remaining_ms"], expected,
            "续赛第 {game} 盘应恢复保存的剩余时间"
        );
    }
    let end = of_type(&events, "match_end")[0];
    assert_eq!(end["finished_games"], 3);
    assert_eq!(end["aborted"], false);
}
