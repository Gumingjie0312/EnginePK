//! 棋谱/局面导入：支持 FEN、TXT、机斗 JSON 棋谱与 ICCS 中国象棋 PGN（可含多局）。
//!
//! 导入结果只产出规范 FEN 与合法 ICCS 着法序列，不依赖窗口；可在 CLI、
//! 自动化测试或以后其它前端中复用。

use crate::variant::xiangqi::{XiangqiMove, XiangqiPosition, INITIAL_FEN};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::str::FromStr;

const MAX_IMPORT_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedPosition {
    pub source: String,
    /// 文件内的序号（从 1 开始）。
    pub index: usize,
    pub name: String,
    pub result: Option<String>,
    pub start_fen: String,
    pub final_fen: String,
    /// 实际成功应用的 ICCS/UCI 着法。
    pub moves: Vec<String>,
}

impl ImportedPosition {
    pub fn display_name(&self) -> String {
        format!("{} · #{}", self.name, self.index)
    }
}

fn canonical_fen(text: &str) -> Result<String, String> {
    XiangqiPosition::from_fen(text.trim())
        .map(|position| position.to_fen())
        .map_err(|error| format!("FEN 无效：{error}"))
}

fn normalize_fen_line(line: &str) -> Option<String> {
    let line = line.trim().trim_start_matches('\u{feff}');
    if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
        return None;
    }
    let line = line.strip_prefix("fen ").unwrap_or(line).trim();
    canonical_fen(line).ok()
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "棋谱".into())
}

fn import_fen_lines(text: &str, source: &Path) -> Result<Vec<ImportedPosition>, String> {
    let name = stem_of(source);
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(fen) = normalize_fen_line(line) {
            let index = out.len() + 1;
            out.push(ImportedPosition {
                source: source.to_string_lossy().into_owned(),
                index,
                name: format!("{name} · 局面"),
                result: None,
                start_fen: fen.clone(),
                final_fen: fen,
                moves: Vec::new(),
            });
        }
    }
    if out.is_empty() {
        return Err("没有找到有效的 FEN 行".into());
    }
    Ok(out)
}

fn import_txt(text: &str, source: &Path) -> Result<Vec<ImportedPosition>, String> {
    let mut start = None;
    let mut end = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("起始局面（FEN）：") {
            start = normalize_fen_line(rest);
        } else if let Some(rest) = trimmed.strip_prefix("最终局面（FEN）：") {
            end = normalize_fen_line(rest);
        }
    }
    if start.is_some() || end.is_some() {
        let start_fen = start
            .or_else(|| end.clone())
            .ok_or("TXT 中没有有效的 FEN")?;
        let final_fen = end.unwrap_or_else(|| start_fen.clone());
        return Ok(vec![ImportedPosition {
            source: source.to_string_lossy().into_owned(),
            index: 1,
            name: format!("{} · TXT 棋谱", stem_of(source)),
            result: text.lines().find_map(|line| {
                line.trim()
                    .strip_prefix("结果：")
                    .and_then(|rest| rest.split('（').next())
                    .map(|label| match label.trim() {
                        "红胜" => "1-0".to_string(),
                        "黑胜" => "0-1".to_string(),
                        "和棋" => "1/2-1/2".to_string(),
                        other => other.to_string(),
                    })
            }),
            start_fen,
            final_fen,
            moves: Vec::new(),
        }]);
    }
    import_fen_lines(text, source)
}

fn normalize_result(value: &str) -> Option<String> {
    match value.trim() {
        "red_win" | "1-0" | "红胜" => Some("1-0".into()),
        "black_win" | "0-1" | "黑胜" => Some("0-1".into()),
        "draw" | "1/2-1/2" | "和棋" => Some("1/2-1/2".into()),
        "*" => None,
        other if !other.is_empty() => Some(other.to_string()),
        _ => None,
    }
}

fn apply_move_text(board: &mut XiangqiPosition, text: &str) -> bool {
    let Ok(mv) = XiangqiMove::from_str(text.trim()) else {
        return false;
    };
    match board.apply_legal(mv) {
        Ok(next) => {
            *board = next;
            true
        }
        Err(_) => false,
    }
}

