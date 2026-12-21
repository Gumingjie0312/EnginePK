use enginepk::config::{
    default_module_prefs, sync_rule_options, AppConfig, ModuleZone, MODULE_IDS,
};
use enginepk::variant::{RecordFormat, RuleSet};
use serde_json::json;
use std::path::Path;

#[test]
fn old_minimal_config_gets_new_record_and_ui_defaults() {
    let config: AppConfig = serde_json::from_value(json!({})).unwrap();
    assert!(config.engines.is_empty(), "发行版默认不内置任何引擎");
    assert!(config.selected.is_empty());
    let fresh = AppConfig::default_for(Path::new("."));
    assert!(fresh.engines.is_empty(), "default_for 不再探测随包引擎");
    assert_eq!(
        config.game.record_formats,
        RecordFormat::all().to_vec(),
        "默认同时导出 PGN、TXT、JSON"
    );
    assert!(config.game.record_draws, "默认保存和棋棋谱");
    assert!(
        config.game.swap_colors_each_game,
        "默认每局/每次再相遇交换红黑方"
    );
    assert!(!config.ui.prevent_sleep, "阻止设备睡眠为可选设置，默认关闭");
    assert!(
        config.game.engine_logs,
        "引擎日志默认开启，可由开关或 --no-engine-logs 关闭"
    );
    assert_eq!(config.game.record_dirs.red_win, "records/red_win");
    assert_eq!(config.game.record_dirs.black_win, "records/black_win");
    assert_eq!(config.game.record_dirs.draw, "records/draw");
    assert_eq!(config.ui.theme, "ink");
    assert_eq!(config.ui.density, "comfortable");
    assert_eq!(config.ui.language, "zh-CN");
    assert_eq!(config.ui.cloud_score_threshold, 150);
    assert_eq!(config.ui.modules, default_module_prefs());
    assert_eq!(config.ui.modules.len(), MODULE_IDS.len());
    assert_eq!(
        config.ui.modules.len(),
        7,
        "新增统计与诊断模块；引擎管理与参数已合并，历史/云库默认在左侧"
    );
}

#[test]
fn record_directories_resolve_relative_to_the_config_directory() {
    let exe = std::env::current_exe()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let engine = |id: &str| {
        json!({
            "id": id,
            "name": id,
            "path": exe,
            "threads": 1,
            "hash_mb": 16
        })
    };
    let config: AppConfig = serde_json::from_value(json!({
        "engines": [engine("a"), engine("b")],
        "selected": ["a", "b"],
        "game": {
            "swap_colors_each_game": false,
            "record_formats": ["pgn", "json"],
            "record_draws": false,
            "record_dirs": {
                "red_win": "out/红胜",
                "black_win": "out/黑胜",
                "draw": "out/和棋"
            }
        },
        "ui": {"language": "en-US", "theme": "paper", "density": "compact", "cloud_score_threshold": 320, "prevent_sleep": true}
    }))
    .unwrap();
    config.validate_structure().unwrap();
    let base = Path::new("D:/example/enginepk");
    let resolved = config.resolve(base).unwrap();
    assert_eq!(resolved.record_dirs.red_win, base.join("out/红胜"));
    assert_eq!(resolved.record_dirs.black_win, base.join("out/黑胜"));
    assert_eq!(resolved.record_dirs.draw, base.join("out/和棋"));
    assert_eq!(resolved.output_dir, base.join("records"));
    assert_eq!(resolved.ui.theme, "paper");
    assert_eq!(resolved.ui.density, "compact");
    assert_eq!(resolved.ui.cloud_score_threshold, 320);
    assert_eq!(resolved.ui.language, "en-US");
    assert!(resolved.ui.prevent_sleep);
    assert!(!resolved.game.swap_colors_each_game);
    assert_eq!(
        resolved.game.record_formats,
        vec![RecordFormat::Pgn, RecordFormat::Json]
    );
    assert!(!resolved.game.record_draws);
}

