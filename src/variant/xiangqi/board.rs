//! 中国象棋盘面、FEN、着法生成与合法性。

use super::XiangqiMove;
use crate::variant::Color;
use std::fmt;
use std::str::FromStr;

pub const FILES: i8 = 9;
pub const RANKS: i8 = 10;
pub const SQUARES: usize = 90;
pub const INITIAL_FEN: &str =
    "rnbakabnr/9/1c5c1/p1p1p1p1p/9/9/P1P1P1P1P/1C5C1/9/RNBAKABNR w - - 0 1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PieceKind {
    General,
    Advisor,
    Elephant,
    Horse,
    Rook,
    Cannon,
    Pawn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Piece {
    pub color: Color,
    pub kind: PieceKind,
}

impl Piece {
    pub fn new(color: Color, kind: PieceKind) -> Self {
        Self { color, kind }
    }

    pub fn from_fen_char(ch: char) -> Option<Self> {
        let color = if ch.is_ascii_uppercase() {
            Color::Red
        } else {
            Color::Black
        };
        let kind = match ch.to_ascii_uppercase() {
            'K' => PieceKind::General,
            'A' => PieceKind::Advisor,
            'B' | 'E' => PieceKind::Elephant,
            'N' | 'H' => PieceKind::Horse,
            'R' => PieceKind::Rook,
            'C' => PieceKind::Cannon,
            'P' => PieceKind::Pawn,
            _ => return None,
        };
        Some(Self { color, kind })
    }

    pub fn fen_char(self) -> char {
        let ch = match self.kind {
            PieceKind::General => 'k',
            PieceKind::Advisor => 'a',
            PieceKind::Elephant => 'b',
            PieceKind::Horse => 'n',
            PieceKind::Rook => 'r',
            PieceKind::Cannon => 'c',
            PieceKind::Pawn => 'p',
        };
        if self.color == Color::Red {
            ch.to_ascii_uppercase()
        } else {
            ch
        }
    }
}

#[inline]
pub fn square(file: i8, rank: i8) -> u8 {
    (rank * FILES + file) as u8
}

#[inline]
pub fn file_of(sq: u8) -> i8 {
    (sq % 9) as i8
}

#[inline]
pub fn rank_of(sq: u8) -> i8 {
    (sq / 9) as i8
}

#[inline]
pub fn on_board(file: i8, rank: i8) -> bool {
    (0..FILES).contains(&file) && (0..RANKS).contains(&rank)
}

#[inline]
pub fn in_palace(color: Color, file: i8, rank: i8) -> bool {
    (3..=5).contains(&file)
        && match color {
            Color::Red => (0..=2).contains(&rank),
            Color::Black => (7..=9).contains(&rank),
        }
}

/// 是否已过河（以该棋子自己的方向为准）。
#[inline]
pub fn crossed_river(color: Color, rank: i8) -> bool {
    match color {
        Color::Red => rank >= 5,
        Color::Black => rank <= 4,
    }
}

/// 完整局面。`rule60` 与 `check_counts` 是按自然限着规则维护的计数；
/// 重复局面判定只看盘面与行棋方（见 [`Self::same_position`]）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XiangqiPosition {
    pub(crate) board: [Option<Piece>; SQUARES],
    pub(crate) side_to_move: Color,
    /// 自然限着计数（0..=120，达到 120 判和）。
    pub rule60: u16,
    /// 自上次吃子以来双方各自将军的步数。
    pub check_counts: [u16; 2],
    pub fullmove: u32,
}

impl Default for XiangqiPosition {
    fn default() -> Self {
        Self::from_fen(INITIAL_FEN).expect("内置初始 FEN 必须有效")
    }
}

impl fmt::Display for XiangqiPosition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_fen())
    }
}

