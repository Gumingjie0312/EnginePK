//! 中国象棋棋谱导出：PGN（ICCS + 中文注释）、中文文本与结构化 JSON。

use super::board::XiangqiPosition;
use super::notation::move_notation;
use super::XiangqiMove;
use crate::variant::RecordMeta;

fn result_label_zh(result: &str) -> &'static str {
    match result {
        "1-0" => "红胜",
        "0-1" => "黑胜",
        "1/2-1/2" => "和棋",
        _ => "未知",
    }
}

fn escape_tag(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], " ")
}

/// 生成可被象棋打谱软件读取的 PGN；每步坐标后以 `{}` 注释附中文记谱。
pub fn render_pgn(
    meta: &RecordMeta,
    positions: &[XiangqiPosition],
    moves: &[XiangqiMove],
) -> String {
    let mut out = String::new();
    let tags: [(&str, String); 16] = [
        ("Game", "Chinese Chess".to_string()),
        ("Event", meta.event.clone()),
        ("Site", meta.site.clone()),
        ("Date", meta.date.clone()),
        ("Round", meta.round.to_string()),
        ("Red", meta.red.clone()),
        ("Black", meta.black.clone()),
        ("Result", meta.result.clone()),
        ("Variant", "Xiangqi".to_string()),
        ("Format", "ICCS".to_string()),
        ("GameRule", meta.rule.clone()),
        ("Termination", meta.termination.clone()),
        ("InitialFEN", meta.initial_fen.clone()),
        ("TimeControl", meta.time_control.clone()),
        (
            "TimeRemainingMs",
            format!("red={} black={}", meta.red_time_ms, meta.black_time_ms),
        ),
        ("Annotator", meta.event_software.clone()),
    ];
    for (key, value) in tags {
        out.push_str(&format!("[{key} \"{}\"]\n", escape_tag(&value)));
    }
    out.push('\n');

    if moves.is_empty() {
        out.push_str(&format!("{{{}}} {}\n", meta.termination, meta.result));
        return out;
    }

    let result_token = meta.result.as_str();
    let total_moves = moves.len();
    for (i, mv) in moves.iter().enumerate() {
        let xq = *mv;
        let notation = move_notation(&positions[i], xq);
        if i % 2 == 0 {
            out.push_str(&format!("{}. ", i / 2 + 1));
        }
        out.push_str(&format!("{} {{{}}}", xq, notation));
        if i + 1 == total_moves {
            out.push(' ');
            out.push_str(result_token);
        }
        if i % 2 == 1 || i + 1 == total_moves {
            out.push('\n');
        } else {
            out.push(' ');
        }
    }
    out
}

/// 适合直接打开阅读的中文纵线记谱文本（UTF-8）。
pub fn render_txt(
    meta: &RecordMeta,
    positions: &[XiangqiPosition],
    moves: &[XiangqiMove],
) -> String {
    let mut out = String::new();
    out.push_str("════════ 机斗 · 中国象棋棋谱 ════════\n");
    out.push_str(&format!("赛事：{}\n", meta.event));
    out.push_str(&format!("地点：{}\n", meta.site));
    out.push_str(&format!("日期：{}\n", meta.date));
    out.push_str(&format!(
        "轮次：第 {} 轮 · 总第 {} 盘\n",
        meta.round, meta.game_number
    ));
    out.push_str(&format!("红方：{}\n", meta.red));
    out.push_str(&format!("黑方：{}\n", meta.black));
    out.push_str(&format!(
        "结果：{}（{}）\n",
        result_label_zh(&meta.result),
        meta.result
    ));
    out.push_str(&format!(
        "终止：{}（{}）\n",
        meta.termination, meta.termination_code
    ));
    out.push_str(&format!("说明：{}\n", meta.detail));
    out.push_str(&format!("棋规：{}\n", meta.rule));
    out.push_str(&format!("时间控制：{}\n", meta.time_control));
    out.push_str(&format!(
        "剩余用时：红 {} ms · 黑 {} ms\n",
        meta.red_time_ms, meta.black_time_ms
    ));
    out.push_str(&format!("起始局面（FEN）：{}\n", meta.initial_fen));
    out.push_str(&format!("记录软件：{}\n", meta.event_software));
    out.push_str("\n着法（中文纵线记谱）：\n");
    if moves.is_empty() {
        out.push_str("  （本局未走出着法）\n");
    } else {
        for (i, mv) in moves.iter().enumerate() {
            let notation = move_notation(&positions[i], *mv);
            if i % 2 == 0 {
                out.push_str(&format!("  {:>3}. {:<12}", i / 2 + 1, notation));
            } else {
                out.push_str(&format!("{}\n", notation));
            }
        }
        if moves.len() % 2 == 1 {
            out.push('\n');
        }
    }
    if let Some(final_position) = positions.last() {
        out.push_str(&format!("\n最终局面（FEN）：{}\n", final_position.to_fen()));
    }
    out.push_str(&format!(
        "\n结果：{}（{}） · {}\n",
        result_label_zh(&meta.result),
        meta.result,
        meta.termination
    ));
    out
}

/// 带元数据、ICCS 坐标、中文记谱与逐着 FEN 的 JSON（UTF-8、格式化、可二次处理）。
pub fn render_json(
    meta: &RecordMeta,
    positions: &[XiangqiPosition],
    moves: &[XiangqiMove],
) -> String {
    use serde_json::json;
    let move_rows: Vec<serde_json::Value> = moves
        .iter()
        .enumerate()
        .map(|(i, mv)| {
            let xq = *mv;
            let side = if i % 2 == 0 { "red" } else { "black" };
            json!({
                "ply": i + 1,
                "move_number": i / 2 + 1,
                "side": side,
                "side_label": if i % 2 == 0 { "红方" } else { "黑方" },
                "iccs": xq.to_string(),
                "chinese": move_notation(&positions[i], xq),
                "fen_after": positions[i + 1].to_fen(),
            })
        })
        .collect();
    let value = json!({
        "schema": "enginepk.xiangqi.record/v1",
        "variant": "xiangqi",
        "game": "Chinese Chess",
        "event": meta.event,
        "site": meta.site,
        "date": meta.date,
        "round": meta.round,
        "game_number": meta.game_number,
        "red": meta.red,
        "black": meta.black,
        "result": meta.result,
        "result_label": result_label_zh(&meta.result),
        "termination": meta.termination,
        "termination_code": meta.termination_code,
        "detail": meta.detail,
        "rule": meta.rule,
        "initial_fen": meta.initial_fen,
        "time_control": meta.time_control,
        "remaining_ms": {
            "red": meta.red_time_ms,
            "black": meta.black_time_ms,
        },
        "software": meta.event_software,
        "move_count": moves.len(),
        "evaluations": meta.evaluations,
        "moves": move_rows,
    });
    let mut text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_string());
    text.push('\n');
    text
}
