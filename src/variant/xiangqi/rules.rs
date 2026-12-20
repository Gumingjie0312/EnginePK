//! 可程序化的对局裁决：将死/困毙、长将/长捉、三次重复、自然限着、子力不足。
//!
//! 这是对战软件使用的**简化规则**，不是对《象棋竞赛规则》或《世界象棋规则》
//! 全部棋例的逐条实现。具体边界见仓库 README 的“棋规说明”。

use super::board::{crossed_river, file_of, rank_of, square, PieceKind, XiangqiPosition, SQUARES};
use super::XiangqiMove;
use crate::variant::{Color, EndReason, RuleSet, Verdict};
use std::collections::HashSet;

pub const NATURAL_LIMIT_PLIES: u16 = 120;

/// 中规（简化）对单步的分类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conduct {
    None,
    Chase,
    CheckAndChase,
    Check,
}

impl Conduct {
    pub fn severity(self) -> u8 {
        match self {
            Conduct::None => 0,
            Conduct::Chase => 1,
            Conduct::Check | Conduct::CheckAndChase => 2,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Conduct::None => "闲",
            Conduct::Chase => "长捉",
            Conduct::CheckAndChase => "一将一捉 / 将捉循环",
            Conduct::Check => "长将",
        }
    }
}

/// 亚规（简化）对单方循环着法的分类：只处罚纯长将或长捉同一子。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsiaFinding {
    None,
    ChaseSameTarget,
    Check,
}

impl AsiaFinding {
    pub fn severity(self) -> u8 {
        match self {
            AsiaFinding::None => 0,
            AsiaFinding::ChaseSameTarget => 1,
            AsiaFinding::Check => 2,
        }
    }
}

#[derive(Clone, Debug)]
struct PlyClass {
    check: bool,
    /// 走后形成的、按简化定义属于“捉”的目标格（目标棋子的位置）。
    chase_targets: Vec<u8>,
    /// 形成“捉”的己方攻击子格子（用于天天象棋规则的“一子/多子”计数）。
    chase_attackers: Vec<u8>,
    /// 走后正在将军的己方棋子格子（同一回合多子同时将军时可能有多个）。
    checkers: Vec<u8>,
}

#[derive(Clone, Debug)]
struct CyclePly {
    check: bool,
    has_chase: bool,
    /// 走后被“捉”的棋子的稳定编号；编号在循环起点按棋子分配。
    victim_ids: Vec<u32>,
}

/// 一个循环的可观察裁决报告，测试与调试可直接读取。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CycleReport {
    pub red: Conduct,
    pub black: Conduct,
    pub asia_red: AsiaFinding,
    pub asia_black: AsiaFinding,
    pub plies: usize,
}

fn chase_rank(kind: PieceKind) -> u8 {
    match kind {
        PieceKind::Rook => 3,
        PieceKind::Horse | PieceKind::Cannon => 2,
        PieceKind::General => 4,
        _ => 1,
    }
}

fn is_protected(after: &XiangqiPosition, mover: Color, capture: XiangqiMove) -> bool {
    let defender = mover.opposite();
    let Some(capturing_piece) = after.piece_at(capture.from) else {
        return true;
    };
    if capturing_piece.color != mover {
        return true;
    }
    let mut board = after.board;
    board[capture.to as usize] = board[capture.from as usize].take();
    let recapture_position = XiangqiPosition {
        board,
        side_to_move: defender,
        rule60: after.rule60,
        check_counts: after.check_counts,
        fullmove: after.fullmove,
    };
    recapture_position
        .legal_moves_for(defender)
        .iter()
        .any(|reply| reply.to == capture.to)
}

