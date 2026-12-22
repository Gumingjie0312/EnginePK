use enginepk::variant::xiangqi::{classify_cycle, Conduct, Xiangqi, XiangqiMove, XiangqiPosition};
use enginepk::variant::{Color, EndReason, GameView, RuleSet, Variant, Verdict};
use std::str::FromStr;

const CHECK_LOOP_FEN: &str = "4k4/R8/9/9/9/9/9/9/9/5K3 w";

fn play(fen: &str, moves: &[&str]) -> (Vec<XiangqiPosition>, Vec<XiangqiMove>) {
    let xq = Xiangqi;
    let mut position = xq
        .parse_fen(fen)
        .unwrap_or_else(|error| panic!("FEN 无法解析 {fen}: {error}"));
    let mut positions = vec![position.clone()];
    let mut parsed_moves = Vec::new();
    for text in moves {
        let mv = xq
            .parse_move(&position, text)
            .unwrap_or_else(|error| panic!("着法 {text} 不合法（{fen}）：{error}"));
        let applied = xq.apply_move(&position, &mv).unwrap();
        parsed_moves.push(mv);
        position = applied.position;
        positions.push(position.clone());
    }
    (positions, parsed_moves)
}

fn judge_after(
    positions: &[XiangqiPosition],
    moves: &[XiangqiMove],
    rule: RuleSet,
) -> Option<Verdict> {
    Xiangqi.judge(
        GameView {
            initial: &positions[0],
            positions,
            moves,
        },
        rule,
    )
}

#[test]
fn initial_position_fen_roundtrip_and_legal_moves() {
    let xq = Xiangqi;
    let start = xq.initial_position();
    assert_eq!(start.to_fen(), xq.initial_fen());
    assert_eq!(xq.legal_moves(&start).len(), 44);
    assert_eq!(XiangqiPosition::from_fen(&start.to_fen()).unwrap(), start);
}

fn perft(position: &XiangqiPosition, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let mut nodes = 0;
    for mv in position.legal_moves_for(position.side_to_move()) {
        let next = position.apply_legal(mv).unwrap();
        nodes += perft(&next, depth - 1);
    }
    nodes
}

#[test]
fn perft_matches_known_xiangqi_counts() {
    // 初始局面的公认 perft 值（象棋走法生成回归测试）。
    let start = XiangqiPosition::default();
    assert_eq!(perft(&start, 1), 44);
    assert_eq!(perft(&start, 2), 1920);
    assert_eq!(perft(&start, 3), 79666);
}

#[test]
fn chinese_notation_basics() {
    let xq = Xiangqi;
    let mut position = xq.initial_position();
    let expectations = [
        ("h2e2", "炮二平五"),
        ("h9g7", "马8进7"),
        ("b0c2", "马八进七"),
        ("b9c7", "马2进3"),
        ("i0i1", "车一进一"),
        ("i9i8", "车9进1"),
        ("c3c4", "兵七进一"),
        ("c6c5", "卒3进1"),
    ];
    for (text, expected) in expectations {
        let mv = xq.parse_move(&position, text).unwrap();
        let applied = xq.apply_move(&position, &mv).unwrap();
        assert_eq!(applied.notation, expected, "着法 {text}");
        position = applied.position;
    }
}

#[test]
fn checkmate_stalemate_dead_position_and_natural_limit() {
    let checkmate_fen = "4k4/3R3N1/4R4/9/9/9/9/9/9/4K4 b - - 0 1";
    let (positions, moves) = play(checkmate_fen, &[]);
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::Chinese),
        Some(Verdict::Win {
            winner: Color::Red,
            reason: EndReason::Checkmate
        })
    );

    let stalemate_fen = "4k4/3R1R3/9/9/9/4P4/9/9/9/4K4 b - - 0 1";
    let (positions, moves) = play(stalemate_fen, &[]);
    assert!(!positions[0].is_in_check_for(Color::Black));
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::Chinese),
        Some(Verdict::Win {
            winner: Color::Red,
            reason: EndReason::Stalemate
        })
    );

    let dead = "4k4/9/9/9/9/9/9/9/4A4/4K4 w";
    let (positions, moves) = play(dead, &[]);
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::Chinese),
        Some(Verdict::Draw {
            reason: EndReason::InsufficientMaterial
        })
    );

    // rule60=119，红方走一步不将军、不吃子的着法后到 120。
    let limit = "4k4/9/9/9/9/9/4P4/9/R8/4K4 w - - 119 1";
    let (positions, moves) = play(limit, &["a1a2"]);
    assert_eq!(positions[1].rule60, 120);
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::Chinese),
        Some(Verdict::Draw {
            reason: EndReason::SixtyMoveRule
        })
    );
}