#[test]
fn engine_rule_options_are_automatically_matched_and_selected() {
    let repetition = json!({
        "name": "Repetition Rule",
        "type": "combo",
        "default_value": "AsianRule",
        "vars": ["AsianRule", "ChineseRule", "SkyRule", "ComputerRule", "YitianRule", "AllowChase", "NoJudgement"]
    });
    let draw_rule = json!({
        "name": "Draw Rule",
        "type": "combo",
        "default_value": "None",
        "vars": ["None", "DrawAsBlackWin", "DrawAsRedWin"]
    });
    let unrelated = json!({
        "name": "Contempt",
        "type": "combo",
        "vars": ["ChineseRule", "SkyRule"]
    });
    let mut config: AppConfig = serde_json::from_value(json!({
        "engines": [
            {"id": "pika", "name": "皮卡鱼测试", "path": "unused", "known_options": [repetition, draw_rule, unrelated]},
            {"id": "world-engine", "name": "世规引擎", "path": "unused", "known_options": [
                {"name": "Rule Set", "type": "combo", "vars": ["world-rule", "classical"]}
            ]}
        ]
    }))
    .unwrap();

    for (rule, expected) in [
        (RuleSet::TianTian, "SkyRule"),
        (RuleSet::Chinese, "ChineseRule"),
        (RuleSet::Asian, "AsianRule"),
        (RuleSet::Computer, "ComputerRule"),
        (RuleSet::AllowChase, "AllowChase"),
        (RuleSet::NoJudgement, "NoJudgement"),
    ] {
        config.game.rule = rule;
        let synced = sync_rule_options(&mut config);
        assert_eq!(synced.len(), 1, "规则 {rule:?} 应只匹配皮卡鱼的规则枚举");
        assert_eq!(synced[0].engine_id, "pika");
        assert_eq!(synced[0].option, "Repetition Rule");
        assert_eq!(synced[0].value, expected);
        let pika = &config.engines[0];
        assert_eq!(
            pika.custom_options
                .get("Repetition Rule")
                .map(String::as_str),
            Some(expected)
        );
        assert!(!pika.custom_options.contains_key("Draw Rule"));
        assert!(!pika.custom_options.contains_key("Contempt"));
        // 重复同步同一个规则不产生多余改动。
        assert!(sync_rule_options(&mut config).is_empty());
    }

    // 世规：皮卡鱼没有 WorldRule，保持不动；另一个引擎的 "world-rule" 通过归一化匹配。
    config.game.rule = RuleSet::World;
    let synced = sync_rule_options(&mut config);
    assert_eq!(synced.len(), 1);
    assert_eq!(synced[0].engine_id, "world-engine");
    assert_eq!(synced[0].option, "Rule Set");
    assert_eq!(synced[0].value, "world-rule");
    assert_eq!(
        config.engines[1]
            .custom_options
            .get("Rule Set")
            .map(String::as_str),
        Some("world-rule")
    );
}

