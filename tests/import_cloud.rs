use enginepk::cloud::{parse_cloud_response, CloudStatus};
use enginepk::import::import_file;
use enginepk::variant::xiangqi::{Xiangqi, XiangqiPosition, INITIAL_FEN};
use enginepk::variant::{GameView, RecordFormat, RecordMeta, Variant};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT_ID: AtomicU32 = AtomicU32::new(1);
const MATE_FEN: &str = "4k4/1N1R1R3/9/9/9/9/4P4/9/9/4K4 w - - 0 1";
const CHECK_LOOP_FEN: &str = "4k4/R8/9/9/9/9/9/9/9/5K3 w - - 0 1";

fn temp_file(extension: &str, content: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "enginepk-import-{}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("sample.{extension}"));
    fs::write(&path, content).unwrap();
    path
}

#[test]
fn fen_list_imports_single_and_multiple_positions() {
    let path = temp_file("fen", &format!("# comment\n{MATE_FEN}\n\n{INITIAL_FEN}\n"));
    let items = import_file(&path).unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(
        items[0].final_fen,
        XiangqiPosition::from_fen(MATE_FEN).unwrap().to_fen()
    );
    assert_eq!(items[1].start_fen, INITIAL_FEN);
    assert_eq!(items[1].moves.len(), 0);
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn pgn_imports_multiple_games_and_applies_iccs_moves() {
    let pgn = format!(
        "[Game \"Chinese Chess\"]\n[Event \"一步杀\"]\n[InitialFEN \"{MATE_FEN}\"]\n[Result \"1-0\"]\n\n1. d8e8 {{车六平五}} 1-0\n\n[Game \"Chinese Chess\"]\n[Event \"长将循环\"]\n[InitialFEN \"{CHECK_LOOP_FEN}\"]\n[Result \"0-1\"]\n\n1. a8a9 e9e8 2. a9a8 e8e9 3. a8a9 e9e8 4. a9a8 e8e9 0-1\n"
    );
    let path = temp_file("pgn", &pgn);
    let items = import_file(&path).unwrap();
    assert_eq!(items.len(), 2, "一个 PGN 文件可含多局");
    assert_eq!(items[0].moves, ["d8e8"]);
    assert_eq!(items[0].result.as_deref(), Some("1-0"));
    let expected = {
        let xq = Xiangqi;
        let mut board = xq.parse_fen(MATE_FEN).unwrap();
        let mv = xq.parse_move(&board, "d8e8").unwrap();
        board = xq.apply_move(&board, &mv).unwrap().position;
        board.to_fen()
    };
    assert_eq!(items[0].final_fen, expected);
    assert_eq!(items[1].moves.len(), 8);
    assert_eq!(items[1].result.as_deref(), Some("0-1"));
    assert!(items[1].final_fen.starts_with("4k4/R8"));
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn json_and_txt_exports_roundtrip_through_importer() {
    let xq = Xiangqi;
    let initial = xq.parse_fen(MATE_FEN).unwrap();
    let mv = xq.parse_move(&initial, "d8e8").unwrap();
    let applied = xq.apply_move(&initial, &mv).unwrap();
    let positions = vec![initial.clone(), applied.position.clone()];
    let moves = vec![mv];
    let meta = RecordMeta {
        event: "机斗引擎对战".into(),
        site: "本地".into(),
        date: "2026.12.20".into(),
        round: 1,
        game_number: 1,
        red: "红".into(),
        black: "黑".into(),
        result: "1-0".into(),
        termination: "将死".into(),
        termination_code: "checkmate".into(),
        detail: "红方将死黑方".into(),
        rule: "中规（简化）".into(),
        initial_fen: initial.to_fen(),
        time_control: "10s+0s".into(),
        red_time_ms: 9000,
        black_time_ms: 10000,
        event_software: "机斗 test".into(),
        evaluations: Vec::new(),
    };
    let view = || GameView {
        initial: &initial,
        positions: &positions,
        moves: &moves,
    };

    // 机斗 JSON 棋谱（含 iccs 对象与中文记谱）可还原到相同终局。
    let json_text = xq.render_record(RecordFormat::Json, &meta, view());
    let json_value: serde_json::Value = serde_json::from_str(&json_text).unwrap();
    assert_eq!(json_value["moves"][0]["iccs"], "d8e8");
    let path = temp_file("json", &json_text);
    let items = import_file(&path).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].start_fen, initial.to_fen());
    assert_eq!(items[0].final_fen, applied.position.to_fen());
    assert_eq!(items[0].moves, ["d8e8"]);
    assert_eq!(items[0].result.as_deref(), Some("1-0"));
    fs::remove_dir_all(path.parent().unwrap()).unwrap();

    // TXT 中文棋谱包含起始/最终 FEN，可载入初始与终局局面。
    let txt = xq.render_record(RecordFormat::Txt, &meta, view());
    assert!(txt.contains("车六平五"));
    let path = temp_file("txt", &txt);
    let items = import_file(&path).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].start_fen, initial.to_fen());
    assert_eq!(items[0].final_fen, applied.position.to_fen());
    assert_eq!(items[0].result.as_deref(), Some("1-0"));
    fs::remove_dir_all(path.parent().unwrap()).unwrap();

    // JSON 也支持直接的局面数组与 {games:[...]} 包装。
    let list = serde_json::json!({"games": [{"initial_fen": MATE_FEN, "moves": [{"iccs": "d8e8"}], "result": "1-0"}]});
    let path = temp_file("json", &list.to_string());
    let items = import_file(&path).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].final_fen, applied.position.to_fen());
    fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