/// 分类循环中的一步。`before` 必须是走子方行棋的局面，`after` 是实际走后局面。
fn classify_ply(before: &XiangqiPosition, after: &XiangqiPosition, mv: XiangqiMove) -> PlyClass {
    let mover = before.side_to_move;
    let opponent = mover.opposite();
    let check = after.is_in_check_for(opponent);
    let before_legal = before.legal_moves_for(mover);
    let after_legal = after.legal_moves_for(mover);
    let mut chase_targets = Vec::new();
    let mut chase_attackers = Vec::new();

    for attacking_sq in 0..SQUARES as u8 {
        let Some(attacker) = after.piece_at(attacking_sq) else {
            continue;
        };
        if attacker.color != mover || matches!(attacker.kind, PieceKind::General | PieceKind::Pawn)
        {
            continue;
        }
        let old_sq = if attacking_sq == mv.to {
            mv.from
        } else {
            attacking_sq
        };
        let attacked_before: HashSet<u8> = before_legal
            .iter()
            .filter(|old_move| old_move.from == old_sq)
            .map(|old_move| old_move.to)
            .collect();

        for capture in after_legal
            .iter()
            .filter(|m| m.from == attacking_sq && after.piece_at(m.to).is_some())
        {
            let Some(target) = after.piece_at(capture.to) else {
                continue;
            };
            if target.color != opponent {
                continue;
            }
            // 上一着已经能吃到这个格子的棋子，本着一对一不构成“新捉”。
            if attacked_before.contains(&capture.to) {
                continue;
            }
            if target.kind == PieceKind::General {
                continue;
            }
            if target.kind == PieceKind::Pawn && !crossed_river(target.color, rank_of(capture.to)) {
                continue;
            }
            let cheaper_attacker = chase_rank(attacker.kind) < chase_rank(target.kind);
            if cheaper_attacker || !is_protected(after, mover, *capture) {
                chase_targets.push(capture.to);
                chase_attackers.push(attacking_sq);
            }
        }
    }
    chase_targets.sort_unstable();
    chase_targets.dedup();
    chase_attackers.sort_unstable();
    chase_attackers.dedup();
    let checkers = if check {
        checking_squares(after, mover, opponent)
    } else {
        Vec::new()
    };
    PlyClass {
        check,
        chase_targets,
        chase_attackers,
        checkers,
    }
}

/// 返回走后对 `victim` 形成将军的全部 `attacker` 棋子格子（含将帅照面）。
fn checking_squares(after: &XiangqiPosition, attacker: Color, victim: Color) -> Vec<u8> {
    let Some(king_sq) = after.find_general(victim) else {
        return Vec::new();
    };
    let mut squares: Vec<u8> = after
        .pseudo_moves_for(attacker)
        .into_iter()
        .filter(|mv| mv.to == king_sq)
        .map(|mv| mv.from)
        .collect();
    if let Some(attacker_king) = after.find_general(attacker) {
        if file_of(attacker_king) == file_of(king_sq) {
            let low = rank_of(attacker_king).min(rank_of(king_sq)) + 1;
            let high = rank_of(attacker_king).max(rank_of(king_sq));
            if (low..high)
                .all(|rank| after.board[square(file_of(king_sq), rank) as usize].is_none())
            {
                squares.push(attacker_king);
            }
        }
    }
    squares.sort_unstable();
    squares.dedup();
    squares
}

fn china_conduct(plies: &[&CyclePly]) -> Conduct {
    if plies.is_empty() {
        return Conduct::None;
    }
    if plies.iter().all(|p| p.check) {
        return Conduct::Check;
    }
    if plies.iter().all(|p| p.check || p.has_chase) {
        if plies.iter().any(|p| p.check) {
            Conduct::CheckAndChase
        } else {
            Conduct::Chase
        }
    } else {
        Conduct::None
    }
}