fn game_from_json(value: &Value, source: &Path, index: usize) -> Option<ImportedPosition> {
    let object = value.as_object()?;
    let get_fen = |keys: &[&str]| {
        keys.iter().find_map(|key| {
            object
                .get(*key)
                .and_then(Value::as_str)
                .and_then(|fen| canonical_fen(fen).ok())
        })
    };
    let mut start_fen = get_fen(&["initial_fen", "start_fen", "fen", "FEN", "final_fen"])?;
    let mut board = XiangqiPosition::from_fen(&start_fen).ok()?;
    let mut applied = Vec::new();
    if let Some(moves) = object.get("moves").and_then(Value::as_array) {
        for mv in moves {
            let text = mv
                .as_str()
                .or_else(|| mv.get("iccs").and_then(Value::as_str))
                .or_else(|| mv.get("uci").and_then(Value::as_str));
            if let Some(text) = text {
                if apply_move_text(&mut board, text) {
                    applied.push(text.trim().to_string());
                } else {
                    break;
                }
            }
        }
    }
    start_fen = board_start_fen(object, &start_fen);
    let final_fen = if !applied.is_empty() {
        board.to_fen()
    } else {
        get_fen(&["final_fen", "fen"]).unwrap_or_else(|| board.to_fen())
    };
    let name = object
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| stem_of(source));
    let result = object
        .get("result")
        .and_then(Value::as_str)
        .and_then(normalize_result);
    Some(ImportedPosition {
        source: source.to_string_lossy().into_owned(),
        index,
        name,
        result,
        start_fen,
        final_fen,
        moves: applied,
    })
}

fn board_start_fen(_object: &serde_json::Map<String, Value>, fallback: &str) -> String {
    fallback.to_string()
}

fn collect_json_positions(
    value: &Value,
    source: &Path,
    out: &mut Vec<ImportedPosition>,
    depth: usize,
) {
    if depth > 4 {
        return;
    }
    match value {
        Value::Array(items) => {
            for item in items {
                collect_json_positions(item, source, out, depth + 1);
            }
        }
        Value::String(text) => {
            if let Ok(fen) = canonical_fen(text) {
                let index = out.len() + 1;
                out.push(ImportedPosition {
                    source: source.to_string_lossy().into_owned(),
                    index,
                    name: format!("{} · 局面", stem_of(source)),
                    result: None,
                    start_fen: fen.clone(),
                    final_fen: fen,
                    moves: Vec::new(),
                });
            }
        }
        Value::Object(object) => {
            if let Some(positions) = object.get("positions") {
                collect_json_positions(positions, source, out, depth + 1);
                return;
            }
            if let Some(games) = object.get("games").or_else(|| object.get("records")) {
                if games.is_array() {
                    collect_json_positions(games, source, out, depth + 1);
                    return;
                }
            }
            if let Some(position) = game_from_json(value, source, out.len() + 1) {
                out.push(position);
                return;
            }
            // 兼容 { "name": "合法 FEN", ... } 这种简单局面表。
            for (key, item) in object {
                if let Some(fen) = item.as_str().and_then(|text| canonical_fen(text).ok()) {
                    let index = out.len() + 1;
                    out.push(ImportedPosition {
                        source: source.to_string_lossy().into_owned(),
                        index,
                        name: key.clone(),
                        result: None,
                        start_fen: fen.clone(),
                        final_fen: fen,
                        moves: Vec::new(),
                    });
                }
            }
        }
        _ => {}
    }
}

fn import_json(text: &str, source: &Path) -> Result<Vec<ImportedPosition>, String> {
    let text = text.trim_start_matches('\u{feff}');
    let value: Value =
        serde_json::from_str(text).map_err(|error| format!("JSON 无法解析：{error}"))?;
    let mut out = Vec::new();
    collect_json_positions(&value, source, &mut out, 0);
    if out.is_empty() {
        return Err("JSON 中没有可识别的局面或棋谱".into());
    }
    Ok(out)
}

enum PgnToken {
    Tag(String, String),
    Symbol(String),
}

fn tokenize_pgn(text: &str) -> Vec<PgnToken> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        match ch {
            '[' => {
                let start = i + 1;
                i += 1;
                let mut in_quote = false;
                while i < chars.len() {
                    if chars[i] == '"' && chars.get(i.wrapping_sub(1)) != Some(&'\\') {
                        in_quote = !in_quote;
                    }
                    if chars[i] == ']' && !in_quote {
                        break;
                    }
                    i += 1;
                }
                let tag: String = chars[start..i.min(chars.len())].iter().collect();
                if let Some((key, value)) = tag.split_once(char::is_whitespace) {
                    let value = value.trim().trim_matches('"').replace("\\\"", "\"");
                    tokens.push(PgnToken::Tag(key.trim().to_string(), value));
                }
                i += 1;
            }
            '{' => {
                i += 1;
                while i < chars.len() && chars[i] != '}' {
                    i += 1;
                }
                i += 1;
            }
            ';' => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '(' => {
                let mut depth = 1usize;
                i += 1;
                while i < chars.len() && depth > 0 {
                    match chars[i] {
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                }
            }
            _ => {
                let start = i;
                while i < chars.len()
                    && !chars[i].is_whitespace()
                    && !matches!(chars[i], '[' | ']' | '{' | '}' | '(' | ')')
                {
                    i += 1;
                }
                tokens.push(PgnToken::Symbol(chars[start..i].iter().collect()));
            }
        }
    }
    tokens
}