#[test]
fn cloud_response_is_parsed_into_red_perspective_score_and_chinese_move() {
    let start = INITIAL_FEN;
    let body = r#"{"status":"ok","moves":[{"uci":"b2e2","score":1,"rank":2},{"uci":"h2e2","score":1,"rank":2},{"uci":"b0c2","score":0,"rank":1}]}"#;
    let result = parse_cloud_response("当前棋盘", start, body);
    assert_eq!(result.status, CloudStatus::Found);
    assert_eq!(result.side_to_move, enginepk::variant::Color::Red);
    assert_eq!(result.best_move_uci.as_deref(), Some("b2e2"));
    assert_eq!(result.best_move_chinese.as_deref(), Some("炮八平五"));
    assert_eq!(result.score_side, Some(1));
    assert_eq!(result.score_red, Some(1));
    assert_eq!(result.advantage, 1);
    assert!(result.passes_threshold(1));
    assert!(!result.passes_threshold(2));
    assert_eq!(result.advantage_text(), "+1");

    // 黑方行棋时云库 score 为黑方视角，换算成红方视角需取反。
    let black_start = "rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C5C1/9/RNBAKABNR b - - 0 1";
    let body = r#"{"status":"ok","moves":[{"uci":"b7e7","score":300,"rank":2},{"uci":"h7e7","score":120,"rank":1}]}"#;
    let result = parse_cloud_response("黑先", black_start, body);
    assert_eq!(result.side_to_move, enginepk::variant::Color::Black);
    assert_eq!(result.best_move_chinese.as_deref(), Some("炮2平5"));
    assert_eq!(result.score_side, Some(300));
    assert_eq!(result.score_red, Some(-300));
    assert_eq!(result.advantage, 300);
    assert_eq!(result.advantage_text(), "-300");
    assert!(result.passes_threshold(300));
    assert!(!result.passes_threshold(301));
}

#[test]
fn cloud_unknown_invalid_and_error_responses_are_handled() {
    let unknown = parse_cloud_response("x", INITIAL_FEN, r#"{"status":"unknown"}"#);
    assert_eq!(unknown.status, CloudStatus::Unknown);
    assert!(!unknown.passes_threshold(0));
    let invalid = parse_cloud_response("x", INITIAL_FEN, r#"{"status":"invalid board"}"#);
    assert_eq!(invalid.status, CloudStatus::Invalid);
    let error = parse_cloud_response("x", INITIAL_FEN, "not json");
    assert_eq!(error.status, CloudStatus::Error);
    let local_invalid = parse_cloud_response("x", "bad fen", r#"{"status":"ok"}"#);
    assert_eq!(local_invalid.status, CloudStatus::Invalid);
    let empty = parse_cloud_response("x", INITIAL_FEN, r#"{"status":"ok","moves":[]}"#);
    assert_eq!(empty.status, CloudStatus::Unknown);
}

#[test]
#[ignore = "requires access to www.chessdb.cn"]
fn online_cloud_query_returns_found_for_mate_position() {
    let results = enginepk::cloud::query_positions(&[(
        "一步杀".into(),
        XiangqiPosition::from_fen(MATE_FEN).unwrap().to_fen(),
    )]);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].status, CloudStatus::Found);
    assert!(results[0].advantage >= 29_000);
    assert!(results[0].best_move_chinese.is_some());
}

fn hex_bytes(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn opening_book_xqb_and_obk_files_import_as_positions() {
    use rusqlite::Connection;

    let dir = std::env::temp_dir().join(format!("enginepk-import-book-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // XQB：book 表一行（Key 为标准初始局面键）。
    let key1 = hex_bytes("CEB7CEF37AC801E079F7DF7DF00002EBAEBAEB02C004653A56939440");
    let path = dir.join("sample.xqb");
    {
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE book (id INTEGER PRIMARY KEY AUTOINCREMENT, Key BLOB, Move INTEGER, Score INTEGER, Win INTEGER, Draw INTEGER, Lost INTEGER, Valid INTEGER, Memo TEXT);
                 CREATE TABLE information (name TEXT, value TEXT);
                 INSERT INTO information VALUES ('type', 'xiangqi');",
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO book (Key, Move, Valid, Memo) VALUES (?1, 30580, 1, '中炮')",
                rusqlite::params![key1],
            )
            .unwrap();
    }
    let items = import_file(&path).unwrap();
    assert_eq!(items.len(), 1, "XQB 开局库应解码为一个导入局面");
    assert_eq!(items[0].index, 1);
    assert_eq!(items[0].start_fen, INITIAL_FEN);
    assert_eq!(items[0].final_fen, INITIAL_FEN);
    assert!(items[0].moves.is_empty());
    assert!(items[0].name.contains("XQB"));
    assert!(items[0].name.contains("中炮"));

    // OBK：bhobk 表一行（初始局面 Zobrist + h2e2 的 vmove）。
    let path = dir.join("sample.obk");
    {
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE bhobk (id INTEGER PRIMARY KEY AUTOINCREMENT, vkey, vmove INTEGER, vscore INTEGER, vwin INTEGER, vdraw INTEGER, vlost INTEGER, vvalid INTEGER, vmemo TEXT, vindex INTEGER);",
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO bhobk (vkey, vmove, vvalid, vmemo) VALUES (?1, ?2, 1, '中炮')",
                rusqlite::params![7_101_337_512_282_506_414_i64, 43687_i64],
            )
            .unwrap();
    }
    let items = import_file(&path).unwrap();
    assert_eq!(items.len(), 1, "OBK 开局库应遍历出一个导入局面");
    assert!(items[0].name.contains("OBK"));
    // OBK 条目给的是 vkey 对应的局面（初始局面）；memo 进名称。
    assert_eq!(items[0].start_fen, INITIAL_FEN);
    assert!(items[0].name.contains("中炮"));
    assert!(items[0].moves.is_empty());

    fs::remove_dir_all(&dir).unwrap();
}