fn asia_finding(plies: &[&CyclePly]) -> AsiaFinding {
    if plies.is_empty() {
        return AsiaFinding::None;
    }
    if plies.iter().all(|p| p.check) {
        return AsiaFinding::Check;
    }
    // 亚规简化：只有“每一步都捉、不将军、且每一步都捉到同一个棋子”
    // 才属于单方长捉同一子。一将一捉属于允许着法。
    if plies.iter().any(|p| p.check) || plies.iter().any(|p| p.victim_ids.is_empty()) {
        return AsiaFinding::None;
    }
    let mut common: HashSet<u32> = plies[0].victim_ids.iter().copied().collect();
    for ply in plies.iter().skip(1) {
        let next: HashSet<u32> = ply.victim_ids.iter().copied().collect();
        common.retain(|id| next.contains(id));
    }
    if common.is_empty() {
        AsiaFinding::None
    } else {
        AsiaFinding::ChaseSameTarget
    }
}

/// 分类 `[from, to)` 这段回到原局面的循环。`positions.len() == moves.len() + 1`。
pub fn classify_cycle(
    positions: &[XiangqiPosition],
    moves: &[XiangqiMove],
    from: usize,
    to: usize,
) -> CycleReport {
    debug_assert!(positions.len() == moves.len() + 1);
    debug_assert!(from < to && to <= moves.len());
    let mut piece_ids = [0u32; SQUARES];
    let mut next_id = 1u32;
    for sq in 0..SQUARES {
        if positions[from].board[sq].is_some() {
            piece_ids[sq] = next_id;
            next_id += 1;
        }
    }

    let mut red_plies = Vec::new();
    let mut black_plies = Vec::new();
    for ply_index in from..to {
        let before = &positions[ply_index];
        let after = &positions[ply_index + 1];
        let mv = moves[ply_index];
        let class = classify_ply(before, after, mv);
        let victim_ids = class
            .chase_targets
            .iter()
            .filter_map(|sq| {
                let id = piece_ids[*sq as usize];
                (id != 0).then_some(id)
            })
            .collect::<Vec<_>>();
        let entry = CyclePly {
            check: class.check,
            has_chase: !class.chase_targets.is_empty(),
            victim_ids,
        };
        if before.side_to_move == Color::Red {
            red_plies.push(entry);
        } else {
            black_plies.push(entry);
        }
        // 循环中若有吃子就不可能回到同一盘面；仍按常规移动棋子编号，
        // 让分类函数对任意输入都保持确定性。
        if mv.from != mv.to {
            piece_ids[mv.to as usize] = piece_ids[mv.from as usize];
            piece_ids[mv.from as usize] = 0;
        }
    }
    let red_refs: Vec<&CyclePly> = red_plies.iter().collect();
    let black_refs: Vec<&CyclePly> = black_plies.iter().collect();
    CycleReport {
        red: china_conduct(&red_refs),
        black: china_conduct(&black_refs),
        asia_red: asia_finding(&red_refs),
        asia_black: asia_finding(&black_refs),
        plies: to - from,
    }
}

/// 双方都只剩将/帅、仕/士、相/象时，不存在将死对方的可能。
fn is_dead_position(position: &XiangqiPosition) -> bool {
    !position.board.iter().flatten().any(|piece| {
        matches!(
            piece.kind,
            PieceKind::Rook | PieceKind::Horse | PieceKind::Cannon | PieceKind::Pawn
        )
    })
}

// ───────────────────────── 天天象棋规则（简化） ─────────────────────────
//
// 参考天天象棋官方棋规页面（“以判和及提示强制变招两大原则”）：
//   · 一方一子长将只允许 6 回合，两子 12，三子及以上 18（过程中吃子重算）；
//   · 一方一子或多子长捉同一子只允许 6 回合；
//   · 一方一子连续将/捉交替只允许 12 回合，一子以上交替 18 回合；
//   · 双方互相长将满 6 次判和，双方互相长捉同一子满 6 次判和；
//   · 一方长将另一方长捉时，长将方禁招；
//   · 非将非捉局面重复 5 次判和；无进攻子力、60 回合自然限着、总 400 步判和。
// 这里实现的是可自动执行的简化版本：不实现“提示强制变招”的交互提示，
// 到达上限后继续循环的直接判负；不包含“应将产生的捉”等全部平台细节。