fn is_pgn_result(token: &str) -> bool {
    matches!(token, "1-0" | "0-1" | "1/2-1/2" | "*")
}

fn is_move_number(token: &str) -> bool {
    let token = token.trim_end_matches('.');
    !token.is_empty() && token.chars().all(|ch| ch.is_ascii_digit())
}

fn finish_pgn_game(
    tags: &HashMap<String, String>,
    move_tokens: &[String],
    source: &Path,
    index: usize,
) -> Option<ImportedPosition> {
    let start_fen = tags
        .get("InitialFEN")
        .or_else(|| tags.get("FEN"))
        .and_then(|fen| canonical_fen(fen).ok())
        .unwrap_or_else(|| canonical_fen(INITIAL_FEN).expect("初始 FEN 有效"));
    let mut board = XiangqiPosition::from_fen(&start_fen).ok()?;
    let mut moves = Vec::new();
    for token in move_tokens {
        if apply_move_text(&mut board, token) {
            moves.push(token.trim().to_string());
        } else if !is_move_number(token) && !token.starts_with('$') {
            // ICCS 棋谱遇到无法应用的非坐标记号时停止推进，保留此前局面。
            break;
        }
    }
    let name = tags
        .get("Event")
        .map(|event| format!("{} · {}", stem_of(source), event))
        .unwrap_or_else(|| stem_of(source));
    Some(ImportedPosition {
        source: source.to_string_lossy().into_owned(),
        index,
        name,
        result: tags
            .get("Result")
            .and_then(|result| normalize_result(result)),
        start_fen,
        final_fen: board.to_fen(),
        moves,
    })
}

fn import_pgn(text: &str, source: &Path) -> Result<Vec<ImportedPosition>, String> {
    let tags = &mut HashMap::new();
    let moves = &mut Vec::new();
    let mut out = Vec::new();
    for token in tokenize_pgn(text.trim_start_matches('\u{feff}')) {
        match token {
            PgnToken::Tag(key, value) => {
                // 新对局的第一个标签出现前若已有内容（缺结果记号的 PGN），先收尾。
                if key.eq_ignore_ascii_case("Event") && !moves.is_empty() {
                    if let Some(position) = finish_pgn_game(tags, moves, source, out.len() + 1) {
                        out.push(position);
                    }
                    tags.clear();
                    moves.clear();
                }
                tags.insert(key, value);
            }
            PgnToken::Symbol(symbol) => {
                if is_pgn_result(&symbol) {
                    if !tags.is_empty() || !moves.is_empty() {
                        tags.entry("Result".into()).or_insert(symbol);
                        if let Some(position) = finish_pgn_game(tags, moves, source, out.len() + 1)
                        {
                            out.push(position);
                        }
                    }
                    tags.clear();
                    moves.clear();
                } else if !is_move_number(&symbol) && !symbol.starts_with('$') {
                    moves.push(symbol);
                }
            }
        }
    }
    if !tags.is_empty() || !moves.is_empty() {
        if let Some(position) = finish_pgn_game(tags, moves, source, out.len() + 1) {
            out.push(position);
        }
    }
    if out.is_empty() {
        return Err("PGN 中没有识别到带 ICCS 着法或 InitialFEN/FEN 标签的对局".into());
    }
    Ok(out)
}

/// 导入一个棋谱/局面文件。一个文件可包含多局，返回全部导入项。
pub fn import_file(path: &Path) -> Result<Vec<ImportedPosition>, String> {
    let metadata =
        fs::metadata(path).map_err(|error| format!("无法读取 {}：{error}", path.display()))?;
    if metadata.len() > MAX_IMPORT_BYTES {
        return Err(format!(
            "{} 超过 {} MB，拒绝导入",
            path.display(),
            MAX_IMPORT_BYTES / 1024 / 1024
        ));
    }
    let text = fs::read_to_string(path)
        .map_err(|error| format!("{} 不是 UTF-8 文本或无法读取：{error}", path.display()))?;
    let extension = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let result = match extension.as_str() {
        "fen" => import_fen_lines(&text, path),
        "txt" => import_txt(&text, path),
        "json" => import_json(&text, path),
        "pgn" => import_pgn(&text, path),
        _ => {
            let trimmed = text.trim_start_matches('\u{feff}').trim_start();
            if trimmed.starts_with('{') || trimmed.starts_with('[') && trimmed.contains('{') {
                import_json(&text, path).or_else(|_| import_pgn(&text, path))
            } else {
                import_fen_lines(&text, path)
                    .or_else(|_| import_txt(&text, path))
                    .or_else(|_| import_pgn(&text, path))
            }
        }
    }?;
    Ok(result)
}