impl XiangqiPosition {
    pub fn from_fen(fen: &str) -> Result<Self, String> {
        let fields: Vec<&str> = fen.split_whitespace().collect();
        if fields.len() < 2 {
            return Err("FEN 至少需要盘面和行棋方两个字段".into());
        }
        let rows: Vec<&str> = fields[0].split('/').collect();
        if rows.len() != 10 {
            return Err(format!("FEN 应有 10 行，实际为 {} 行", rows.len()));
        }

        let mut board = [None; SQUARES];
        let mut counts = [[0u8; 7]; 2];
        for (row_index, row) in rows.iter().enumerate() {
            let rank = 9 - row_index as i8;
            let mut file = 0i8;
            for ch in row.chars() {
                if ch.is_ascii_digit() {
                    let skip = ch.to_digit(10).unwrap_or(0) as i8;
                    if skip == 0 {
                        return Err("FEN 中的空格数无效".into());
                    }
                    file += skip;
                } else {
                    let piece =
                        Piece::from_fen_char(ch).ok_or_else(|| format!("FEN 含未知棋子 '{ch}'"))?;
                    if !(0..FILES).contains(&file) {
                        return Err(format!("FEN 第 {} 行超出 9 列", 10 - rank));
                    }
                    if !valid_piece_square(piece, file, rank) {
                        return Err(format!(
                            "FEN 中 {:?}{:?} 位于非法位置 {}{}",
                            piece.color,
                            piece.kind,
                            (b'a' + file as u8) as char,
                            rank
                        ));
                    }
                    board[square(file, rank) as usize] = Some(piece);
                    counts[piece.color.index()][piece_kind_index(piece.kind)] += 1;
                    file += 1;
                }
                if file > FILES {
                    return Err(format!("FEN 第 {} 行宽超过 9 列", 10 - rank));
                }
            }
            if file != FILES {
                return Err(format!("FEN 第 {} 行宽不是 9 列", 10 - rank));
            }
        }

        for color in [Color::Red, Color::Black] {
            let c = counts[color.index()];
            if c[0] != 1 {
                return Err(format!("{}必须恰有一个将/帅", color.label_zh()));
            }
            if c[1] > 2 || c[2] > 2 || c[3] > 2 || c[4] > 2 || c[5] > 2 || c[6] > 5 {
                return Err(format!("{}的棋子数量超过初始上限", color.label_zh()));
            }
        }

        let side_to_move = match fields[1] {
            "w" | "r" | "R" => Color::Red,
            "b" | "B" => Color::Black,
            other => return Err(format!("FEN 行棋方必须为 w 或 b，实际为 '{other}'")),
        };
        let rule60 = fields
            .get(4)
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        let fullmove = fields
            .get(5)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1)
            .max(1);