const TIAN_TIAN_TOTAL_PLIES: usize = 400;
const TIAN_TIAN_SINGLE_CHASE_ROUNDS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TtKind {
    None,
    PureCheck,
    PureChaseSame,
    AlternateCheckChase,
}

#[derive(Clone, Debug)]
struct TtPattern {
    kind: TtKind,
    /// 当前连续序列中该方的着法数（不是半回合总数）。
    moves: usize,
    /// 允许的着法数；超过即需变招（单方继续即判负）。
    allowed: usize,
}

impl TtPattern {
    fn none() -> Self {
        Self {
            kind: TtKind::None,
            moves: 0,
            allowed: 0,
        }
    }

    fn exceeded(&self) -> bool {
        self.kind != TtKind::None && self.moves > self.allowed
    }

    fn reason(&self) -> EndReason {
        match self.kind {
            TtKind::PureCheck => EndReason::PerpetualCheck,
            TtKind::PureChaseSame => EndReason::PerpetualChase,
            TtKind::AlternateCheckChase => EndReason::CycleViolation,
            TtKind::None => EndReason::CycleViolation,
        }
    }
}

#[derive(Clone, Debug)]
struct TtMove {
    check: bool,
    chase: bool,
    victim_ids: Vec<u32>,
    actor_ids: Vec<u32>,
}

fn tt_analyze(newest_first: &[TtMove]) -> TtPattern {
    // 只取从当前向前连续的“将/捉/将捉同时”着法；一步闲棋打断序列。
    // 将军和捉同时出现时优先算将军（清空捉计数，但交替计数继续）。
    let mut prefix: Vec<&TtMove> = Vec::new();
    for mv in newest_first {
        if !mv.check && !mv.chase {
            break;
        }
        prefix.push(mv);
    }
    if prefix.is_empty() {
        return TtPattern::none();
    }
    let moves = prefix.len();
    let checks = prefix.iter().filter(|mv| mv.check).count();
    let chases = prefix.iter().filter(|mv| mv.chase).count();
    let mut actors: HashSet<u32> = HashSet::new();
    for mv in &prefix {
        actors.extend(mv.actor_ids.iter().copied());
    }
    let actor_count = actors.len();
    if chases == 0 {
        let allowed = TIAN_TIAN_SINGLE_CHASE_ROUNDS * actor_count.clamp(1, 3);
        return TtPattern {
            kind: TtKind::PureCheck,
            moves,
            allowed,
        };
    }
    if checks == 0 {
        // 长捉必须始终捉同一枚棋子；连续分捉不同子时前面的被捉计数清空，
        // 视为允许招法（不是长捉）。
        let mut common: HashSet<u32> = prefix[0].victim_ids.iter().copied().collect();
        for mv in prefix.iter().skip(1) {
            common.retain(|id| mv.victim_ids.contains(id));
        }
        if common.is_empty() {
            return TtPattern::none();
        }
        return TtPattern {
            kind: TtKind::PureChaseSame,
            moves,
            allowed: TIAN_TIAN_SINGLE_CHASE_ROUNDS,
        };
    }
    // 一子交替将/捉：12 回合；一子以上交替：18 回合。
    TtPattern {
        kind: TtKind::AlternateCheckChase,
        moves,
        allowed: if actor_count <= 1 { 12 } else { 18 },
    }
}