#[test]
fn fen_rejects_bad_or_impossible_positions() {
    assert!(XiangqiPosition::from_fen("not a fen").is_err());
    // 士在九宫外。
    assert!(XiangqiPosition::from_fen("4k4/9/9/9/9/9/9/9/A8/4K4 w").is_err());
    // 象过河（红象出现在第 5 线）。
    assert!(XiangqiPosition::from_fen("4k4/9/9/9/2B6/9/9/9/9/4K4 w").is_err());
    // 缺少将/帅。
    assert!(XiangqiPosition::from_fen("9/9/9/9/9/9/9/9/9/4K4 w").is_err());
    assert!(XiangqiMove::from_str("j2e3").is_err());
    assert!(XiangqiMove::from_str("h2e2").is_ok());
}

struct RepetitionCase {
    name: &'static str,
    fen: &'static str,
    moves: &'static [&'static str],
    red_conduct: Conduct,
    black_conduct: Conduct,
    expected_winner: Option<Color>,
    expected_reason: EndReason,
}

fn repetition_cases() -> Vec<RepetitionCase> {
    use Conduct::{Chase, Check, CheckAndChase, None as Idle};
    vec![
        RepetitionCase {
            name: "red-perpetual-check",
            fen: "4k4/R8/9/9/9/9/9/9/9/5K3 w",
            moves: &[
                "a8a9", "e9e8", "a9a8", "e8e9", "a8a9", "e9e8", "a9a8", "e8e9",
            ],
            red_conduct: Check,
            black_conduct: Idle,
            expected_winner: Some(Color::Black),
            expected_reason: EndReason::PerpetualCheck,
        },
        RepetitionCase {
            name: "black-perpetual-check",
            fen: "3k5/9/9/9/9/9/9/9/r8/4K4 b",
            moves: &[
                "a1a0", "e0e1", "a0a1", "e1e0", "a1a0", "e0e1", "a0a1", "e1e0",
            ],
            red_conduct: Idle,
            black_conduct: Check,
            expected_winner: Some(Color::Red),
            expected_reason: EndReason::PerpetualCheck,
        },
        RepetitionCase {
            name: "horse-chases-unprotected-rook",
            fen: "4k4/9/5r3/9/9/9/3N5/9/9/3K5 w",
            moves: &[
                "d3e5", "f7f4", "e5d3", "f4f7", "d3e5", "f7f4", "e5d3", "f4f7",
            ],
            red_conduct: Chase,
            black_conduct: Idle,
            expected_winner: Some(Color::Black),
            expected_reason: EndReason::PerpetualChase,
        },
        RepetitionCase {
            name: "black-horse-chases-unprotected-rook",
            fen: "3k5/9/9/3n5/9/9/9/5R3/9/4K4 b",
            moves: &[
                "d6e4", "f2f5", "e4d6", "f5f2", "d6e4", "f2f5", "e4d6", "f5f2",
            ],
            red_conduct: Idle,
            black_conduct: Chase,
            expected_winner: Some(Color::Red),
            expected_reason: EndReason::PerpetualChase,
        },
        RepetitionCase {
            name: "cannon-chases-protected-rook",
            fen: "4k4/4a4/5r3/9/9/3P1P3/9/4B4/3C5/4K4 w",
            moves: &[
                "d1f1", "f7d7", "f1d1", "d7f7", "d1f1", "f7d7", "f1d1", "d7f7",
            ],
            red_conduct: Chase,
            black_conduct: Idle,
            expected_winner: Some(Color::Black),
            expected_reason: EndReason::PerpetualChase,
        },
        RepetitionCase {
            name: "rook-attacks-protected-rook",
            fen: "4k4/4a4/5r3/9/9/9/9/4B4/3R5/4K4 w",
            moves: &[
                "d1f1", "f7d7", "f1d1", "d7f7", "d1f1", "f7d7", "f1d1", "d7f7",
            ],
            red_conduct: Idle,
            black_conduct: Idle,
            expected_winner: None,
            expected_reason: EndReason::ThreefoldRepetition,
        },
        RepetitionCase {
            name: "one-check-one-chase",
            fen: "4k4/9/9/9/R7n/9/9/9/9/3K5 w",
            moves: &[
                "a5a9", "e9e8", "a9a5", "e8e9", "a5a9", "e9e8", "a9a5", "e8e9",
            ],
            red_conduct: CheckAndChase,
            black_conduct: Idle,
            expected_winner: Some(Color::Black),
            expected_reason: EndReason::PerpetualCheck,
        },
        RepetitionCase {
            name: "chase-against-chase",
            fen: "5k3/9/9/4N3r/4n4/4N4/R3n4/9/9/3K5 w",
            moves: &[
                "a3a5", "i6i4", "a5a3", "i4i6", "a3a5", "i6i4", "a5a3", "i4i6",
            ],
            red_conduct: Chase,
            black_conduct: Chase,
            expected_winner: None,
            expected_reason: EndReason::ThreefoldRepetition,
        },
        RepetitionCase {
            name: "plain-shuffling",
            // 加两个互不相干的边兵，避免“双方均无进攻子力”提前判和，
            // 专门检验循环分类；边兵不影响士的往返。
            fen: "3a1k3/9/9/p8/9/9/P8/9/9/3AK4 w",
            moves: &[
                "d0e1", "d9e8", "e1d0", "e8d9", "d0e1", "d9e8", "e1d0", "e8d9",
            ],
            red_conduct: Idle,
            black_conduct: Idle,
            expected_winner: None,
            expected_reason: EndReason::ThreefoldRepetition,
        },
        RepetitionCase {
            name: "general-is-no-chaser",
            fen: "3a1k3/9/9/9/9/9/9/9/3cc4/4K4 w",
            moves: &[
                "e0d0", "d9e8", "d0e0", "e8d9", "e0d0", "d9e8", "d0e0", "e8d9",
            ],
            red_conduct: Idle,
            black_conduct: Idle,
            expected_winner: None,
            expected_reason: EndReason::ThreefoldRepetition,
        },
        RepetitionCase {
            name: "attacking-uncrossed-soldiers",
            fen: "3a1k3/9/9/6p2/2p6/9/3N5/9/9/3K5 w",
            moves: &[
                "d3e5", "d9e8", "e5d3", "e8d9", "d3e5", "d9e8", "e5d3", "e8d9",
            ],
            red_conduct: Idle,
            black_conduct: Idle,
            expected_winner: None,
            expected_reason: EndReason::ThreefoldRepetition,
        },
        RepetitionCase {
            name: "chasing-crossed-soldiers-in-turn",
            fen: "3a1k3/9/9/9/9/2p2p3/3N5/9/9/3K5 w",
            moves: &[
                "d3e5", "d9e8", "e5d3", "e8d9", "d3e5", "d9e8", "e5d3", "e8d9",
            ],
            red_conduct: Chase,
            black_conduct: Idle,
            expected_winner: Some(Color::Black),
            expected_reason: EndReason::PerpetualChase,
        },
        RepetitionCase {
            name: "check-and-chase-against-chase",
            fen: "9/5k3/9/4RN3/9/9/9/r4K3/9/9 w",
            moves: &[
                "e6e2", "a2a6", "e2e6", "a6a2", "e6e2", "a2a6", "e2e6", "a6a2",
            ],
            red_conduct: Chase,
            black_conduct: CheckAndChase,
            expected_winner: Some(Color::Red),
            expected_reason: EndReason::PerpetualCheck,
        },
    ]
}

