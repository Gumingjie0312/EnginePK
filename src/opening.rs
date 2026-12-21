//! 开局库与随机开局。
//!
//! - `book`：从开局库按种子抽取一个起始局面：文本（每行一个 FEN，可选 `# 名称`；
//!   或 `moves h2e2 h9g7 ...`）、XQB（标准 SQLite `book` 表，完整局面键）或
//!   OBK（SQLite `bhobk` 表，通过 Zobrist 从起始局面遍历得到局面）。
//! - `random`：从初始局面（或自定义 `initial_fen`）开始，用确定性伪随机数
//!   走出 N 个半回合作为本盘起始局面，让每盘开局不同。

use crate::variant::xiangqi::board::square;
use crate::variant::xiangqi::{Piece, PieceKind, XiangqiMove, XiangqiPosition, INITIAL_FEN};
use crate::variant::Color;
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::Path;
use std::str::FromStr;

mod obk_zobrist;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OpeningMode {
    /// 不使用开局库/随机开局：所有对局从 `initial_fen` 或标准初始局面开始。
    #[default]
    Off,
    /// 从开局库文件随机选取起始局面。
    Book,
    /// 随机走 N 个合法半回合作为起始局面。
    Random,
}

impl OpeningMode {
    pub fn code(self) -> &'static str {
        match self {
            OpeningMode::Off => "off",
            OpeningMode::Book => "book",
            OpeningMode::Random => "random",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            OpeningMode::Off => "关闭（使用初始局面）",
            OpeningMode::Book => "开局库（随机抽取局面）",
            OpeningMode::Random => "随机开局（随机走 N 步）",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpeningConfig {
    pub mode: OpeningMode,
    /// 开局库文件路径（文本 / .xqb / .obk）；相对路径以配置文件所在目录为基准。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub book_path: Option<String>,
    /// 随机开局走出的半回合数（1..=40）。
    pub random_plies: u8,
    /// 随机种子；同一配置与盘号得到相同开局，便于复现与续赛。
    pub seed: u64,
}

impl Default for OpeningConfig {
    fn default() -> Self {
        Self {
            mode: OpeningMode::Off,
            book_path: None,
            random_plies: 4,
            seed: 0x456E_6769_6E65_504B,
        }
    }
}

impl OpeningConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.random_plies > 40 {
            return Err("随机开局半回合数必须在 1 到 40 之间".into());
        }
        if self.mode == OpeningMode::Book
            && self
                .book_path
                .as_deref()
                .map_or(true, |path| path.trim().is_empty())
        {
            return Err("已选择开局库模式，但未填写开局库文件路径".into());
        }
        Ok(())
    }
}

/// 开局库中的一条记录：起始局面 FEN 与可选名称。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpeningEntry {
    pub fen: String,
    pub label: String,
}

fn parse_move_sequence(text: &str) -> Result<String, String> {
    let mut board = XiangqiPosition::from_fen(INITIAL_FEN)?;
    for token in text.split_whitespace() {
        let mv = XiangqiMove::from_str(token)
            .map_err(|error| format!("开局着法 '{token}' 无效：{error}"))?;
        board = board
            .apply_legal(mv)
            .map_err(|error| format!("开局着法 '{token}' 不合法：{error}"))?;
    }
    Ok(board.to_fen())
}

/// 解析开局库文本：每行一个 FEN（可跟 `# 名称` 或 `| 名称` 注释），
/// 或 `moves h2e2 h9g7 ...` 从标准初始局面走出。空行和 `//` 注释忽略。
pub fn parse_book(text: &str) -> Result<Vec<OpeningEntry>, String> {
    let mut entries = Vec::new();
    for (line_no, raw) in text.lines().enumerate() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with("//") || line.starts_with('#') {
            continue;
        }
        let (body, label) = if let Some((body, label)) = line.split_once('#') {
            (body.trim(), label.trim())
        } else if let Some((body, label)) = line.split_once('|') {
            (body.trim(), label.trim())
        } else {
            (line, "")
        };
        let fen = if let Some(rest) = body.strip_prefix("moves ") {
            parse_move_sequence(rest.trim())
                .map_err(|error| format!("开局库第 {} 行：{error}", line_no + 1))?
        } else if let Some(rest) = body.strip_prefix("fen ") {
            XiangqiPosition::from_fen(rest.trim())
                .map(|position| position.to_fen())
                .map_err(|error| format!("开局库第 {} 行 FEN 无效：{error}", line_no + 1))?
        } else {
            XiangqiPosition::from_fen(body)
                .map(|position| position.to_fen())
                .map_err(|error| format!("开局库第 {} 行 FEN 无效：{error}", line_no + 1))?
        };
        entries.push(OpeningEntry {
            fen,
            label: if label.is_empty() {
                format!("#{}", entries.len() + 1)
            } else {
                label.to_string()
            },
        });
    }
    if entries.is_empty() {
        return Err("开局库中没有有效的 FEN 或着法行".into());
    }
    Ok(entries)
}