/// 从当前局面向前扫描直到最近一次吃子，统计双方当前连续的将/捉模式。
fn tian_tian_patterns(
    positions: &[XiangqiPosition],
    moves: &[XiangqiMove],
) -> (TtPattern, TtPattern) {
    let Some(last) = positions.last() else {
        return (TtPattern::none(), TtPattern::none());
    };
    // 给当前局面的每枚棋子一个稳定编号，然后沿历史倒推移动棋子编号。
    // 编号只用于在“长捉”里识别是否是同一枚被捉棋子。
    let mut ids = [0u32; SQUARES];
    let mut id = 1u32;
    for sq in 0..SQUARES {
        if last.board[sq].is_some() {
            ids[sq] = id;
            id += 1;
        }
    }
    let mut history: [Vec<TtMove>; 2] = [Vec::new(), Vec::new()];
    for index in (0..moves.len()).rev() {
        let before = &positions[index];
        let after = &positions[index + 1];
        let mv = moves[index];
        // 吃子之后重新计数：只统计最近一次吃子之后的连续将/捉。
        if before.piece_at(mv.to).is_some() {
            break;
        }
        let class = classify_ply(before, after, mv);
        let mover = before.side_to_move;
        let chase = !class.check && !class.chase_targets.is_empty();
        let mut actor_ids = Vec::new();
        let mut victim_ids = Vec::new();
        if class.check {
            actor_ids.extend(class.checkers.iter().filter_map(|sq| {
                let id = ids[*sq as usize];
                (id != 0).then_some(id)
            }));
        } else if chase {
            actor_ids.extend(class.chase_attackers.iter().filter_map(|sq| {
                let id = ids[*sq as usize];
                (id != 0).then_some(id)
            }));
            victim_ids.extend(class.chase_targets.iter().filter_map(|sq| {
                let id = ids[*sq as usize];
                (id != 0).then_some(id)
            }));
        }
        history[mover.index()].push(TtMove {
            check: class.check,
            chase,
            victim_ids,
            actor_ids,
        });
        // 把编号沿这步非吃子移动倒推回走前。
        ids[mv.from as usize] = ids[mv.to as usize];
        ids[mv.to as usize] = 0;
    }
    (tt_analyze(&history[0]), tt_analyze(&history[1]))
}

fn judge_tian_tian(
    positions: &[XiangqiPosition],
    moves: &[XiangqiMove],
    occurrences: usize,
    previous: Option<usize>,
) -> Option<Verdict> {
    let last_index = positions.len().saturating_sub(1);
    // 非将、非应将、非捉、非应捉的纯闲着循环：同一局面第 5 次出现判和。
    if occurrences >= 5 {
        if let Some(prev) = previous {
            let quiet = (prev..last_index).all(|i| {
                let class = classify_ply(&positions[i], &positions[i + 1], moves[i]);
                !class.check && class.chase_targets.is_empty()
            });
            if quiet {
                return Some(Verdict::Draw {
                    reason: EndReason::FivefoldRepetition,
                });
            }
        }
    }
    let (red, black) = tian_tian_patterns(positions, moves);
    tt_verdict(&red, &black)
}

/// 把双方当前的连续将/捉模式换算为天天象棋规则下的裁决。
fn tt_verdict(red: &TtPattern, black: &TtPattern) -> Option<Verdict> {
    // 双方互相长将满 6 次判和；双方互相长捉对方同一子满 6 次判和。
    if (red.kind == TtKind::PureCheck && black.kind == TtKind::PureCheck
        || red.kind == TtKind::PureChaseSame && black.kind == TtKind::PureChaseSame)
        && red.moves >= 6
        && black.moves >= 6
    {
        return Some(Verdict::Draw {
            reason: EndReason::RepetitionDraw,
        });
    }
    // 一方长将、另一方长捉同一子：长将方禁招。在其自身将棋上限耗尽后判负。
    if red.kind == TtKind::PureCheck && black.kind == TtKind::PureChaseSame {
        if red.exceeded() {
            return Some(Verdict::Win {
                winner: Color::Black,
                reason: EndReason::PerpetualCheck,
            });
        }
        return None;
    }
    if black.kind == TtKind::PureCheck && red.kind == TtKind::PureChaseSame {
        if black.exceeded() {
            return Some(Verdict::Win {
                winner: Color::Red,
                reason: EndReason::PerpetualCheck,
            });
        }
        return None;
    }
    let red_exceeded = red.exceeded();
    let black_exceeded = black.exceeded();
    if red_exceeded && black_exceeded {
        return Some(Verdict::Draw {
            reason: EndReason::RepetitionDraw,
        });
    }
    if red_exceeded {
        return Some(Verdict::Win {
            winner: Color::Black,
            reason: red.reason(),
        });
    }
    if black_exceeded {
        return Some(Verdict::Win {
            winner: Color::Red,
            reason: black.reason(),
        });
    }
    None
}