#[test]
fn chinese_repetition_cycle_classification_cases() {
    for case in repetition_cases() {
        let (positions, moves) = play(case.fen, case.moves);
        let report = classify_cycle(&positions, &moves, 0, moves.len());
        assert_eq!(report.red, case.red_conduct, "{} 红方循环行为", case.name);
        assert_eq!(
            report.black, case.black_conduct,
            "{} 黑方循环行为",
            case.name
        );
        assert_eq!(report.plies, case.moves.len());
        let verdict = judge_after(&positions, &moves, RuleSet::Chinese)
            .unwrap_or_else(|| panic!("{} 第三次重复应终局", case.name));
        assert_eq!(verdict.winner(), case.expected_winner, "{} 胜负", case.name);
        assert_eq!(verdict.reason(), case.expected_reason, "{} 原因", case.name);
    }
}

#[test]
fn chinese_waits_for_third_occurrence_but_asian_can_decide_at_second() {
    let fen = "4k4/R8/9/9/9/9/9/9/9/5K3 w";
    let four = ["a8a9", "e9e8", "a9a8", "e8e9"];
    let (positions, moves) = play(fen, &four);
    // 第二次出现：中规不判；亚规长将单方违例立即判负。
    assert_eq!(judge_after(&positions, &moves, RuleSet::Chinese), None);
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::Asian),
        Some(Verdict::Win {
            winner: Color::Black,
            reason: EndReason::PerpetualCheck
        })
    );
    let report = classify_cycle(&positions, &moves, 0, 4);
    assert_eq!(report.asia_red.severity(), 2);
    assert_eq!(report.asia_black.severity(), 0);
}