        Ok(Self {
            board,
            side_to_move,
            rule60,
            check_counts: [0, 0],
            fullmove,
        })
    }

    pub fn to_fen(&self) -> String {
        let mut placement = String::new();
        for rank in (0..RANKS).rev() {
            let mut empty = 0;
            for file in 0..FILES {
                match self.board[square(file, rank) as usize] {
                    Some(piece) => {
                        if empty > 0 {
                            placement.push(char::from_digit(empty, 10).unwrap());
                            empty = 0;
                        }
                        placement.push(piece.fen_char());
                    }
                    None => empty += 1,
                }
            }
            if empty > 0 {
                placement.push(char::from_digit(empty, 10).unwrap());
            }
            if rank > 0 {
                placement.push('/');
            }
        }
        format!(
            "{} {} - - {} {}",
            placement,
            if self.side_to_move == Color::Red {
                'w'
            } else {
                'b'
            },
            self.rule60,
            self.fullmove
        )
    }

    pub fn piece_at(&self, sq: u8) -> Option<Piece> {
        self.board.get(sq as usize).copied().flatten()
    }

    pub fn side_to_move(&self) -> Color {
        self.side_to_move
    }

    /// 仅比较盘面与行棋方，用于重复局面。
    pub fn same_position(&self, other: &Self) -> bool {
        self.side_to_move == other.side_to_move && self.board == other.board
    }

    pub fn find_general(&self, color: Color) -> Option<u8> {
        self.board.iter().position(|cell| {
            matches!(cell, Some(piece) if piece.color == color && piece.kind == PieceKind::General)
        }).map(|i| i as u8)
    }

    /// 伪合法着生成：形状、阻挡、吃子与将帅照面由后续合法性过滤处理。
    pub fn pseudo_moves_for(&self, color: Color) -> Vec<XiangqiMove> {
        let mut moves = Vec::new();
        for from in 0..SQUARES as u8 {
            let Some(piece) = self.board[from as usize] else {
                continue;
            };
            if piece.color != color {
                continue;
            }
            let file = file_of(from);
            let rank = rank_of(from);
            match piece.kind {
                PieceKind::General => {
                    for (df, dr) in [(0, 1), (0, -1), (1, 0), (-1, 0)] {
                        let (nf, nr) = (file + df, rank + dr);
                        if in_palace(color, nf, nr) {
                            self.push_if_available(&mut moves, from, nf, nr, color);
                        }
                    }
                }
                PieceKind::Advisor => {
                    for (df, dr) in [(1, 1), (1, -1), (-1, 1), (-1, -1)] {
                        let (nf, nr) = (file + df, rank + dr);
                        if in_palace(color, nf, nr) {
                            self.push_if_available(&mut moves, from, nf, nr, color);
                        }
                    }
                }
                PieceKind::Elephant => {
                    for (df, dr) in [(2, 2), (2, -2), (-2, 2), (-2, -2)] {
                        let (nf, nr) = (file + df, rank + dr);
                        if !on_board(nf, nr) || crossed_river(color, nr) {
                            continue;
                        }
                        let eye = square(file + df / 2, rank + dr / 2);
                        if self.board[eye as usize].is_none() {
                            self.push_if_available(&mut moves, from, nf, nr, color);
                        }
                    }
                }
                PieceKind::Horse => {
                    for (df, dr, lf, lr) in [
                        (2, 1, 1, 0),
                        (2, -1, 1, 0),
                        (-2, 1, -1, 0),
                        (-2, -1, -1, 0),
                        (1, 2, 0, 1),
                        (-1, 2, 0, 1),
                        (1, -2, 0, -1),
                        (-1, -2, 0, -1),
                    ] {
                        let (nf, nr) = (file + df, rank + dr);
                        if !on_board(nf, nr) {
                            continue;
                        }
                        let leg = square(file + lf, rank + lr);
                        // 马腿必然在盘内，因为目标点在盘内。
                        if self.board[leg as usize].is_none() {
                            self.push_if_available(&mut moves, from, nf, nr, color);
                        }
                    }
                }
                PieceKind::Rook => {
                    for (df, dr) in [(0, 1), (0, -1), (1, 0), (-1, 0)] {
                        let (mut nf, mut nr) = (file + df, rank + dr);
                        while on_board(nf, nr) {
                            let target = square(nf, nr);
                            match self.board[target as usize] {
                                None => moves.push(XiangqiMove { from, to: target }),
                                Some(other) => {
                                    if other.color != color {
                                        moves.push(XiangqiMove { from, to: target });
                                    }
                                    break;
                                }
                            }
                            nf += df;
                            nr += dr;
                        }
                    }
                }
                PieceKind::Cannon => {
                    for (df, dr) in [(0, 1), (0, -1), (1, 0), (-1, 0)] {
                        let (mut nf, mut nr) = (file + df, rank + dr);
                        let mut found_screen = false;
                        while on_board(nf, nr) {
                            let target = square(nf, nr);
                            match self.board[target as usize] {
                                None => {
                                    if !found_screen {
                                        moves.push(XiangqiMove { from, to: target });
                                    }
                                }
                                Some(other) => {
                                    if !found_screen {
                                        found_screen = true;
                                    } else {
                                        if other.color != color {
                                            moves.push(XiangqiMove { from, to: target });
                                        }
                                        break;
                                    }
                                }
                            }
                            nf += df;
                            nr += dr;
                        }
                    }
                }
                PieceKind::Pawn => {
                    let forward = if color == Color::Red { 1 } else { -1 };
                    let nr = rank + forward;
                    if on_board(file, nr) {
                        self.push_if_available(&mut moves, from, file, nr, color);
                    }
                    if crossed_river(color, rank) {
                        for df in [-1, 1] {
                            let nf = file + df;
                            if on_board(nf, rank) {
                                self.push_if_available(&mut moves, from, nf, rank, color);
                            }
                        }
                    }
                }
            }
        }
        moves
    }

    fn push_if_available(
        &self,
        moves: &mut Vec<XiangqiMove>,
        from: u8,
        file: i8,
        rank: i8,
        color: Color,
    ) {
        let to = square(file, rank);
        if self.board[to as usize].map_or(true, |piece| piece.color != color) {
            moves.push(XiangqiMove { from, to });
        }
    }

    /// 某方是否正被将军（含将帅照面）。
    pub fn is_in_check_for(&self, color: Color) -> bool {
        let Some(king_sq) = self.find_general(color) else {
            return true;
        };
        let enemy = color.opposite();
        for mv in self.pseudo_moves_for(enemy) {
            if mv.to == king_sq {
                return true;
            }
        }
        // 将帅照面属于将军。伪着生成不会让将帅飞出九宫，这里单独检查。
        if let Some(enemy_king_sq) = self.find_general(enemy) {
            let file = file_of(king_sq);
            if file_of(enemy_king_sq) == file {
                let low = rank_of(king_sq).min(rank_of(enemy_king_sq)) + 1;
                let high = rank_of(king_sq).max(rank_of(enemy_king_sq));
                if (low..high).all(|rank| self.board[square(file, rank) as usize].is_none()) {
                    return true;
                }
            }
        }
        false
    }

    /// 指定颜色（不必等于当前行棋方）的全部合法着。
    pub fn legal_moves_for(&self, color: Color) -> Vec<XiangqiMove> {
        self.pseudo_moves_for(color)
            .into_iter()
            .filter(|mv| self.is_legal_for(color, *mv))
            .collect()
    }

    pub fn is_legal_for(&self, color: Color, mv: XiangqiMove) -> bool {
        let Some(piece) = self.piece_at(mv.from) else {
            return false;
        };
        if piece.color != color || mv.from == mv.to {
            return false;
        }
        // 先检查基本走法形状，再模拟落子。这样无需假设 mv 来自伪着生成。
        if !self.pseudo_moves_for(color).contains(&mv) {
            return false;
        }
        let mut board = self.board;
        board[mv.to as usize] = board[mv.from as usize].take();
        let next = XiangqiPosition {
            board,
            side_to_move: color.opposite(),
            rule60: self.rule60,
            check_counts: self.check_counts,
            fullmove: self.fullmove,
        };
        !next.is_in_check_for(color)
    }

    /// 验证过的着法应用，维护时间/自然限着计数与回合数。
    pub fn apply_legal(&self, mv: XiangqiMove) -> Result<XiangqiPosition, String> {
        let mover = self.side_to_move;
        if !self.is_legal_for(mover, mv) {
            return Err(format!("非法着法 {mv}"));
        }
        let was_in_check = self.is_in_check_for(mover);
        let captured = self.piece_at(mv.to).is_some();
        let mut board = self.board;
        board[mv.to as usize] = board[mv.from as usize].take();
        let next_side = mover.opposite();
        let mut next = XiangqiPosition {
            board,
            side_to_move: next_side,
            rule60: self.rule60,
            check_counts: self.check_counts,
            fullmove: self.fullmove,
        };
        let gives_check = next.is_in_check_for(next_side);
        if captured {
            next.rule60 = 0;
            next.check_counts = [0, 0];
        } else {
            let us = mover.index();
            let them = next_side.index();
            if gives_check {
                next.check_counts[us] = next.check_counts[us].saturating_add(1);
            }
            // 与皮卡鱼的 rule60 约定一致：每方超过 10 次将军的部分，
            // 以及对应的应将步，不计入 60 回合自然限着。
            let count_this_ply = if !gives_check || next.check_counts[us] <= 10 {
                !(self.check_counts[them] > 10 && was_in_check)
            } else {
                false
            };
            if count_this_ply {
                next.rule60 = next.rule60.saturating_add(1);
            }
        }
        if mover == Color::Black {
            next.fullmove = next.fullmove.saturating_add(1);
        }
        Ok(next)
    }
}