/// 规则层裁决。只应在一步合法着法已应用到轨迹后调用。
pub fn judge(
    positions: &[XiangqiPosition],
    moves: &[XiangqiMove],
    rule: RuleSet,
) -> Option<Verdict> {
    let last = positions.last()?;
    let side = last.side_to_move;
    if last.legal_moves_for(side).is_empty() {
        return Some(Verdict::Win {
            winner: side.opposite(),
            reason: if last.is_in_check_for(side) {
                EndReason::Checkmate
            } else {
                EndReason::Stalemate
            },
        });
    }
    if is_dead_position(last) {
        return Some(Verdict::Draw {
            reason: EndReason::InsufficientMaterial,
        });
    }

    let last_index = positions.len() - 1;
    let earlier: Vec<usize> = (0..last_index)
        .filter(|i| positions[*i].same_position(last))
        .collect();
    let occurrences = earlier.len() + 1;
    if rule == RuleSet::TianTian {
        if let Some(verdict) =
            judge_tian_tian(positions, moves, occurrences, earlier.last().copied())
        {
            return Some(verdict);
        }
    } else if let Some(previous) = earlier.last().copied() {
        let report = classify_cycle(positions, moves, previous, last_index);
        if let Some(verdict) = judge_cycle(rule, occurrences, &report) {
            return Some(verdict);
        }
    }

    if last.rule60 >= NATURAL_LIMIT_PLIES {
        return Some(Verdict::Draw {
            reason: EndReason::SixtyMoveRule,
        });
    }
    if rule == RuleSet::TianTian && moves.len() >= TIAN_TIAN_TOTAL_PLIES {
        return Some(Verdict::Draw {
            reason: EndReason::TianTianMoveLimit,
        });
    }
    None
}

fn win_with_higher_severity(
    red: u8,
    black: u8,
    reason_for_max: impl FnOnce(u8) -> EndReason,
) -> Option<Verdict> {
    if red == black {
        return None;
    }
    let loser = if red > black {
        Color::Red
    } else {
        Color::Black
    };
    Some(Verdict::Win {
        winner: loser.opposite(),
        reason: reason_for_max(red.max(black)),
    })
}

