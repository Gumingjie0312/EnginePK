//! 开局库与随机开局。
//!
//! - `book`：从文本开局库随机抽取一条起始局面（每行一个 FEN，可选 `# 名称` 注释；
//!   也支持 `moves h2e2 h9g7 ...` 从标准初始局面走出的着法序列）。
//! - `random`：从初始局面（或自定义 `initial_fen`）开始，用确定性伪随机数
//!   走出 N 个半回合作为本盘起始局面，让每盘开局不同。

use crate::variant::xiangqi::{XiangqiMove, XiangqiPosition, INITIAL_FEN};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::str::FromStr;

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
    /// 开局库文本文件路径；相对路径以配置文件所在目录为基准。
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

pub fn load_book(path: &Path) -> Result<Vec<OpeningEntry>, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("无法读取开局库 {}：{error}", path.display()))?;
    parse_book(&text)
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
    config.validate()?;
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
            let book = load_book(&path)?;
            let state = game_seed(config.seed, game_number);
            let entry = &book[(state % book.len() as u64) as usize];
            Ok((entry.fen.clone(), Some(format!("开局库 {}", entry.label))))
        }
        OpeningMode::Random => {
            let seed = game_seed(config.seed, game_number);
            let (fen, moves) = random_opening(base_fen, config.random_plies, seed)?;
            let label = if moves.is_empty() {
                format!("随机开局（{} 步，无可走变化）", config.random_plies)
            } else {
                format!("随机开局（{} 半回合）：{}", moves.len(), moves.join(" "))
            };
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
}
