//! 中国象棋棋种实现。

pub mod board;
pub mod notation;
pub mod record;
pub mod rules;

pub use board::{Piece, PieceKind, XiangqiPosition, INITIAL_FEN};
pub use rules::{classify_cycle, Conduct, CycleReport};

use crate::variant::{
    AppliedMove, Color, GameView, RecordFormat, RecordMeta, RuleSet, Variant, Verdict,
};
use std::str::FromStr;

/// 自然限着在 120 个有效半回合（60 回合）时判和。
pub const CYCLE_LIMIT_PLIES: u16 = rules::NATURAL_LIMIT_PLIES;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct XiangqiMove {
    pub from: u8,
    pub to: u8,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Xiangqi;

impl Variant for Xiangqi {
    type Position = XiangqiPosition;
    type Move = XiangqiMove;

    fn id(&self) -> &'static str {
        "xiangqi"
    }

    fn display_name(&self) -> &'static str {
        "中国象棋"
    }

    fn initial_position(&self) -> Self::Position {
        XiangqiPosition::default()
    }

    fn initial_fen(&self) -> String {
        INITIAL_FEN.to_string()
    }

    fn parse_fen(&self, fen: &str) -> Result<Self::Position, String> {
        XiangqiPosition::from_fen(fen)
    }

    fn position_fen(&self, position: &Self::Position) -> String {
        position.to_fen()
    }

    fn side_to_move(&self, position: &Self::Position) -> Color {
        position.side_to_move
    }

    fn parse_move(&self, position: &Self::Position, text: &str) -> Result<Self::Move, String> {
        let mv = XiangqiMove::from_str(text.trim()).map_err(|e| e.to_string())?;
        if !position.is_legal_for(position.side_to_move, mv) {
            return Err(format!(
                "{}在局面 {} 下不能走 {}",
                position.side_to_move.label_zh(),
                position.to_fen(),
                mv
            ));
        }
        Ok(mv)
    }

    fn move_text(&self, _position: &Self::Position, mv: &Self::Move) -> String {
        mv.to_string()
    }

    fn apply_move(
        &self,
        position: &Self::Position,
        mv: &Self::Move,
    ) -> Result<AppliedMove<Self::Position>, String> {
        let notation = notation::move_notation(position, *mv);
        let captured = position.piece_at(mv.to).is_some();
        let next = position.apply_legal(*mv)?;
        let gives_check = next.is_in_check_for(next.side_to_move);
        Ok(AppliedMove {
            position: next,
            captured,
            gives_check,
            notation,
        })
    }

    fn legal_moves(&self, position: &Self::Position) -> Vec<Self::Move> {
        position.legal_moves_for(position.side_to_move)
    }

    fn judge(
        &self,
        view: GameView<'_, Self::Position, Self::Move>,
        rule: RuleSet,
    ) -> Option<Verdict> {
        rules::judge(view.positions, view.moves, rule)
    }

    fn pv_notation(&self, position: &Self::Position, pv: &[String]) -> Vec<String> {
        let mut board = position.clone();
        let mut out = Vec::new();
        for text in pv {
            let Ok(mv) = self.parse_move(&board, text) else {
                break;
            };
            let Ok(applied) = self.apply_move(&board, &mv) else {
                break;
            };
            out.push(applied.notation);
            board = applied.position;
        }
        out
    }

    fn render_record(
        &self,
        format: RecordFormat,
        meta: &RecordMeta,
        view: GameView<'_, Self::Position, Self::Move>,
    ) -> String {
        match format {
            RecordFormat::Pgn => record::render_pgn(meta, view.positions, view.moves),
            RecordFormat::Txt => record::render_txt(meta, view.positions, view.moves),
            RecordFormat::Json => record::render_json(meta, view.positions, view.moves),
        }
    }

    fn engine_position_command(&self, initial_fen: Option<&str>, moves: &[String]) -> String {
        let mut command = match initial_fen {
            Some(fen) => format!("position fen {fen}"),
            None => "position startpos".to_string(),
        };
        if !moves.is_empty() {
            command.push_str(" moves ");
            command.push_str(&moves.join(" "));
        }
        command
    }
}