fn piece_kind_index(kind: PieceKind) -> usize {
    match kind {
        PieceKind::General => 0,
        PieceKind::Advisor => 1,
        PieceKind::Elephant => 2,
        PieceKind::Horse => 3,
        PieceKind::Rook => 4,
        PieceKind::Cannon => 5,
        PieceKind::Pawn => 6,
    }
}

fn valid_piece_square(piece: Piece, file: i8, rank: i8) -> bool {
    match piece.kind {
        PieceKind::General | PieceKind::Advisor => in_palace(piece.color, file, rank),
        PieceKind::Elephant => !crossed_river(piece.color, rank),
        PieceKind::Pawn => match piece.color {
            Color::Red => rank >= 3,
            Color::Black => rank <= 6,
        },
        _ => true,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveParseError(pub String);

impl fmt::Display for MoveParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MoveParseError {}

impl FromStr for XiangqiMove {
    type Err = MoveParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bytes = text.trim().as_bytes();
        if bytes.len() != 4
            || !(b'a'..=b'i').contains(&bytes[0])
            || !(b'0'..=b'9').contains(&bytes[1])
            || !(b'a'..=b'i').contains(&bytes[2])
            || !(b'0'..=b'9').contains(&bytes[3])
        {
            return Err(MoveParseError(format!(
                "走法 '{text}' 不是 ICCS/UCI 坐标（例如 h2e2）"
            )));
        }
        let from = square((bytes[0] - b'a') as i8, (bytes[1] - b'0') as i8);
        let to = square((bytes[2] - b'a') as i8, (bytes[3] - b'0') as i8);
        Ok(XiangqiMove { from, to })
    }
}

impl fmt::Display for XiangqiMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}{}{}",
            (b'a' + file_of(self.from) as u8) as char,
            rank_of(self.from),
            (b'a' + file_of(self.to) as u8) as char,
            rank_of(self.to)
        )
    }
}