#[test]
fn asian_allows_one_check_one_chase_and_chasing_different_targets() {
    // 一将一捉：中规红负；亚规视为允许着法，第三次重复判和。
    let (positions, moves) = play(
        "4k4/9/9/9/R7n/9/9/9/9/3K5 w",
        &[
            "a5a9", "e9e8", "a9a5", "e8e9", "a5a9", "e9e8", "a9a5", "e8e9",
        ],
    );
    let report = classify_cycle(&positions, &moves, 0, moves.len());
    assert_eq!(
        report.asia_red,
        enginepk::variant::xiangqi::rules::AsiaFinding::None
    );
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::Asian),
        Some(Verdict::Draw {
            reason: EndReason::ThreefoldRepetition
        })
    );

    // 轮流捉两个不同的过河兵：中规长捉；亚规不是长捉同一子，第三次重复判和。
    let (positions, moves) = play(
        "3a1k3/9/9/9/9/2p2p3/3N5/9/9/3K5 w",
        &[
            "d3e5", "d9e8", "e5d3", "e8d9", "d3e5", "d9e8", "e5d3", "e8d9",
        ],
    );
    let second = judge_after(&positions[..5], &moves[..4], RuleSet::Asian);
    assert_eq!(second, None);
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::Asian),
        Some(Verdict::Draw {
            reason: EndReason::ThreefoldRepetition
        })
    );
}

#[test]
fn asian_punishes_single_side_chasing_same_piece_at_second_occurrence() {
    let (positions, moves) = play(
        "4k4/9/5r3/9/9/9/3N5/9/9/3K5 w",
        &[
            "d3e5", "f7f4", "e5d3", "f4f7", "d3e5", "f7f4", "e5d3", "f4f7",
        ],
    );
    assert_eq!(
        judge_after(&positions[..5], &moves[..4], RuleSet::Chinese),
        None
    );
    assert_eq!(
        judge_after(&positions[..5], &moves[..4], RuleSet::Asian),
        Some(Verdict::Win {
            winner: Color::Black,
            reason: EndReason::PerpetualChase
        })
    );
}

#[test]
fn asian_both_violating_equally_waits_for_third_occurrence_draw() {
    // 双方都长捉：第二次出现不处罚任何一方；第三次按和棋处理。
    let (positions, moves) = play(
        "5k3/9/9/4N3r/4n4/4N4/R3n4/9/9/3K5 w",
        &[
            "a3a5", "i6i4", "a5a3", "i4i6", "a3a5", "i6i4", "a5a3", "i4i6",
        ],
    );
    assert_eq!(
        judge_after(&positions[..5], &moves[..4], RuleSet::Asian),
        None
    );
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::Asian),
        Some(Verdict::Draw {
            reason: EndReason::ThreefoldRepetition
        })
    );
}

#[test]
fn world_rule_waits_for_third_occurrence_and_allows_one_check_one_chase() {
    let fen = CHECK_LOOP_FEN;
    let four = ["a8a9", "e9e8", "a9a8", "e8e9"];
    let (positions, moves) = play(fen, &four);
    assert_eq!(judge_after(&positions, &moves, RuleSet::World), None);
    let full = [
        "a8a9", "e9e8", "a9a8", "e8e9", "a8a9", "e9e8", "a9a8", "e8e9",
    ];
    let (positions, moves) = play(fen, &full);
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::World),
        Some(Verdict::Win {
            winner: Color::Black,
            reason: EndReason::PerpetualCheck
        })
    );

    // 一将一捉：世规（简化）视为允许着法，第三次重复判和。
    let (positions, moves) = play(
        "4k4/9/9/9/R7n/9/9/9/9/3K5 w",
        &[
            "a5a9", "e9e8", "a9a5", "e8e9", "a5a9", "e9e8", "a9a5", "e8e9",
        ],
    );
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::World),
        Some(Verdict::Draw {
            reason: EndReason::ThreefoldRepetition
        })
    );

    // 轮流捉两个不同的过河兵：世规不是长捉同一子，第三次重复判和。
    let (positions, moves) = play(
        "3a1k3/9/9/9/9/2p2p3/3N5/9/9/3K5 w",
        &[
            "d3e5", "d9e8", "e5d3", "e8d9", "d3e5", "d9e8", "e5d3", "e8d9",
        ],
    );
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::World),
        Some(Verdict::Draw {
            reason: EndReason::ThreefoldRepetition
        })
    );
}