fn sql_value_i64(value: &SqlValue) -> Option<i64> {
    match value {
        SqlValue::Integer(value) => Some(*value),
        SqlValue::Real(value) => Some(*value as i64),
        SqlValue::Text(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn sql_value_flag(value: &SqlValue) -> Option<bool> {
    match value {
        SqlValue::Integer(value) => Some(*value != 0),
        SqlValue::Real(value) => Some(*value != 0.0),
        SqlValue::Text(text) => match text.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" => Some(true),
            "0" | "false" | "no" => Some(false),
            _ => text.trim().parse::<f64>().ok().map(|value| value != 0.0),
        },
        _ => None,
    }
}

fn compact_book_label(text: &str, prefix: &str, fallback_index: usize) -> String {
    let first_line = text.lines().map(str::trim).find(|line| !line.is_empty());
    match first_line {
        Some(line) => {
            let shortened: String = line.chars().take(64).collect();
            format!("{prefix} {shortened}")
        }
        None => format!("{prefix} #{fallback_index}"),
    }
}

/// XQB `Key` 是 90 格局面的位流（空格 1 bit，有子 1+4 bit）；这里解码为
/// 红方行棋的规范 FEN。XQB 的 key 已按“走棋方大写”规范化，因此棋盘格子
/// 直接以大写=红方、小写=黑方重建，得到合法的 red-to-move 起始局面。
fn xqb_key_to_fen(key: &[u8]) -> Result<String, String> {
    let mut bit_index = 0usize;
    let mut cells: Vec<Option<char>> = Vec::with_capacity(90);
    for _ in 0..90 {
        let bit = read_bits(key, &mut bit_index, 1)
            .ok_or_else(|| "XQB 局面键长度不足，无法解码 90 格".to_string())?;
        if bit == 0 {
            cells.push(None);
            continue;
        }
        let code = read_bits(key, &mut bit_index, 4)
            .ok_or_else(|| "XQB 局面键在棋子编码处提前结束".to_string())?;
        let ch = match code {
            1 => 'R',
            2 => 'N',
            3 => 'B',
            4 => 'A',
            5 => 'K',
            6 => 'C',
            7 => 'P',
            9 => 'r',
            10 => 'n',
            11 => 'b',
            12 => 'a',
            13 => 'k',
            14 => 'c',
            15 => 'p',
            other => return Err(format!("XQB 局面键含未知棋子编码 {other}")),
        };
        cells.push(Some(ch));
    }
    let mut rows = Vec::with_capacity(10);
    for row in 0..10 {
        let mut line = String::new();
        let mut empty = 0u8;
        for cell in &cells[row * 9..(row + 1) * 9] {
            if let Some(ch) = cell {
                if empty > 0 {
                    line.push((b'0' + empty) as char);
                    empty = 0;
                }
                line.push(*ch);
            } else {
                empty += 1;
            }
        }
        if empty > 0 {
            line.push((b'0' + empty) as char);
        }
        rows.push(line);
    }
    Ok(format!("{} w - - 0 1", rows.join("/")))
}

fn read_bits(bytes: &[u8], bit_index: &mut usize, count: usize) -> Option<u32> {
    let start = *bit_index;
    if start + count > bytes.len() * 8 {
        return None;
    }
    let mut value = 0u32;
    for offset in 0..count {
        let bit_position = start + offset;
        let byte = bytes[bit_position / 8];
        let bit = (byte >> (7 - bit_position % 8)) & 1;
        value = (value << 1) | bit as u32;
    }
    *bit_index = start + count;
    Some(value)
}

fn load_xqb_book(path: &Path) -> Result<Vec<OpeningEntry>, String> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| format!("无法读取 XQB 开局库 {}：{error}", path.display()))?;
    // 可选的 information 表中会标明棋种；只接受象棋（xqb），不误读揭棋/翻翻棋。
    let kind: Option<String> = connection
        .query_row(
            "SELECT value FROM information WHERE name = 'type'",
            [],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten();
    if let Some(kind) = kind {
        if !kind.trim().eq_ignore_ascii_case("xiangqi") {
            return Err(format!(
                "XQB 开局库 {} 的棋种为 '{}'，仅支持 xiangqi（中国象棋）",
                path.display(),
                kind.trim()
            ));
        }
    }
    let mut statement = connection
        .prepare("SELECT Key, Memo FROM book ORDER BY rowid")
        .map_err(|error| {
            format!(
                "{} 不是有效的 XQB 开局库（缺少 book 表）：{error}",
                path.display()
            )
        })?;
    let mut rows = statement
        .query([])
        .map_err(|error| format!("无法读取 XQB 开局库 {}：{error}", path.display()))?;
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    while let Some(row) = rows
        .next()
        .map_err(|error| format!("读取 XQB 开局库 {} 出错：{error}", path.display()))?
    {
        let key_value: SqlValue = row.get(0).unwrap_or(SqlValue::Null);
        let memo_value: SqlValue = row.get(1).unwrap_or(SqlValue::Null);
        let key = match key_value {
            SqlValue::Blob(bytes) => bytes,
            SqlValue::Text(text) => text.into_bytes(),
            _ => continue,
        };
        let Ok(fen) = xqb_key_to_fen(&key) else {
            continue;
        };
        let Ok(position) = XiangqiPosition::from_fen(&fen) else {
            continue;
        };
        let fen = position.to_fen();
        if !seen.insert(fen.clone()) {
            continue;
        }
        let memo = memo_value.as_text_or_blob_text().unwrap_or_default();
        entries.push(OpeningEntry {
            fen,
            label: compact_book_label(&memo, "XQB", entries.len() + 1),
        });
    }
    if entries.is_empty() {
        return Err(format!(
            "XQB 开局库 {} 中没有可解码的象棋局面",
            path.display()
        ));
    }
    Ok(entries)
}

trait SqlValueExt {
    fn as_text_or_blob_text(&self) -> Option<String>;
}

impl SqlValueExt for SqlValue {
    fn as_text_or_blob_text(&self) -> Option<String> {
        match self {
            SqlValue::Text(text) => Some(text.clone()),
            SqlValue::Blob(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
            _ => None,
        }
    }
}

fn obk_piece_index(piece: Piece) -> usize {
    let kind = match piece.kind {
        PieceKind::General => 0,
        PieceKind::Advisor => 1,
        PieceKind::Elephant => 2,
        PieceKind::Horse => 3,
        PieceKind::Rook => 4,
        PieceKind::Cannon => 5,
        PieceKind::Pawn => 6,
    };
    kind + if piece.color == Color::Black { 7 } else { 0 }
}

/// 兵河五四 OBK 的 vkey：vkey = XOR(Zobrist[chess*256+c90_square])，
/// 红方行棋再 XOR 固定常数。c90_square 采用参考实现的坐标码。
fn obk_zobrist(position: &XiangqiPosition) -> u64 {
    let mut key = 0u64;
    for rank in 0..10i8 {
        for file in 0..9i8 {
            let Some(piece) = position.piece_at(square(file, rank)) else {
                continue;
            };
            let chess = obk_piece_index(piece);
            let c90_square = ((12 - rank) as usize) * 16 + 3 + file as usize;
            key ^= obk_zobrist::TABLE[chess * 256 + c90_square];
        }
    }
    if position.side_to_move() == Color::Red {
        key ^= obk_zobrist::PLAYER_RED;
    }
    key
}

fn obk_coordinate_to_square(code: u8) -> Option<u8> {
    // OBK 的 square 字节 = (3+顶行索引)<<4 | (3+列)。行从黑方底线往下数，
    // 而本项目的 rank 从红方底线（rank 0）往黑方数。
    let row = (code >> 4).checked_sub(3)? as i8;
    let file = (code & 0x0f).checked_sub(3)? as i8;
    if row >= 10 || file >= 9 {
        return None;
    }
    Some(square(file, 9 - row))
}

fn obk_vmove_to_move(vmove: i64) -> Option<XiangqiMove> {
    let value = vmove as u64;
    let from = obk_coordinate_to_square(((value >> 8) & 0xff) as u8)?;
    let to = obk_coordinate_to_square((value & 0xff) as u8)?;
    Some(XiangqiMove { from, to })
}

fn sql_value_key_candidates(value: &SqlValue) -> Vec<u64> {
    let mut out = Vec::new();
    match value {
        SqlValue::Integer(value) => out.push(*value as u64),
        SqlValue::Real(value) => {
            // 高位置位的 u64 在 SQLite 中常以“位模式相同的 REAL”保存；也兼容
            // 某些工具把数值本身写成 REAL 的库。
            out.push(value.to_bits());
            if value.is_finite() && *value >= 0.0 && *value <= u64::MAX as f64 {
                let numeric = *value as u64;
                if numeric as f64 == *value {
                    out.push(numeric);
                }
            }
        }
        SqlValue::Text(text) => {
            if let Ok(value) = text.trim().parse::<u64>() {
                out.push(value);
            } else if let Ok(value) = text.trim().parse::<f64>() {
                out.extend(sql_value_key_candidates(&SqlValue::Real(value)));
            }
        }
        SqlValue::Blob(bytes) if bytes.len() == 8 => {
            if let Ok(bytes) = bytes.as_slice().try_into() {
                out.push(u64::from_le_bytes(bytes));
            }
        }
        _ => {}
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn load_obk_book(path: &Path, base_fen: &str) -> Result<Vec<OpeningEntry>, String> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| format!("无法读取 OBK 开局库 {}：{error}", path.display()))?;
    let mut statement = connection
        .prepare("SELECT vkey, vmove, vvalid, vmemo FROM bhobk ORDER BY rowid")
        .map_err(|error| {
            format!(
                "{} 不是有效的 OBK 开局库（缺少 bhobk 表）：{error}",
                path.display()
            )
        })?;
    let mut rows = statement
        .query([])
        .map_err(|error| format!("无法读取 OBK 开局库 {}：{error}", path.display()))?;
    let mut by_key: HashMap<u64, Vec<(Option<XiangqiMove>, String)>> = HashMap::new();
    while let Some(row) = rows
        .next()
        .map_err(|error| format!("读取 OBK 开局库 {} 出错：{error}", path.display()))?
    {
        let key_value: SqlValue = row.get(0).unwrap_or(SqlValue::Null);
        let move_value: SqlValue = row.get(1).unwrap_or(SqlValue::Null);
        let valid_value: SqlValue = row.get(2).unwrap_or(SqlValue::Null);
        let memo_value: SqlValue = row.get(3).unwrap_or(SqlValue::Null);
        if sql_value_flag(&valid_value) == Some(false) {
            continue;
        }
        let Some(vmove) = sql_value_i64(&move_value) else {
            continue;
        };
        let mv = obk_vmove_to_move(vmove);
        let memo = memo_value.as_text_or_blob_text().unwrap_or_default();
        for key in sql_value_key_candidates(&key_value) {
            by_key.entry(key).or_default().push((mv, memo.clone()));
        }
    }
    let root = XiangqiPosition::from_fen(base_fen)
        .map_err(|error| format!("OBK 开局库遍历的起始局面无效：{error}"))?;
    let mut queue = VecDeque::new();
    queue.push_back(root);
    let mut seen = HashSet::new();
    let mut seen_fen = HashSet::new();
    let mut entries = Vec::new();
    while let Some(position) = queue.pop_front() {
        let key = obk_zobrist(&position);
        if !seen.insert(key) {
            continue;
        }
        let Some(rows) = by_key.get(&key) else {
            continue;
        };
        let memo = rows
            .iter()
            .find_map(|(_, memo)| (!memo.trim().is_empty()).then_some(memo.trim()))
            .unwrap_or("");
        let fen = position.to_fen();
        if seen_fen.insert(fen.clone()) {
            entries.push(OpeningEntry {
                fen,
                label: compact_book_label(memo, "OBK", entries.len() + 1),
            });
        }
        for (mv, _) in rows {
            let Some(mv) = mv else {
                continue;
            };
            if let Ok(next) = position.apply_legal(*mv) {
                if !seen.contains(&obk_zobrist(&next)) {
                    queue.push_back(next);
                }
            }
        }
    }
    if entries.is_empty() {
        return Err(format!(
            "OBK 开局库 {} 中没有从起始局面可达的有效记录；可能是加密/不兼容的 OBK，或起始局面不匹配",
            path.display()
        ));
    }
    Ok(entries)
}

/// 读取开局库：按扩展名分发 `.xqb`（XQB）、`.obk`（兵河五四 OBK），
/// 其余按文本开局库解析（FEN / moves 行）。
pub fn load_book(path: &Path, base_fen: &str) -> Result<Vec<OpeningEntry>, String> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match extension.as_str() {
        "xqb" => load_xqb_book(path),
        "obk" => load_obk_book(path, base_fen),
        _ => {
            let text = fs::read_to_string(path)
                .map_err(|error| format!("无法读取开局库 {}：{error}", path.display()))?;
            parse_book(&text)
        }
    }
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// 每盘使用的种子：同一配置与盘号得到相同结果，续赛可复现。
pub fn game_seed(seed: u64, game_number: u32) -> u64 {
    splitmix64(seed ^ (game_number as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
}

/// 从 `base_fen` 随机走 `plies` 个合法半回合。返回 `(FEN, 中文着法列表)`。
pub fn random_opening(
    base_fen: &str,
    plies: u8,
    seed: u64,
) -> Result<(String, Vec<String>), String> {
    let mut board = XiangqiPosition::from_fen(base_fen)?;
    let mut state = seed;
    let mut moves = Vec::new();
    for _ in 0..plies {
        let mut legal = board.legal_moves_for(board.side_to_move());
        if legal.is_empty() {
            break;
        }
        legal.sort_by_key(|mv| (mv.from, mv.to));
        state = splitmix64(state);
        let chosen = legal[(state % legal.len() as u64) as usize];
        let notation = crate::variant::xiangqi::notation::move_notation(&board, chosen);
        board = board
            .apply_legal(chosen)
            .map_err(|error| format!("随机开局着法失败：{error}"))?;
        moves.push(notation);
        // 棋局已终止（无合法着法/被将死）时停止继续走。
        if board.legal_moves_for(board.side_to_move()).is_empty() {
            break;
        }
    }
    Ok((board.to_fen(), moves))
}

/// 为一盘棋生成开局。返回 `(FEN, 说明)`；关闭时原样返回基础 FEN 且说明为 None。
pub fn prepare_opening(
    config: &OpeningConfig,
    base_dir: &Path,
    base_fen: &str,
    game_number: u32,
) -> Result<(String, Option<String>), String> {
    prepare_opening_with_seed_game(config, base_dir, base_fen, game_number, game_number)
}

/// 为并行批次生成开局：`seed_game_number` 取该批第一盘的盘号，让批次内所有
/// 对局共用同一个开局库条目 / 同一个随机种子生成的开局，避免同批对局开局不同
/// 而难以横向比较；顺序模式仍由上面的 `prepare_opening` 使用本盘盘号。
pub fn prepare_opening_with_seed_game(
    config: &OpeningConfig,
    base_dir: &Path,
    base_fen: &str,
    game_number: u32,
    seed_game_number: u32,
) -> Result<(String, Option<String>), String> {
    config.validate()?;
    let shared_batch = seed_game_number != game_number;
    match config.mode {
        OpeningMode::Off => Ok((base_fen.to_string(), None)),
        OpeningMode::Book => {
            let raw = config
                .book_path
                .as_deref()
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .ok_or_else(|| "已选择开局库模式，但未填写开局库文件路径".to_string())?;
            let path = Path::new(raw);
            let path = if path.is_absolute() {
                path.to_path_buf()
            } else {
                base_dir.join(path)
            };
            let book = load_book(&path, base_fen)?;
            let state = game_seed(config.seed, seed_game_number);
            let entry = &book[(state % book.len() as u64) as usize];
            let label = if shared_batch {
                format!("开局库 {}（本批统一）", entry.label)
            } else {
                format!("开局库 {}", entry.label)
            };
            Ok((entry.fen.clone(), Some(label)))
        }
        OpeningMode::Random => {
            let seed = game_seed(config.seed, seed_game_number);
            let (fen, moves) = random_opening(base_fen, config.random_plies, seed)?;
            let mut label = if moves.is_empty() {
                format!("随机开局（{} 步，无可走变化）", config.random_plies)
            } else {
                format!("随机开局（{} 半回合）：{}", moves.len(), moves.join(" "))
            };
            if shared_batch {
                label.push_str("（本批统一）");
            }
            Ok((fen, Some(label)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fen_and_moves_lines_and_reports_bad_lines() {
        let text = "\u{feff}// 注释\n\n\
            rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C5C1/9/RNBAKABNR w - - 0 1 # 标准\n\
            moves h2e2 h9g7 | 中炮对屏风马\n";
        let entries = parse_book(text).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].label, "标准");
        assert_eq!(entries[1].label, "中炮对屏风马");
        let board = XiangqiPosition::from_fen(&entries[1].fen).unwrap();
        assert!(board.piece_at(8 * 9 + 4).is_none()); // 红炮二平五后 e2 空
        assert!(parse_book("not a fen").is_err());
        assert!(parse_book("moves h2e9").is_err());
        assert!(parse_book("  # only comment\n").is_err());
    }

    #[test]
    fn random_opening_is_deterministic_legal_and_varies_by_game() {
        let (a, moves) = random_opening(INITIAL_FEN, 4, 42).unwrap();
        let (b, _) = random_opening(INITIAL_FEN, 4, 42).unwrap();
        assert_eq!(a, b);
        assert_eq!(moves.len(), 4);
        assert!(XiangqiPosition::from_fen(&a).is_ok());
        let (zero, zero_moves) = random_opening(INITIAL_FEN, 0, 42).unwrap();
        assert_eq!(zero, INITIAL_FEN);
        assert!(zero_moves.is_empty());
        let mut distinct = std::collections::HashSet::new();
        for game in 1..=8 {
            let (fen, _) = prepare_opening(
                &OpeningConfig {
                    mode: OpeningMode::Random,
                    random_plies: 4,
                    ..Default::default()
                },
                Path::new("."),
                INITIAL_FEN,
                game,
            )
            .unwrap();
            distinct.insert(fen);
        }
        assert!(distinct.len() >= 2, "随机开局应在不同盘之间变化");
    }

    #[test]
    fn opening_config_validates_and_book_mode_requires_existing_file() {
        let mut cfg = OpeningConfig::default();
        assert_eq!(cfg.mode, OpeningMode::Off);
        assert!(cfg.validate().is_ok());
        cfg.mode = OpeningMode::Book;
        assert!(cfg.validate().is_err());
        cfg.book_path = Some("missing.txt".into());
        assert!(prepare_opening(&cfg, Path::new("."), INITIAL_FEN, 1).is_err());
        cfg.mode = OpeningMode::Random;
        cfg.random_plies = 41;
        assert!(cfg.validate().is_err());
    }

    fn temp_book_path(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!(
            "enginepk-opening-test-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn xqb_keys_decode_to_legal_positions_and_load_from_sqlite() {
        let key1 = hex_bytes("CEB7CEF37AC801E079F7DF7DF00002EBAEBAEB02C004653A56939440");
        let key2 = hex_bytes("CEB7CEF37AC801E3C1F7DF7DF00002EBAEBAEB02C004653A56939440");
        assert_eq!(xqb_key_to_fen(&key1).unwrap(), INITIAL_FEN);
        assert_eq!(
            xqb_key_to_fen(&key2).unwrap(),
            "rnbakabnr/9/1c2c4/p1p1p1p1p/9/9/P1P1P1P1P/1C5C1/9/RNBAKABNR w - - 0 1"
        );
        let path = temp_book_path("sample.xqb");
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
        connection
            .execute(
                "INSERT INTO book (Key, Move, Valid, Memo) VALUES (?1, 38774, 1, NULL)",
                rusqlite::params![key2],
            )
            .unwrap();
        drop(connection);
        let entries = load_book(&path, INITIAL_FEN).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].fen, INITIAL_FEN);
        assert_eq!(entries[0].label, "XQB 中炮");
        assert!(entries[1].label.starts_with("XQB #"));
        assert!(XiangqiPosition::from_fen(&entries[1].fen).is_ok());
        let config = OpeningConfig {
            mode: OpeningMode::Book,
            book_path: Some(path.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let (fen, label) =
            prepare_opening_with_seed_game(&config, Path::new("."), INITIAL_FEN, 2, 1).unwrap();
        let (game1_fen, _) =
            prepare_opening_with_seed_game(&config, Path::new("."), INITIAL_FEN, 1, 1).unwrap();
        assert_eq!(fen, game1_fen);
        assert!(label.unwrap().contains("本批统一"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn obk_zobrist_matches_known_initial_key_and_import_traverses_book() {
        let root = XiangqiPosition::from_fen(INITIAL_FEN).unwrap();
        assert_eq!(obk_zobrist(&root), 7_101_337_512_282_506_414);
        let path = temp_book_path("sample.obk");
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE bhobk (id INTEGER PRIMARY KEY AUTOINCREMENT, vkey, vmove INTEGER, vscore INTEGER, vwin INTEGER, vdraw INTEGER, vlost INTEGER, vvalid INTEGER, vmemo TEXT, vindex INTEGER);",
            )
            .unwrap();
        let code = |sq: u8| -> i64 {
            let row = 9 - (sq / 9) as i64;
            let file = (sq % 9) as i64;
            (3 + row) * 16 + 3 + file
        };
        let vmove = |mv: XiangqiMove| (code(mv.from) << 8) | code(mv.to);
        let mut position = root.clone();
        let moves = ["h2e2", "h9g7", "e2e6"];
        let memos = ["中炮", "屏风马", "巡河炮"];
        let mut fens = vec![position.to_fen()];
        for (index, uci) in moves.iter().enumerate() {
            let mv: XiangqiMove = uci.parse().unwrap();
            let key = obk_zobrist(&position) as i64;
            connection
                .execute(
                    "INSERT INTO bhobk (vkey, vmove, vvalid, vmemo) VALUES (?1, ?2, 1, ?3)",
                    rusqlite::params![key, vmove(mv), memos[index]],
                )
                .unwrap();
            position = position.apply_legal(mv).unwrap();
            fens.push(position.to_fen());
        }
        drop(connection);
        let entries = load_book(&path, INITIAL_FEN).unwrap();
        assert_eq!(entries.len(), 3);
        for (entry, expected) in entries.iter().zip(&fens) {
            assert_eq!(&entry.fen, expected);
        }
        assert_eq!(entries[0].label, "OBK 中炮");
        assert_eq!(entries[1].label, "OBK 屏风马");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn parallel_batch_shares_the_same_random_opening_seed() {
        let cfg = OpeningConfig {
            mode: OpeningMode::Random,
            random_plies: 4,
            seed: 0x1234_5678,
            ..Default::default()
        };
        let (first, first_label) =
            prepare_opening_with_seed_game(&cfg, Path::new("."), INITIAL_FEN, 1, 1).unwrap();
        let (second, second_label) =
            prepare_opening_with_seed_game(&cfg, Path::new("."), INITIAL_FEN, 2, 1).unwrap();
        assert_eq!(first, second, "同一并行批次应使用同一随机种子和同一开局");
        assert!(second_label.unwrap().contains("本批统一"));
        assert!(!first_label.unwrap().contains("本批统一"));
        let (next_batch, _) =
            prepare_opening_with_seed_game(&cfg, Path::new("."), INITIAL_FEN, 3, 3).unwrap();
        let (sequential_game3, _) = prepare_opening(&cfg, Path::new("."), INITIAL_FEN, 3).unwrap();
        assert_eq!(next_batch, sequential_game3);
    }

    fn hex_bytes(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&text[index..index + 2], 16).unwrap())
            .collect()
    }
}
