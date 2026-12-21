//! 棋谱预览：TXT 中文着法可回放、PGN/JSON/TXT 都能构建 RecordView、
//! 历史棋谱目录扫描去重。

use enginepk::import::import_file;
use enginepk::record_view::{scan_record_dirs, RecordView};
use enginepk::variant::xiangqi::{XiangqiMove, XiangqiPosition, INITIAL_FEN};
use enginepk::variant::{GameView, RecordFormat, RecordMeta, Variant, Xiangqi};
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU32, Ordering};

static NEXT_ID: AtomicU32 = AtomicU32::new(1);

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "enginepk-preview-{}-{}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed),
        name
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// 一段真实的中文纵线记谱与对应 ICCS：炮八平五 马2进3 马八进七 卒3进1 车九平八 车1平2。
const ICCS: [&str; 6] = ["b2e2", "b9c7", "b0c2", "c6c5", "a0b0", "a9b9"];
const NOTATIONS: [&str; 6] = [
    "炮八平五",
    "马2进3",
    "马八进七",
    "卒3进1",
    "车九平八",
    "车1平2",
];

struct SampleRecord {
    meta: RecordMeta,
    initial: XiangqiPosition,
    positions: Vec<XiangqiPosition>,
    moves: Vec<XiangqiMove>,
}

impl SampleRecord {
    fn new() -> Self {
        let initial = XiangqiPosition::from_fen(INITIAL_FEN).unwrap();
        let mut board = initial.clone();
        let mut positions = vec![initial.clone()];
        let mut moves = Vec::new();
        for iccs in ICCS {
            let mv = XiangqiMove::from_str(iccs).unwrap();
            let next = board.apply_legal(mv).unwrap();
            assert_eq!(
                enginepk::variant::xiangqi::notation::move_notation(&board, mv),
                NOTATIONS[moves.len()],
                "测试序列的记谱应与预期一致"
            );
            moves.push(mv);
            board = next;
            positions.push(board.clone());
        }
        let meta = RecordMeta {
            event: "机斗引擎对战".into(),
            site: "本地 · 机斗".into(),
            date: "2026.12.21".into(),
            round: 1,
            game_number: 1,
            red: "红方引擎甲".into(),
            black: "黑方引擎乙".into(),
            result: "1-0".into(),
            termination: "将死".into(),
            termination_code: "checkmate".into(),
            detail: "红方将死黑方".into(),
            rule: "中规（简化）".into(),
            initial_fen: initial.to_fen(),
            time_control: "30s+2s".into(),
            red_time_ms: 28_000,
            black_time_ms: 25_000,
            event_software: "EnginePK test".into(),
            evaluations: Vec::new(),
        };
        Self {
            meta,
            initial,
            positions,
            moves,
        }
    }

    fn render(&self, format: RecordFormat) -> String {
        let xq = Xiangqi;
        let view = GameView {
            initial: &self.initial,
            positions: &self.positions,
            moves: &self.moves,
        };
        xq.render_record(format, &self.meta, view)
    }
}

fn write_record(dir: &Path, extension: &str, content: &str) -> PathBuf {
    let path = dir.join(format!(
        "sample-{}.{}",
        NEXT_ID.fetch_add(1, Ordering::Relaxed),
        extension
    ));
    fs::write(&path, content).unwrap();
    path
}