/// 不同棋规对同一个已分类循环的裁决表。返回 `None` 表示继续对局。
fn judge_cycle(rule: RuleSet, occurrences: usize, report: &CycleReport) -> Option<Verdict> {
    let classify_reason = |severity: u8| {
        if severity == 2 {
            EndReason::PerpetualCheck
        } else {
            EndReason::PerpetualChase
        }
    };
    match rule {
        RuleSet::Chinese => {
            // 中规（简化）：第三次出现才裁决本循环。
            if occurrences < 3 {
                return None;
            }
            let red = report.red.severity();
            let black = report.black.severity();
            win_with_higher_severity(red, black, classify_reason).or(Some(Verdict::Draw {
                reason: EndReason::ThreefoldRepetition,
            }))
        }
        RuleSet::Asian => {
            // 亚规（简化）：第二次出现即可处罚单方违例；双方同等违例
            // 或都未违例时，再等到第三次出现判和。
            if occurrences < 2 {
                return None;
            }
            let red = report.asia_red.severity();
            let black = report.asia_black.severity();
            if let Some(verdict) = win_with_higher_severity(red, black, classify_reason) {
                return Some(verdict);
            }
            (occurrences >= 3).then_some(Verdict::Draw {
                reason: EndReason::ThreefoldRepetition,
            })
        }
        RuleSet::TianTian => None, // 由上方的 judge_tian_tian 单独处理。
        RuleSet::World => {
            // 世规（简化）：三次重复；只处罚纯长将或长捉同一子。
            if occurrences < 3 {
                return None;
            }
            let red = report.asia_red.severity();
            let black = report.asia_black.severity();
            win_with_higher_severity(red, black, classify_reason).or(Some(Verdict::Draw {
                reason: EndReason::ThreefoldRepetition,
            }))
        }
        RuleSet::Computer => {
            // 程序竞赛约定（简化）：三次重复，纯长将 > 纯长捉 > 混循环 > 闲。
            if occurrences < 3 {
                return None;
            }
            let level = |conduct: Conduct| match conduct {
                Conduct::Check => 3,
                Conduct::Chase => 2,
                Conduct::CheckAndChase => 1,
                Conduct::None => 0,
            };
            let red = level(report.red);
            let black = level(report.black);
            let reason = |maximum: u8| match maximum {
                3 => EndReason::PerpetualCheck,
                2 => EndReason::PerpetualChase,
                _ => EndReason::CycleViolation,
            };
            win_with_higher_severity(red, black, reason).or(Some(Verdict::Draw {
                reason: EndReason::ThreefoldRepetition,
            }))
        }
        RuleSet::AllowChase => {
            // 只禁长将（简化）：第二次出现即可处罚单方纯长将，其余循环三次和棋。
            if occurrences < 2 {
                return None;
            }
            let red = report.red == Conduct::Check;
            let black = report.black == Conduct::Check;
            if red != black {
                let loser = if red { Color::Red } else { Color::Black };
                return Some(Verdict::Win {
                    winner: loser.opposite(),
                    reason: EndReason::PerpetualCheck,
                });
            }
            (occurrences >= 3).then_some(Verdict::Draw {
                reason: EndReason::ThreefoldRepetition,
            })
        }
        RuleSet::NoJudgement => None,
    }
}

/// 让文件坐标在外部调试用例中可用（同时避免未使用导入警告）。
#[allow(dead_code)]
pub(crate) fn square_is_on_file(square: u8, file: u8) -> bool {
    file_of(square) == file as i8
}

#[cfg(test)]
mod tian_tian_tests {
    use super::*;

    /// 方便构造从新到旧的单方着法序列；actors 按索引循环使用。
    fn check_moves(len: usize, actors: &[u32]) -> Vec<TtMove> {
        (0..len)
            .map(|i| TtMove {
                check: true,
                chase: false,
                victim_ids: vec![],
                actor_ids: vec![actors[i % actors.len()]],
            })
            .collect()
    }

    fn chase_moves(len: usize, actors: &[u32], victims: &[u32]) -> Vec<TtMove> {
        (0..len)
            .map(|i| TtMove {
                check: false,
                chase: true,
                victim_ids: vec![victims[i % victims.len()]],
                actor_ids: vec![actors[i % actors.len()]],
            })
            .collect()
    }

    fn pattern(kind: TtKind, moves: usize, allowed: usize) -> TtPattern {
        TtPattern {
            kind,
            moves,
            allowed,
        }
    }

    #[test]
    fn pure_check_limit_depends_on_number_of_checking_pieces() {
        let one = tt_analyze(&check_moves(6, &[1]));
        assert_eq!(one.kind, TtKind::PureCheck);
        assert_eq!(one.allowed, 6);
        assert!(!one.exceeded());
        let one = tt_analyze(&check_moves(7, &[1]));
        assert!(one.exceeded());
        let two = tt_analyze(&check_moves(12, &[1, 2]));
        assert_eq!(two.allowed, 12);
        assert!(!two.exceeded());
        assert!(tt_analyze(&check_moves(13, &[1, 2])).exceeded());
        let three = tt_analyze(&check_moves(18, &[1, 2, 3]));
        assert_eq!(three.allowed, 18);
        assert!(!three.exceeded());
        assert!(tt_analyze(&check_moves(19, &[1, 2, 3])).exceeded());
        // 四子及以上仍然只允许 18 回合。
        assert_eq!(tt_analyze(&check_moves(19, &[1, 2, 3, 4])).allowed, 18);
    }

