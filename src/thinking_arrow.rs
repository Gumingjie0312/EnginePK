//! 引擎思考箭头：把 UCI 主变的首选着法转换为棋盘上的有向箭头。
//!
//! 这里只做纯数据解析与合法性校验，不依赖界面库；GUI 每帧据此绘制箭头。

use crate::variant::xiangqi::{XiangqiMove, XiangqiPosition};
use std::str::FromStr;

/// 一条从 `from` 指向 `to` 的棋盘箭头（格号与 [`XiangqiPosition`] 一致）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThinkingArrow {
    pub from: u8,
    pub to: u8,
}

impl ThinkingArrow {
    /// 解析一个 UCI/ICCS 坐标（例如 `h2e2`）。不合法或原地不动的着法返回 `None`。
    pub fn from_uci(text: &str) -> Option<Self> {
        let mv = XiangqiMove::from_str(text.trim()).ok()?;
        (mv.from != mv.to).then_some(Self {
            from: mv.from,
            to: mv.to,
        })
    }

    /// 从引擎主变中取第一着，并确认它确实是 `position` 当前行棋方的合法着法。
    ///
    /// 引擎可能在发出 `info` 后马上走子，界面收到时盘面已经变化；本函数会丢弃
    /// 这类过期或非法的首选着，避免在错误的棋子上画箭头。
    pub fn from_pv(pv: &[String], position: &XiangqiPosition) -> Option<Self> {
        let arrow = Self::from_uci(pv.first()?)?;
        arrow.is_legal_in(position).then_some(arrow)
    }

    /// 该箭头是否是 `position` 当前行棋方的合法着法。
    pub fn is_legal_in(self, position: &XiangqiPosition) -> bool {
        let mv = XiangqiMove {
            from: self.from,
            to: self.to,
        };
        position.is_legal_for(position.side_to_move(), mv)
    }

    /// 该箭头对应的 UCI 坐标文本（例如 `h2e2`）。
    pub fn uci(self) -> String {
        XiangqiMove {
            from: self.from,
            to: self.to,
        }
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pv(moves: &[&str]) -> Vec<String> {
        moves.iter().map(|mv| mv.to_string()).collect()
    }

    #[test]
    fn uses_first_move_of_the_principal_variation() {
        let position = XiangqiPosition::default();
        let arrow = ThinkingArrow::from_pv(&pv(&["h2e2", "h9g7"]), &position).unwrap();
        assert_eq!(arrow, ThinkingArrow::from_uci("h2e2").unwrap());
        assert_eq!((arrow.from, arrow.to), (2 * 9 + 7, 2 * 9 + 4));
        assert!(arrow.is_legal_in(&position));
    }

    #[test]
    fn rejects_missing_malformed_null_and_zero_length_moves() {
        let position = XiangqiPosition::default();
        assert_eq!(ThinkingArrow::from_pv(&[], &position), None);
        assert_eq!(ThinkingArrow::from_pv(&pv(&["(none)"]), &position), None);
        assert_eq!(ThinkingArrow::from_pv(&pv(&["0000"]), &position), None);
        assert_eq!(ThinkingArrow::from_pv(&pv(&["h2e9"]), &position), None);
        assert_eq!(ThinkingArrow::from_pv(&pv(&["h2h2"]), &position), None);
        assert_eq!(ThinkingArrow::from_uci(" h2e2 ").unwrap().to, 2 * 9 + 4);
    }

    #[test]
    fn rejects_illegal_or_stale_best_moves() {
        let position = XiangqiPosition::default();
        // 黑方的着法不是当前红方的合法着法。
        assert_eq!(ThinkingArrow::from_pv(&pv(&["h9g7"]), &position), None);
        // 车被自己的兵挡住，不能直接穿过。
        assert_eq!(ThinkingArrow::from_pv(&pv(&["a0a3"]), &position), None);

        // 红炮二平五后，原先的炮位已经空了；旧主变不能继续画在新盘面上。
        let moved = position
            .apply_legal(XiangqiMove::from_str("h2e2").unwrap())
            .unwrap();
        assert_eq!(ThinkingArrow::from_pv(&pv(&["h2e2"]), &moved), None);

        // 轮到黑方时，黑方的合法应着可以正常显示。
        assert!(ThinkingArrow::from_pv(&pv(&["h9g7"]), &moved).is_some());
    }
}