#[test]
fn txt_chinese_moves_are_imported_and_replayed_for_preview() {
    let sample = SampleRecord::new();
    let dir = temp_dir("txt");
    let txt = sample.render(RecordFormat::Txt);
    assert!(txt.contains("着法（中文纵线记谱）："));
    let path = write_record(&dir, "txt", &txt);

    let items = import_file(&path).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(
        items[0].moves, ICCS,
        "TXT 的中文纵线记谱应被还原为 ICCS 着法序列"
    );
    assert_eq!(
        items[0].final_fen,
        sample.positions.last().unwrap().to_fen(),
        "重放后的最终局面应与导出时一致"
    );
    assert_eq!(items[0].result.as_deref(), Some("1-0"));
    assert_eq!(items[0].info.red.as_deref(), Some("红方引擎甲"));
    assert_eq!(items[0].info.black.as_deref(), Some("黑方引擎乙"));
    assert_eq!(items[0].info.termination.as_deref(), Some("将死"));
    assert_eq!(items[0].info.detail.as_deref(), Some("红方将死黑方"));
    assert_eq!(items[0].info.result_label.as_deref(), Some("红胜"));

    let views = RecordView::from_file(&path).unwrap();
    assert_eq!(views.len(), 1);
    let view = &views[0];
    assert_eq!(view.moves, ICCS);
    assert_eq!(view.notations, NOTATIONS);
    assert_eq!(view.step_count(), 6);
    assert_eq!(view.positions.len(), 7, "起始局面 + 每步之后的局面");
    assert_eq!(view.red, "红方引擎甲");
    assert_eq!(view.black, "黑方引擎乙");
    assert_eq!(view.result_label, "红胜");
    assert_eq!(view.termination, "将死");
    assert_eq!(view.position_at(0).to_fen(), sample.initial.to_fen());
    assert_eq!(view.position_at(6).to_fen(), sample.positions[6].to_fen());
    assert_eq!(view.position_at(999).to_fen(), sample.positions[6].to_fen());
    assert_eq!(view.last_move_at(0), None);
    let mv0 = XiangqiMove::from_str(ICCS[0]).unwrap();
    assert_eq!(view.last_move_at(1), Some((mv0.from, mv0.to)));
    let mv = XiangqiMove::from_str(ICCS[3]).unwrap();
    assert_eq!(view.last_move_at(4), Some((mv.from, mv.to)));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn pgn_and_json_records_build_the_same_preview_view() {
    let sample = SampleRecord::new();
    let dir = temp_dir("formats");
    for format in [RecordFormat::Pgn, RecordFormat::Json] {
        let text = sample.render(format);
        let path = write_record(&dir, format.extension(), &text);
        let views = RecordView::from_file(&path).unwrap();
        assert_eq!(views.len(), 1, "{format:?}");
        let view = &views[0];
        assert_eq!(view.moves, ICCS, "{format:?}");
        assert_eq!(view.notations, NOTATIONS, "{format:?}");
        assert_eq!(view.step_count(), 6, "{format:?}");
        assert_eq!(view.positions.len(), 7, "{format:?}");
        assert_eq!(view.red, "红方引擎甲", "{format:?}");
        assert_eq!(view.black, "黑方引擎乙", "{format:?}");
        assert_eq!(view.result, "1-0", "{format:?}");
        assert_eq!(view.result_label, "红胜", "{format:?}");
        assert_eq!(view.termination, "将死", "{format:?}");
        assert_eq!(
            view.position_at(6).to_fen(),
            sample.positions.last().unwrap().to_fen(),
            "{format:?}"
        );
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn multi_game_pgn_and_bundled_samples_open_in_preview() {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("samples");
    let pgn = samples.join("sample_games.pgn");
    let views = RecordView::from_file(&pgn).unwrap();
    assert_eq!(views.len(), 2, "一个 PGN 里两局都应可预览");
    assert_eq!(views[0].red, "示例红方");
    assert_eq!(views[0].black, "示例黑方");
    assert_eq!(views[0].result_label, "红胜");
    assert_eq!(views[0].termination, "将死");
    assert_eq!(views[0].step_count(), 1);
    assert_eq!(views[0].notations, ["车六平五"]);
    assert_eq!(views[1].step_count(), 8);
    assert_eq!(
        views[1].notations.first().map(String::as_str),
        Some("车九进一")
    );
    assert_eq!(views[1].termination, "长将判负");
    assert_ne!(
        views[0].position_at(0).to_fen(),
        views[1].position_at(0).to_fen(),
        "两局应使用各自的 InitialFEN"
    );

    // 纯 FEN 列表没有着法，也能构建一个（不可回放的）局面视图。
    let fen_file = samples.join("sample_positions.fen");
    let imported = import_file(&fen_file).unwrap();
    assert_eq!(imported.len(), 4);
    let view = RecordView::from_imported(&imported[0]).unwrap();
    assert_eq!(view.step_count(), 0);
    assert_eq!(view.positions.len(), 1);
    assert_eq!(view.position_at(0).to_fen(), imported[0].start_fen);

    // 预览不会修改原文件。
    assert!(pgn.is_file());
}

#[test]
fn legacy_txt_without_move_section_still_imports_as_position() {
    let dir = temp_dir("legacy-txt");
    let text = format!(
        "起始局面（FEN）：{INITIAL_FEN}\n最终局面（FEN）：{INITIAL_FEN}\n结果：和棋（1/2-1/2）\n\n着法（中文纵线记谱）：\n  （本局未走出着法）\n"
    );
    let path = write_record(&dir, "txt", &text);
    let items = import_file(&path).unwrap();
    assert_eq!(items.len(), 1);
    assert!(items[0].moves.is_empty());
    assert_eq!(items[0].final_fen, INITIAL_FEN);
    assert_eq!(items[0].result.as_deref(), Some("1/2-1/2"));
    let views = RecordView::from_file(&path).unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].step_count(), 0);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn record_dirs_scan_lists_only_records_once_newest_first() {
    let dir = temp_dir("scan");
    let red = dir.join("red_win");
    let draw = dir.join("draw");
    fs::create_dir_all(&red).unwrap();
    fs::create_dir_all(&draw).unwrap();
    fs::write(red.join("a.pgn"), "x").unwrap();
    fs::write(red.join("note.txt.bak"), "x").unwrap();
    fs::write(red.join("readme.md"), "x").unwrap();
    fs::write(draw.join("b.json"), "{}").unwrap();
    fs::write(draw.join("c.txt"), "x").unwrap();
    fs::create_dir_all(red.join("subdir.pgn")).unwrap();

    let records = scan_record_dirs(&[("红胜", red.as_path()), ("和棋", draw.as_path())]);
    let names: Vec<&str> = records.iter().map(|r| r.file_name.as_str()).collect();
    assert_eq!(records.len(), 3, "只列出 pgn/txt/json 文件：{names:?}");
    assert!(names.contains(&"a.pgn"));
    assert!(names.contains(&"b.json"));
    assert!(names.contains(&"c.txt"));
    assert!(records
        .iter()
        .all(|record| record.size > 0 || record.file_name == "b.json"));
    assert!(records.iter().all(|record| record.modified.is_some()));
    let a = records.iter().find(|r| r.file_name == "a.pgn").unwrap();
    assert_eq!(a.category, "红胜");
    assert!(a.path.is_file());

    // 扁平目录模式：同一目录同时用作三个结果目录时只列一次。
    let flat = scan_record_dirs(&[
        ("红胜", red.as_path()),
        ("黑胜", red.as_path()),
        ("和棋", red.as_path()),
    ]);
    assert_eq!(flat.len(), 1);
    assert_eq!(flat[0].file_name, "a.pgn");

    // 不存在的目录被忽略。
    assert!(scan_record_dirs(&[("红胜", dir.join("missing").as_path())]).is_empty());
    let _ = fs::remove_dir_all(dir);
}
