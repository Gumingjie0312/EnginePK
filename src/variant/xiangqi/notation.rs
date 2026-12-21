//! 中文纵线记谱：炮二平五、马8进7、前车进一。

use super::board::{file_of, rank_of, Piece, PieceKind, XiangqiPosition, SQUARES};
use super::XiangqiMove;
use crate::variant::Color;

const CN_NUMBERS: [&str; 9] = ["一", "二", "三", "四", "五", "六", "七", "八", "九"];

fn piece_name(color: Color, kind: PieceKind) -> &'static str {
    match (color, kind) {
        (Color::Red, PieceKind::General) => "帅",
        (Color::Red, PieceKind::Advisor) => "仕",
        (Color::Red, PieceKind::Elephant) => "相",
        (Color::Red, PieceKind::Horse) => "马",
        (Color::Red, PieceKind::Rook) => "车",
        (Color::Red, PieceKind::Cannon) => "炮",
        (Color::Red, PieceKind::Pawn) => "兵",
        (Color::Black, PieceKind::General) => "将",
        (Color::Black, PieceKind::Advisor) => "士",
        (Color::Black, PieceKind::Elephant) => "象",
        (Color::Black, PieceKind::Horse) => "马",
        (Color::Black, PieceKind::Rook) => "车",
        (Color::Black, PieceKind::Cannon) => "炮",
        (Color::Black, PieceKind::Pawn) => "卒",
    }
}

fn side_number(n: u32, color: Color) -> String {
    if color == Color::Red {
        CN_NUMBERS[(n.saturating_sub(1) as usize).min(8)].to_string()
    } else {
        n.to_string()
    }
}

/// 从该方视角看的一条纵线番号：红方自右向左 1..9，黑方自右向左 1..9。
/// 红方右边是 i 列（索引 8），黑方右边是 a 列（索引 0）。
pub fn file_number(file: i8, color: Color) -> u32 {
    match color {
        Color::Red => (9 - file) as u32,
        Color::Black => (file + 1) as u32,
    }
}

pub fn move_notation(position: &XiangqiPosition, mv: XiangqiMove) -> String {
    let Some(piece) = position.piece_at(mv.from) else {
        return mv.to_string();
    };
    let color = piece.color;
    let from_file = file_of(mv.from);
    let from_rank = rank_of(mv.from);
    let to_file = file_of(mv.to);
    let to_rank = rank_of(mv.to);
    let name = piece_name(color, piece.kind);

    // 同纵线同兵种才需要前/后（或前/中/后）消歧。
    let mut same_file: Vec<u8> = (0..SQUARES as u8)
        .filter(|sq| {
            file_of(*sq) == from_file
                && matches!(position.piece_at(*sq), Some(other) if other.color == color && other.kind == piece.kind)
        })
        .collect();
    // 靠近对方底线者为“前”。
    same_file.sort_by(|a, b| {
        let ra = rank_of(*a);
        let rb = rank_of(*b);
        match color {
            Color::Red => rb.cmp(&ra),
            Color::Black => ra.cmp(&rb),
        }
    });

    let lead = if same_file.len() >= 2 {
        let index = same_file.iter().position(|sq| *sq == mv.from).unwrap_or(0);
        let count = same_file.len();
        let prefix = if count == 2 {
            if index == 0 { "前" } else { "后" }.to_string()
        } else if count == 3 {
            ["前", "中", "后"][index].to_string()
        } else if index == 0 {
            "前".to_string()
        } else if index == count - 1 {
            "后".to_string()
        } else {
            side_number(index as u32 + 1, color)
        };
        format!("{prefix}{name}")
    } else {
        format!(
            "{}{}",
            name,
            side_number(file_number(from_file, color), color)
        )
    };

    let action = if from_rank == to_rank {
        format!("平{}", side_number(file_number(to_file, color), color))
    } else {
        let forward = match color {
            Color::Red => to_rank > from_rank,
            Color::Black => to_rank < from_rank,
        };
        let verb = if forward { "进" } else { "退" };
        // 车、炮、兵（卒）、将（帅）直线进退写步数；马、相（象）、仕（士）
        // 斜行进退写到达纵线的番号（如 马8进7、相三进五）。
        let diagonal_piece = matches!(
            piece.kind,
            PieceKind::Horse | PieceKind::Elephant | PieceKind::Advisor
        );
        let number = if diagonal_piece && to_file != from_file {
            file_number(to_file, color)
        } else {
            (to_rank - from_rank).unsigned_abs() as u32
        };
        format!("{verb}{}", side_number(number, color))
    };
    format!("{lead}{action}")
}

#[allow(dead_code)]
pub fn piece_short_name(piece: Piece) -> &'static str {
    piece_name(piece.color, piece.kind)
}

/// 把中文纵线记谱（如“炮二平五”“马8进7”）解析为当前局面下的合法着法。
///
/// 实现方式是枚举当前行棋方的全部合法着法，与 [`move_notation`] 生成的规范记谱
/// 逐一比较——因此“前/后/中”消歧与棋谱导出的写法完全一致；找不到或有歧义时
/// 返回 `None`，不会猜测。
pub fn parse_notation(position: &XiangqiPosition, text: &str) -> Option<XiangqiMove> {
    let text = text.trim().trim_end_matches(['+', '#', '＋', '＃']);
    if text.is_empty() {
        return None;
    }
    let mut found = None;
    for mv in position.legal_moves_for(position.side_to_move()) {
        if move_notation(position, mv) == text {
            if found.is_some() {
                return None;
            }
            found = Some(mv);
        }
    }
    found
}
