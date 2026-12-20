use enginepk::engine::{parse_bestmove, parse_option_line, parse_search_info};
use enginepk::engine::{EngineOption, OptionType};
use enginepk::schedule::{build_schedule, build_schedule_with_swap};
use enginepk::variant::RuleSet;

fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

#[test]
fn two_engine_schedule_alternates_colours() {
    let schedule = build_schedule(&ids(&["a", "b"]), 4).unwrap();
    let pairs: Vec<(&str, &str)> = schedule
        .iter()
        .map(|g| (g.red_id.as_str(), g.black_id.as_str()))
        .collect();
    assert_eq!(pairs, [("a", "b"), ("b", "a"), ("a", "b"), ("b", "a")]);
    assert_eq!(
        schedule.iter().map(|g| g.number).collect::<Vec<_>>(),
        [1, 2, 3, 4]
    );
    assert_eq!(
        schedule.iter().map(|g| g.round).collect::<Vec<_>>(),
        [1, 2, 3, 4]
    );
}

#[test]
fn three_engine_schedule_round_robin_exact_total() {
    let schedule = build_schedule(&ids(&["a", "b", "c"]), 7).unwrap();
    let pairs: Vec<(&str, &str)> = schedule
        .iter()
        .map(|g| (g.red_id.as_str(), g.black_id.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("a", "b"),
            ("a", "c"),
            ("b", "c"),
            ("b", "a"),
            ("c", "a"),
            ("c", "b"),
            ("a", "b"),
        ]
    );
    assert_eq!(schedule[3].round, 2);
    assert_eq!(schedule[6].round, 3);
    assert_eq!(schedule.len(), 7);
    assert!(build_schedule(&ids(&["a"]), 2).is_err());
    assert!(build_schedule(&ids(&["a", "b"]), 0).is_err());
    assert!(build_schedule(&ids(&["a", "a"]), 2).is_err());
}

#[test]
fn colors_can_stay_fixed_when_swap_each_game_is_disabled() {
    let schedule = build_schedule_with_swap(&ids(&["a", "b", "c"]), 7, false).unwrap();
    let pairs: Vec<(&str, &str)> = schedule
        .iter()
        .map(|g| (g.red_id.as_str(), g.black_id.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("a", "b"),
            ("a", "c"),
            ("b", "c"),
            ("a", "b"),
            ("a", "c"),
            ("b", "c"),
            ("a", "b"),
        ]
    );
    // 默认行为仍然是同一对引擎再次相遇时交换红黑方。
    let swapped = build_schedule_with_swap(&ids(&["a", "b"]), 2, true).unwrap();
    assert_eq!(swapped[0].red_id, "a");
    assert_eq!(swapped[1].red_id, "b");
}

#[test]
fn parse_uci_option_variants() {
    let threads =
        parse_option_line("option name Threads type spin default 1 min 1 max 1024").unwrap();
    assert_eq!(threads.name, "Threads");
    assert_eq!(threads.kind, OptionType::Spin);
    assert_eq!(threads.default_value, "1");
    assert_eq!(threads.min, Some(1));
    assert_eq!(threads.max, Some(1024));

    let rule = parse_option_line("option name Repetition Rule type combo default AsianRule var AsianRule var ChineseRule var NoJudgement").unwrap();
    assert_eq!(rule.name, "Repetition Rule");
    assert_eq!(rule.kind, OptionType::Combo);
    assert_eq!(rule.default_value, "AsianRule");
    assert_eq!(rule.vars, ["AsianRule", "ChineseRule", "NoJudgement"]);

    let string = parse_option_line(
        "option name Eval File type string default C:\\nnue weights\\pikafish.nnue",
    )
    .unwrap();
    assert_eq!(string.kind, OptionType::String);
    assert_eq!(string.default_value, r"C:\nnue weights\pikafish.nnue");

    let button = parse_option_line("option name Clear Hash type button").unwrap();
    assert_eq!(button.kind, OptionType::Button);
    assert!(parse_option_line("not an option").is_none());
}

#[test]
fn validate_engine_option_values() {
    let spin = EngineOption {
        name: "Skill Level".into(),
        kind: OptionType::Spin,
        default_value: "20".into(),
        min: Some(0),
        max: Some(20),
        vars: vec![],
    };
    assert!(spin.validate("0").is_ok());
    assert!(spin.validate("20").is_ok());
    assert!(spin.validate("21").is_err());
    assert!(spin.validate("-1").is_err());
    assert!(spin.validate("abc").is_err());

    let check = EngineOption {
        name: "Ponder".into(),
        kind: OptionType::Check,
        default_value: "false".into(),
        min: None,
        max: None,
        vars: vec![],
    };
    assert!(check.validate("true").is_ok());
    assert!(check.validate("yes").is_err());

    let combo = EngineOption {
        name: "Repetition Rule".into(),
        kind: OptionType::Combo,
        default_value: "AsianRule".into(),
        min: None,
        max: None,
        vars: vec!["AsianRule".into(), "ChineseRule".into()],
    };
    assert!(combo.validate("ChineseRule").is_ok());
    assert!(combo.validate("Unknown").is_err());
}

#[test]
fn parse_bestmove_and_search_info() {
    let best = parse_bestmove("bestmove h9g7 ponder h0g2").unwrap();
    assert_eq!(best.mv.as_deref(), Some("h9g7"));
    assert_eq!(best.ponder.as_deref(), Some("h0g2"));
    let none = parse_bestmove("bestmove (none)").unwrap();
    assert_eq!(none.mv, None);
    assert_eq!(parse_bestmove("info depth 1"), None);

    let info = parse_search_info(
        "info depth 22 seldepth 35 multipv 1 score cp -3 wdl 2 984 14 nodes 814959 nps 1229199 hashfull 283 tbhits 0 time 663 pv h9g7 h0g2 i9h9",
    )
    .unwrap();
    assert_eq!(info.depth, Some(22));
    assert_eq!(info.seldepth, Some(35));
    assert_eq!(info.score.as_deref(), Some("cp -3"));
    assert_eq!(info.nodes, Some(814959));
    assert_eq!(info.hashfull, Some(283));
    assert_eq!(info.time_ms, Some(663));
    assert_eq!(info.pv, ["h9g7", "h0g2", "i9h9"]);
    assert!(parse_search_info("info string NNUE loaded").is_none());
    let mate = parse_search_info("info depth 8 score mate -3 nodes 10 pv a0a1").unwrap();
    assert_eq!(mate.score.as_deref(), Some("mate -3"));
    assert!(parse_search_info("bestmove a0a1").is_none());
}

#[test]
fn rule_labels_are_stable() {
    assert_eq!(RuleSet::Chinese.code(), "chinese");
    assert_eq!(RuleSet::Asian.code(), "asian");
    assert_eq!(RuleSet::TianTian.code(), "tian_tian");
    assert_eq!(RuleSet::TianTian.label_zh(), "天天象棋规则（简化）");
    assert_eq!(RuleSet::all().len(), 7);
    assert!(RuleSet::all().contains(&RuleSet::TianTian));
    assert_eq!(
        serde_json::to_string(&RuleSet::Chinese).unwrap(),
        "\"chinese\""
    );
    assert_eq!(
        serde_json::to_string(&RuleSet::TianTian).unwrap(),
        "\"tian_tian\""
    );
}