    #[test]
    fn pure_chase_must_target_the_same_piece() {
        let same = tt_analyze(&chase_moves(7, &[1, 2], &[7]));
        assert_eq!(same.kind, TtKind::PureChaseSame);
        assert_eq!(same.allowed, 6);
        assert!(same.exceeded());
        let rotating = tt_analyze(&chase_moves(8, &[1], &[7, 8]));
        assert_eq!(rotating.kind, TtKind::None);
        assert!(!rotating.exceeded());
        let stopped = tt_analyze(&chase_moves(4, &[1], &[7]));
        assert_eq!(stopped.kind, TtKind::PureChaseSame);
        assert!(!stopped.exceeded());
    }

    #[test]
    fn alternating_check_chase_uses_twelve_or_eighteen_rounds() {
        let sequence = |len: usize, actors: &[u32]| -> Vec<TtMove> {
            (0..len)
                .map(|i| {
                    let actor = actors[i % actors.len()];
                    if i % 2 == 0 {
                        TtMove {
                            check: true,
                            chase: false,
                            victim_ids: vec![],
                            actor_ids: vec![actor],
                        }
                    } else {
                        TtMove {
                            check: false,
                            chase: true,
                            victim_ids: vec![9],
                            actor_ids: vec![actor],
                        }
                    }
                })
                .collect()
        };
        let one = tt_analyze(&sequence(12, &[1]));
        assert_eq!(one.kind, TtKind::AlternateCheckChase);
        assert_eq!(one.allowed, 12);
        assert!(!one.exceeded());
        let one_over = tt_analyze(&sequence(13, &[1]));
        assert!(one_over.exceeded());
        assert_eq!(one_over.reason(), EndReason::CycleViolation);
        let two = tt_analyze(&sequence(18, &[1, 2]));
        assert_eq!(two.allowed, 18);
        assert!(!two.exceeded());
        assert!(tt_analyze(&sequence(19, &[1, 2])).exceeded());
    }

    #[test]
    fn mutual_and_checker_versus_chaser_verdicts() {
        let check6 = pattern(TtKind::PureCheck, 6, 6);
        let chase6 = pattern(TtKind::PureChaseSame, 6, 6);
        assert_eq!(
            tt_verdict(&check6, &check6),
            Some(Verdict::Draw {
                reason: EndReason::RepetitionDraw
            })
        );
        assert_eq!(
            tt_verdict(&chase6, &chase6),
            Some(Verdict::Draw {
                reason: EndReason::RepetitionDraw
            })
        );
        // 一方长将、一方长捉：即使捉方次数也已超过 6，仍处罚长将方。
        let check7 = pattern(TtKind::PureCheck, 7, 6);
        let chase7 = pattern(TtKind::PureChaseSame, 7, 6);
        assert_eq!(
            tt_verdict(&check7, &chase7),
            Some(Verdict::Win {
                winner: Color::Black,
                reason: EndReason::PerpetualCheck
            })
        );
        assert_eq!(
            tt_verdict(&chase7, &check7),
            Some(Verdict::Win {
                winner: Color::Red,
                reason: EndReason::PerpetualCheck
            })
        );
        // 一子交替将捉超过 12 回合；双方均超限时判和。
        let alt13 = pattern(TtKind::AlternateCheckChase, 13, 12);
        assert_eq!(
            tt_verdict(&alt13, &TtPattern::none()),
            Some(Verdict::Win {
                winner: Color::Black,
                reason: EndReason::CycleViolation
            })
        );
        assert_eq!(
            tt_verdict(&alt13, &alt13),
            Some(Verdict::Draw {
                reason: EndReason::RepetitionDraw
            })
        );
    }
}