#[test]
fn module_normalization_and_ui_validation() {
    let mut config = AppConfig::default();
    config.ui.modules = vec![
        serde_json::from_value(json!({"id":"board","enabled":false,"zone":"right"})).unwrap(),
        serde_json::from_value(json!({"id":"board","enabled":true,"zone":"left"})).unwrap(),
        serde_json::from_value(json!({"id":"not-a-module","enabled":true,"zone":"main"})).unwrap(),
    ];
    config.normalize_modules();
    assert_eq!(config.ui.modules.len(), MODULE_IDS.len());
    assert_eq!(config.ui.modules[0].id, "board");
    assert_eq!(config.ui.modules[0].zone, ModuleZone::Right);
    assert!(!config.ui.modules[0].enabled);
    for id in MODULE_IDS {
        assert_eq!(
            config
                .ui
                .modules
                .iter()
                .filter(|pref| pref.id == id)
                .count(),
            1,
            "模块 {id} 恰好出现一次"
        );
    }
    // AppConfig::default 没有引擎，先检查 UI 校验分支。
    let mut bad_theme = config.clone();
    bad_theme.ui.theme = "neon".into();
    assert!(bad_theme
        .validate_structure()
        .unwrap_err()
        .contains("颜色主题"));
    let mut bad_density = config.clone();
    bad_density.ui.density = "huge".into();
    assert!(bad_density
        .validate_structure()
        .unwrap_err()
        .contains("界面密度"));
    let mut bad_language = config.clone();
    bad_language.ui.language = "fr-FR".into();
    assert!(bad_language
        .validate_structure()
        .unwrap_err()
        .contains("界面语言"));
    let mut bad_threshold = config.clone();
    bad_threshold.ui.cloud_score_threshold = 30_001;
    assert!(bad_threshold
        .validate_structure()
        .unwrap_err()
        .contains("分差阈值"));
    let mut missing_module = config.clone();
    missing_module.ui.modules.pop();
    assert!(missing_module
        .validate_structure()
        .unwrap_err()
        .contains("界面模块缺少"));
}

#[test]
fn run_snapshot_bakes_record_dirs_to_absolute_paths() {
    // 窗口会把运行快照写进 %TEMP%/enginepk/runs 再交给 CLI；快照里的相对棋谱目录
    // 必须已经被解析成配置目录下的绝对路径，否则棋谱会落进临时目录。
    let exe = std::env::current_exe()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let engine = |id: &str| {
        json!({
            "id": id,
            "name": id,
            "path": exe,
            "threads": 1,
            "hash_mb": 16
        })
    };
    let config: AppConfig = serde_json::from_value(json!({
        "engines": [engine("a"), engine("b")],
        "selected": ["a", "b"],
        "output_dir": "records",
        "game": {
            "record_dirs": {
                "red_win": "records/red_win",
                "black_win": "records/black_win",
                "draw": "records/draw"
            }
        }
    }))
    .unwrap();
    // 用系统临时目录构造绝对路径基：Windows 的 `D:/...` 在 Unix 上并不是绝对路径。
    let temp_root = std::env::temp_dir().join("enginepk-config-ui-bake");
    let base_buf = temp_root.join("install");
    let base = base_buf.as_path();
    let resolved = config.resolve(base).unwrap();
    let snapshot = resolved.to_config();
    let expected_red = base.join("records/red_win");
    let expected_black = base.join("records/black_win");
    let expected_draw = base.join("records/draw");
    assert_eq!(Path::new(&snapshot.game.record_dirs.red_win), expected_red);
    assert_eq!(
        Path::new(&snapshot.game.record_dirs.black_win),
        expected_black
    );
    assert_eq!(Path::new(&snapshot.game.record_dirs.draw), expected_draw);
    assert!(Path::new(&snapshot.game.record_dirs.red_win).is_absolute());

    // 快照写到任意临时目录后再被 CLI 读取：棋谱目录仍指向原来的安装目录。
    let snapshot_base_buf = temp_root.join("runs");
    let snapshot_base = snapshot_base_buf.as_path();
    let again = snapshot.resolve(snapshot_base).unwrap();
    assert_eq!(again.record_dirs.red_win, expected_red);
    assert_eq!(again.record_dirs.black_win, expected_black);
    assert_eq!(again.record_dirs.draw, expected_draw);
    assert_eq!(again.output_dir, base.join("records"));

    // 绝对棋谱目录原样保留。
    let mut absolute = config.clone();
    let absolute_red = base.join("custom-win");
    absolute.game.record_dirs.red_win = absolute_red.to_string_lossy().into_owned();
    let snapshot = absolute.resolve(base).unwrap().to_config();
    assert_eq!(
        Path::new(&snapshot.game.record_dirs.red_win),
        absolute_red.as_path()
    );
}