#[test]
fn computer_rule_uses_three_strict_levels_at_third_occurrence() {
    // 纯长将最重，第三次出现时单方长将判负。
    let (positions, moves) = play(
        CHECK_LOOP_FEN,
        &[
            "a8a9", "e9e8", "a9a8", "e8e9", "a8a9", "e9e8", "a9a8", "e8e9",
        ],
    );
    assert_eq!(
        judge_after(&positions[..5], &moves[..4], RuleSet::Computer),
        None
    );
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::Computer),
        Some(Verdict::Win {
            winner: Color::Black,
            reason: EndReason::PerpetualCheck
        })
    );

    // 轮捉不同目标：中规/程序竞赛均视为循环违例；程序竞赛为“捉”级。
    let (positions, moves) = play(
        "3a1k3/9/9/9/9/2p2p3/3N5/9/9/3K5 w",
        &[
            "d3e5", "d9e8", "e5d3", "e8d9", "d3e5", "d9e8", "e5d3", "e8d9",
        ],
    );
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::Computer),
        Some(Verdict::Win {
            winner: Color::Black,
            reason: EndReason::PerpetualChase
        })
    );

    // 一将一捉为“将捉混循环”最轻一级：单方如此时判 CycleViolation。
    let (positions, moves) = play(
        "4k4/9/9/9/R7n/9/9/9/9/3K5 w",
        &[
            "a5a9", "e9e8", "a9a5", "e8e9", "a5a9", "e9e8", "a9a5", "e8e9",
        ],
    );
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::Computer),
        Some(Verdict::Win {
            winner: Color::Black,
            reason: EndReason::CycleViolation
        })
    );
}

#[test]
fn allow_chase_forbids_only_pure_perpetual_check() {
    // 长将：第二次出现即可处罚。
    let (positions, moves) = play(CHECK_LOOP_FEN, &["a8a9", "e9e8", "a9a8", "e8e9"]);
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::AllowChase),
        Some(Verdict::Win {
            winner: Color::Black,
            reason: EndReason::PerpetualCheck
        })
    );
    // 长捉同一子：允许，第三次重复判和。
    let (positions, moves) = play(
        "4k4/9/5r3/9/9/9/3N5/9/9/3K5 w",
        &[
            "d3e5", "f7f4", "e5d3", "f4f7", "d3e5", "f7f4", "e5d3", "f4f7",
        ],
    );
    assert_eq!(
        judge_after(&positions[..5], &moves[..4], RuleSet::AllowChase),
        None
    );
    assert_eq!(
        judge_after(&positions, &moves, RuleSet::AllowChase),
        Some(Verdict::Draw {
            reason: EndReason::ThreefoldRepetition
        })
    );
}

#[test]
fn no_judgement_ignores_cycle_faults() {
    let (positions, moves) = play(
        CHECK_LOOP_FEN,
        &[
            "a8a9", "e9e8", "a9a8", "e8e9", "a8a9", "e9e8", "a9a8", "e8e9",
        ],
    );
    assert_eq!(judge_after(&positions, &moves, RuleSet::NoJudgement), None);
    let (positions, moves) = play(
        "3a1k3/9/9/9/9/2p2p3/3N5/9/9/3K5 w",
        &[
            "d3e5", "d9e8", "e5d3", "e8d9", "d3e5", "d9e8", "e5d3", "e8d9",
        ],
    );
    assert_eq!(judge_after(&positions, &moves, RuleSet::NoJudgement), None);
}

#[test]
fn tian_tian_single_piece_perpetual_check_is_allowed_six_checks_then_loses() {
    let moves = [
        "a8a9", "e9e8", "a9a8", "e8e9", "a8a9", "e9e8", "a9a8", "e8e9", "a8a9", "e9e8", "a9a8",
        "e8e9", "a8a9",
    ];
    let (positions, parsed) = play(CHECK_LOOP_FEN, &moves);
    // 第 6 次将军（12 个半回合，黑方应将后）仍在允许范围。
    assert_eq!(
        judge_after(&positions[..13], &parsed[..12], RuleSet::TianTian),
        None
    );
    // 红方第 7 次将军：一子长将只允许 6 回合，黑胜。
    assert_eq!(
        judge_after(&positions, &parsed, RuleSet::TianTian),
        Some(Verdict::Win {
            winner: Color::Black,
            reason: EndReason::PerpetualCheck
        })
    );
}

#[test]
fn tian_tian_long_chase_of_one_piece_is_allowed_six_times_then_loses() {
    let moves = [
        "d3e5", "f7f4", "e5d3", "f4f7", "d3e5", "f7f4", "e5d3", "f4f7", "d3e5", "f7f4", "e5d3",
        "f4f7", "d3e5",
    ];
    let (positions, parsed) = play("4k4/9/5r3/9/9/9/3N5/9/9/3K5 w", &moves);
    // 前 6 次捉同一枚无根车允许。
    assert_eq!(
        judge_after(&positions[..13], &parsed[..12], RuleSet::TianTian),
        None
    );
    // 第 7 次捉同一枚车，长捉方负。
    assert_eq!(
        judge_after(&positions, &parsed, RuleSet::TianTian),
        Some(Verdict::Win {
            winner: Color::Black,
            reason: EndReason::PerpetualChase
        })
    );
}

#[test]
fn tian_tian_rotating_chase_of_different_pieces_is_allowed() {
    // 同一匹马轮流捉两个不同的过河兵：天天象棋的“连续分捉多子”是允许招法。
    let moves = [
        "d3e5", "d9e8", "e5d3", "e8d9", "d3e5", "d9e8", "e5d3", "e8d9", "d3e5", "d9e8", "e5d3",
        "e8d9", "d3e5",
    ];
    let (positions, parsed) = play("3a1k3/9/9/9/9/2p2p3/3N5/9/9/3K5 w", &moves);
    assert_eq!(
        judge_after(&positions, &parsed, RuleSet::TianTian),
        None,
        "分捉多子时被捉计数清空，不应在第 7 次捉时判负"
    );
}

#[test]
fn tian_tian_quiet_repetition_draws_at_fivefold_not_threefold() {
    let moves = [
        "d0e1", "d9e8", "e1d0", "e8d9", "d0e1", "d9e8", "e1d0", "e8d9", "d0e1", "d9e8", "e1d0",
        "e8d9", "d0e1", "d9e8", "e1d0", "e8d9",
    ];
    let (positions, parsed) = play("3a1k3/9/9/p8/9/9/P8/9/9/3AK4 w", &moves);
    // 同一局面第三次出现：天天象棋不按普通 3-fold 和棋；第四次也不和。
    assert_eq!(
        judge_after(&positions[..9], &parsed[..8], RuleSet::TianTian),
        None
    );
    assert_eq!(
        judge_after(&positions[..13], &parsed[..12], RuleSet::TianTian),
        None
    );
    // 第五次出现：非将非捉循环直接判和。
    assert_eq!(
        judge_after(&positions, &parsed, RuleSet::TianTian),
        Some(Verdict::Draw {
            reason: EndReason::FivefoldRepetition
        })
    );
}

#[test]
fn chinese_long_chase_counts_check_evasion_and_unpin_threats() {
    // 2026-12-22 联赛第 16 盘实际出现的循环（Pikafish20260925 vs pikafish20221022）：
    // 黑 车3平4 将 → 红 帅六平五 → 黑 车4平3 → 红 帅五平六，循环两次后第三次重复。
    // 红方两步都形成新的合法吃子威胁（红车捉黑象、红象捉黑车）→ 长捉判负。
    let fen = "R1b1kab2/4a4/9/9/6p1C/2r1P4/P3c4/4B4/4A4/3K1AB2 b - - 4 30";
    let cycle = ["c4d4", "d0e0", "d4c4", "e0d0"];
    let moves: Vec<&str> = cycle.iter().chain(cycle.iter()).copied().collect();
    let (positions, moves) = play(fen, &moves);
    let report = classify_cycle(&positions, &moves, 0, moves.len());
    assert_eq!(report.red, Conduct::Chase);
    assert_eq!(report.black, Conduct::None);
    let verdict = judge_after(&positions, &moves, RuleSet::Chinese).expect("第三次重复应终局");
    assert_eq!(verdict.winner(), Some(Color::Black));
    assert_eq!(verdict.reason(), EndReason::PerpetualChase);
}
