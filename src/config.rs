//! 可序列化配置、路径解析与校验。窗口主配置和 CLI 共用同一份 JSON 模型。

use crate::engine::{EngineOption, OptionType};
use crate::opening::OpeningConfig;
use crate::schedule::{
    build_league_schedule, build_schedule_with_swap, league_total_games, ScheduledGame,
};
use crate::stats::SprtConfig;
use crate::variant::{RecordFormat, RuleSet};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn default_variant() -> String {
    "xiangqi".to_string()
}

fn default_protocol() -> String {
    "uci".to_string()
}

fn default_threads() -> u32 {
    1
}

fn default_hash_mb() -> u64 {
    16
}

fn default_output_dir() -> String {
    "records".to_string()
}

fn default_total_games() -> u32 {
    2
}

fn default_game_time_sec() -> u64 {
    300
}

fn default_increment_sec() -> u64 {
    2
}

fn default_startup_timeout_sec() -> u64 {
    15
}

fn default_max_plies() -> u32 {
    4000
}

fn default_record_formats() -> Vec<RecordFormat> {
    RecordFormat::all().to_vec()
}

fn default_true() -> bool {
    true
}

fn default_parallel_games() -> u32 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RecordDirs {
    pub red_win: String,
    pub black_win: String,
    pub draw: String,
}

impl Default for RecordDirs {
    fn default() -> Self {
        Self {
            red_win: "records/red_win".into(),
            black_win: "records/black_win".into(),
            draw: "records/draw".into(),
        }
    }
}

impl RecordDirs {
    pub fn under(root: &str) -> Self {
        let root = root.trim_end_matches(['/', '\\']);
        Self {
            red_win: format!("{root}/red_win"),
            black_win: format!("{root}/black_win"),
            draw: format!("{root}/draw"),
        }
    }

    pub fn flat(root: &str) -> Self {
        Self {
            red_win: root.to_string(),
            black_win: root.to_string(),
            draw: root.to_string(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct EngineConfig {
    pub id: String,
    pub name: String,
    /// 绝对路径，或相对于配置文件所在目录的路径。
    pub path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default = "default_protocol")]
    pub protocol: String,
    #[serde(default = "default_variant")]
    pub variant: String,
    #[serde(default = "default_threads")]
    pub threads: u32,
    #[serde(default = "default_hash_mb")]
    pub hash_mb: u64,
    /// 引擎自带选项；不包含单独管理的 Threads / Hash / Ponder。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub custom_options: BTreeMap<String, String>,
    /// 最近一次 UCI 探测缓存，供窗口离线渲染选项。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known_options: Vec<EngineOption>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub engine_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub engine_author: String,
}

impl EngineConfig {
    pub fn resolved_path(&self, base_dir: &Path) -> PathBuf {
        let path = Path::new(&self.path);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            base_dir.join(path)
        }
    }

    pub fn option_named(&self, name: &str) -> Option<&EngineOption> {
        self.known_options
            .iter()
            .find(|option| option.name.eq_ignore_ascii_case(name))
    }

    pub fn brief(&self) -> crate::events::EngineBrief {
        crate::events::EngineBrief {
            id: self.id.clone(),
            name: self.name.clone(),
            threads: self.threads,
            hash_mb: self.hash_mb,
        }
    }

    /// 小写协议名：`uci` 或 `ucci`。
    pub fn protocol_kind(&self) -> &'static str {
        if self.protocol.eq_ignore_ascii_case("ucci") {
            "ucci"
        } else {
            "uci"
        }
    }

    /// 若该引擎探测到的 UCI 选项中有规则枚举（如皮卡鱼 `Repetition Rule`），
    /// 按当前 `rule` 选择对应值写入 `custom_options`。返回被更新的选项名。
    /// 没有匹配选项/值时保持用户原设置不变。
    fn sync_rule_option(&mut self, rule: RuleSet) -> Option<(String, String)> {
        let option = self.known_options.iter().find(|option| {
            option.kind == OptionType::Combo
                && !option.vars.is_empty()
                && is_rule_option_name(&option.name)
                && option
                    .vars
                    .iter()
                    .any(|value| rule_value_matches(rule, value))
        })?;
        let value = option
            .vars
            .iter()
            .find(|value| rule_value_matches(rule, value))?
            .clone();
        if self.custom_options.get(&option.name) == Some(&value) {
            return None;
        }
        self.custom_options
            .insert(option.name.clone(), value.clone());
        Some((option.name.clone(), value))
    }
}

/// 一次自动匹配的结果，供界面提示/日志使用。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleOptionSync {
    pub engine_id: String,
    pub engine_name: String,
    pub option: String,
    pub value: String,
}

fn normalized_option_token(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || !ch.is_ascii())
        .flat_map(|ch| ch.to_lowercase())
        .collect()
}

fn is_rule_option_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("rule")
        || lower.contains("repetition")
        || name.contains("规则")
        || name.contains("棋规")
        || name.contains("重复")
}

/// 将 EnginePK 的棋规名与引擎自定义的规则枚举值对齐（大小写/连字符/空格不敏感）。
fn rule_value_matches(rule: RuleSet, value: &str) -> bool {
    let token = normalized_option_token(value);
    let aliases: &[&str] = match rule {
        RuleSet::Chinese => &["ChineseRule", "Chinese", "中国规则", "中规"],
        RuleSet::Asian => &["AsianRule", "Asian", "亚洲规则", "亚规"],
        RuleSet::TianTian => &[
            "SkyRule",
            "TianTianRule",
            "TiantianRule",
            "TianTian",
            "Sky",
            "天天象棋规则",
            "天天象棋",
        ],
        RuleSet::World => &["WorldRule", "World", "世界象棋规则", "世规"],
        RuleSet::Computer => &["ComputerRule", "Computer", "程序竞赛规则", "程序竞赛规"],
        RuleSet::AllowChase => &["AllowChase", "只禁长将"],
        RuleSet::NoJudgement => &["NoJudgement", "NoJudgment", "不判循环"],
    };
    aliases
        .iter()
        .any(|alias| normalized_option_token(alias) == token)
}

/// 将当前棋规同步到所有已探测到规则选项的引擎。
pub fn sync_rule_options(config: &mut AppConfig) -> Vec<RuleOptionSync> {
    let rule = config.game.rule;
    let mut changed = Vec::new();
    for engine in &mut config.engines {
        if let Some((option, value)) = engine.sync_rule_option(rule) {
            changed.push(RuleOptionSync {
                engine_id: engine.id.clone(),
                engine_name: engine.name.clone(),
                option,
                value,
            });
        }
    }
    changed
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LeagueConfig {
    /// 是否采用联赛轮转编排（关闭时使用原有的自定义总盘数循环赛）。
    pub enabled: bool,
    pub name: String,
    /// 每对引擎交手的循环次数（1=单循环，2=双循环……，1..=4）。
    pub legs: u32,
}

impl Default for LeagueConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            name: "EnginePK 联赛".into(),
            legs: 1,
        }
    }
}

impl LeagueConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("联赛名称不能为空".into());
        }
        if self.name.chars().count() > 60 {
            return Err("联赛名称不能超过 60 个字符".into());
        }
        if !(1..=4).contains(&self.legs) {
            return Err("联赛循环次数必须在 1～4 之间".into());
        }
        Ok(())
    }

    pub fn total_games(&self, engine_count: usize) -> Result<u32, String> {
        league_total_games(engine_count, self.legs)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GameConfig {
    /// 总盘数（所有已选引擎合计，恰好打这么多盘）。
    pub total_games: u32,
    /// 同一对引擎每次再次相遇时交换红黑方（默认开启）。关闭后按选中顺序固定红黑。
    pub swap_colors_each_game: bool,
    pub rule: RuleSet,
    /// 局时：双方各自的初始时间。
    pub game_time_sec: u64,
    /// 每走完一步加回的秒数，可填 0。
    pub increment_sec: u64,
    /// 步时上限（秒）。0 表示不额外限制，只受局时约束。
    pub move_time_sec: u64,
    /// 后台思考（UCI Ponder）。全局开关，对所有对局生效。
    pub ponder: bool,
    /// 引擎启动与握手超时。
    pub startup_timeout_sec: u64,
    /// 安全阀：达到此步数仍未按棋规终局则记和。
    pub max_plies: u32,
    /// 要导出的棋谱格式，至少一种。默认 PGN、TXT、JSON 全开。
    #[serde(default = "default_record_formats")]
    pub record_formats: Vec<RecordFormat>,
    /// 是否也保存和棋棋谱。默认开启：和棋与胜负局一样按结果分类归档。
    #[serde(default = "default_true")]
    pub record_draws: bool,
    /// 是否记录引擎原始通信日志与崩溃诊断。默认开启；关闭后新对局不会在
    /// 输出目录的 `logs/` 下创建任何引擎日志或 `crashes/` 诊断文件。
    #[serde(default = "default_true")]
    pub engine_logs: bool,
    /// 三种结果各自的输出文件夹（相对路径以配置文件所在目录解析）。
    #[serde(default)]
    pub record_dirs: RecordDirs,
    /// 可选的起始局面；窗口默认不设置，CLI 可用它做残局测试。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_fen: Option<String>,
    /// 开局库 / 随机开局。
    #[serde(default)]
    pub opening: OpeningConfig,
    /// SPRT 提前停止（仅在恰好两个已选引擎时生效）。
    #[serde(default)]
    pub sprt: SprtConfig,
    /// 统计置信水平（0.5..=0.999，默认 0.95 即 95% 置信区间）。
    pub confidence: f64,
    /// 联赛编排（轮转轮次/名称）。关闭时总盘数沿用自定义循环。
    #[serde(default)]
    pub league: LeagueConfig,
    /// 同时进行的对局批大小（1 = 顺序；2..=8 = 每批并行对弈，按赛程顺序统一记分）。
    #[serde(default = "default_parallel_games")]
    pub parallel_games: u32,
    /// 若犯规则强行变招：循环违例（长将 / 长捉等）时不直接判负，而是拒绝该着，
    /// 并要求同一方另选合法着法（通过 UCI `go ... searchmoves` 限制）。
    #[serde(default)]
    pub force_change_move: bool,
}

impl Default for GameConfig {
    fn default() -> Self {
        Self {
            total_games: default_total_games(),
            swap_colors_each_game: true,
            rule: RuleSet::Chinese,
            game_time_sec: default_game_time_sec(),
            increment_sec: default_increment_sec(),
            move_time_sec: 0,
            ponder: false,
            startup_timeout_sec: default_startup_timeout_sec(),
            max_plies: default_max_plies(),
            record_formats: default_record_formats(),
            record_draws: true,
            engine_logs: true,
            record_dirs: RecordDirs::default(),
            initial_fen: None,
            opening: OpeningConfig::default(),
            sprt: SprtConfig::default(),
            confidence: 0.95,
            league: LeagueConfig::default(),
            parallel_games: default_parallel_games(),
            force_change_move: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModuleZone {
    Left,
    Main,
    Right,
}

impl ModuleZone {
    pub fn label_zh(self) -> &'static str {
        match self {
            ModuleZone::Left => "左侧栏",
            ModuleZone::Main => "主区域",
            ModuleZone::Right => "右侧栏",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModulePref {
    pub id: String,
    pub enabled: bool,
    pub zone: ModuleZone,
}

pub const MODULE_IDS: [&str; 8] = [
    "engines",
    "board",
    "thoughts",
    "history",
    "records",
    "league",
    "stats",
    "diagnostics",
];

pub fn module_label_zh(id: &str) -> &'static str {
    match id {
        "engines" => "引擎与参数",
        "board" => "棋盘",
        "thoughts" => "思考过程",
        "history" => "对局记录",
        "records" => "棋谱导入与云库",
        "league" => "引擎联赛",
        "stats" => "批量测试统计",
        "diagnostics" => "引擎日志与诊断",
        _ => "未知模块",
    }
}

pub fn default_module_prefs() -> Vec<ModulePref> {
    let pref = |id: &str, zone: ModuleZone| ModulePref {
        id: id.to_string(),
        enabled: true,
        zone,
    };
    vec![
        pref("engines", ModuleZone::Left),
        pref("board", ModuleZone::Main),
        pref("thoughts", ModuleZone::Main),
        pref("league", ModuleZone::Main),
        pref("stats", ModuleZone::Main),
        pref("history", ModuleZone::Left),
        pref("records", ModuleZone::Left),
        // 引擎日志/诊断条目会随对局不断增长：固定在所有模块的最后。
        pref("diagnostics", ModuleZone::Left),
    ]
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct UiConfig {
    /// 界面语言：zh-CN（简体中文）或 en-US（English）。只影响窗口界面文本。
    pub language: String,
    /// 颜色主题：ink（墨玉）、midnight（夜蓝）、cinnabar（朱砂）、paper（宣纸）。
    pub theme: String,
    /// 样式/密度：comfortable（舒适）或 compact（紧凑）。
    pub density: String,
    /// 每个功能模块的开关与所在区域。
    pub modules: Vec<ModulePref>,
    /// 云库不平衡局面筛选阈值（红方视角分差的绝对值，云库分数单位）。
    pub cloud_score_threshold: i64,
    /// 程序运行期间阻止设备自动空闲睡眠（Windows/macOS 原生；Linux 使用 systemd-inhibit）。
    pub prevent_sleep: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            language: crate::i18n::ZH_CN.into(),
            theme: "ink".into(),
            density: "comfortable".into(),
            modules: default_module_prefs(),
            cloud_score_threshold: 150,
            prevent_sleep: false,
        }
    }
}

impl GameConfig {
    pub fn game_time_ms(&self) -> u64 {
        self.game_time_sec.saturating_mul(1000)
    }

    pub fn increment_ms(&self) -> u64 {
        self.increment_sec.saturating_mul(1000)
    }

    pub fn move_time_ms(&self) -> Option<u64> {
        (self.move_time_sec > 0).then(|| self.move_time_sec.saturating_mul(1000))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppConfig {
    pub variant: String,
    pub engines: Vec<EngineConfig>,
    /// 已勾选的引擎 ID，顺序影响首轮配对顺序。
    pub selected: Vec<String>,
    pub game: GameConfig,
    pub output_dir: String,
    #[serde(default)]
    pub ui: UiConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            variant: default_variant(),
            engines: Vec::new(),
            selected: Vec::new(),
            game: GameConfig::default(),
            output_dir: default_output_dir(),
            ui: UiConfig::default(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ResolvedRecordDirs {
    pub red_win: PathBuf,
    pub black_win: PathBuf,
    pub draw: PathBuf,
}

/// 路径已经解析成绝对路径、准备交给对战运行器的配置。
#[derive(Clone, Debug)]
pub struct ResolvedConfig {
    pub variant: String,
    pub engines: Vec<EngineConfig>,
    pub selected: Vec<String>,
    pub game: GameConfig,
    pub output_dir: PathBuf,
    pub record_dirs: ResolvedRecordDirs,
    pub ui: UiConfig,
    /// 配置文件所在目录（用于解析开局库等相对路径）。
    pub base_dir: PathBuf,
}

impl ResolvedConfig {
    pub fn selected_engines(&self) -> Vec<&EngineConfig> {
        self.selected
            .iter()
            .filter_map(|id| self.engines.iter().find(|engine| &engine.id == id))
            .collect()
    }

    pub fn engine(&self, id: &str) -> Option<&EngineConfig> {
        self.engines.iter().find(|engine| engine.id == id)
    }

    pub fn schedule(&self) -> Result<Vec<ScheduledGame>, String> {
        if self.game.league.enabled {
            self.game.league.validate()?;
            let schedule = build_league_schedule(&self.selected, self.game.league.legs)?;
            if self.game.total_games != schedule.len() as u32 {
                return Err(format!(
                    "联赛模式的总盘数应为 {} 场，当前配置为 {}；请在「引擎联赛」模块点击“应用联赛设置”或使用 CLI --league。",
                    schedule.len(),
                    self.game.total_games
                ));
            }
            Ok(schedule)
        } else {
            build_schedule_with_swap(
                &self.selected,
                self.game.total_games,
                self.game.swap_colors_each_game,
            )
        }
    }

    pub fn to_config(&self) -> AppConfig {
        let mut game = self.game.clone();
        // 运行快照会写到临时目录再交给 CLI；棋谱目录必须固化成绝对路径，
        // 否则 CLI 会按快照所在临时目录解析相对路径，棋谱会落进 %TEMP%。
        game.record_dirs = RecordDirs {
            red_win: self.record_dirs.red_win.to_string_lossy().into_owned(),
            black_win: self.record_dirs.black_win.to_string_lossy().into_owned(),
            draw: self.record_dirs.draw.to_string_lossy().into_owned(),
        };
        // GUI 把运行快照写到系统临时目录；快照里的相对开局库路径必须先按
        // 用户配置目录解析为绝对路径，否则 CLI 会在临时目录里找不到开局库。
        if let Some(raw) = game.opening.book_path.clone() {
            let path = Path::new(raw.trim());
            if !raw.trim().is_empty() && !path.is_absolute() {
                game.opening.book_path =
                    Some(self.base_dir.join(path).to_string_lossy().into_owned());
            }
        }
        AppConfig {
            variant: self.variant.clone(),
            engines: self.engines.clone(),
            selected: self.selected.clone(),
            game,
            output_dir: self.output_dir.to_string_lossy().into_owned(),
            ui: self.ui.clone(),
        }
    }

    /// 运行前检查：路径已经解析成绝对路径，验证文件与已知 UCI 范围。
    pub fn validate_runtime(&self) -> Result<(), String> {
        if self.variant != "xiangqi" {
            return Err(format!(
                "暂不支持棋种 '{}'；当前只内置 xiangqi",
                self.variant
            ));
        }
        if self.selected.len() < 2 {
            return Err("至少勾选两个引擎才能开始对战".into());
        }
        for id in &self.selected {
            let engine = self
                .engines
                .iter()
                .find(|engine| &engine.id == id)
                .ok_or_else(|| format!("找不到引擎 '{id}'"))?;
            let path = Path::new(&engine.path);
            if engine.path.trim().is_empty() {
                return Err(format!("引擎 '{}' 未填写可执行文件路径", engine.name));
            }
            if !path.is_file() {
                return Err(format!(
                    "找不到引擎可执行文件：{}（相对路径以配置文件所在目录为基准）",
                    path.display()
                ));
            }
            if engine.threads == 0 || engine.hash_mb == 0 {
                return Err(format!("引擎 '{}' 的 Threads/Hash 必须大于 0", engine.name));
            }
            if let Some(option) = engine.option_named("Threads") {
                if let Some(max) = option.max {
                    if engine.threads as u64 > max {
                        return Err(format!(
                            "引擎 '{}' 的 Threads={} 超过引擎上限 {}",
                            engine.name, engine.threads, max
                        ));
                    }
                }
            }
            if let Some(option) = engine.option_named("Hash") {
                if let Some(max) = option.max {
                    if engine.hash_mb > max {
                        return Err(format!(
                            "引擎 '{}' 的 Hash={} MB 超过引擎上限 {} MB",
                            engine.name, engine.hash_mb, max
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

impl AppConfig {
    /// 按当前配置生成对局编排：联赛模式使用真正的轮转赛程，否则沿用自定义循环。
    pub fn schedule(&self) -> Result<Vec<ScheduledGame>, String> {
        if self.game.league.enabled {
            self.game.league.validate()?;
            let schedule = build_league_schedule(&self.selected, self.game.league.legs)?;
            let expected = schedule.len() as u32;
            if self.game.total_games != expected {
                return Err(format!(
                    "联赛模式的总盘数应为 {expected} 场（{} 个引擎，{} 个循环），当前配置为 {}；请在「引擎联赛」模块点击“应用联赛设置”或使用 CLI --league。",
                    self.selected.len(),
                    self.game.league.legs,
                    self.game.total_games
                ));
            }
            Ok(schedule)
        } else {
            build_schedule_with_swap(
                &self.selected,
                self.game.total_games,
                self.game.swap_colors_each_game,
            )
        }
    }

    /// 输出目录（`output_dir` 未规范化时以配置目录为基准）。
    pub fn resolved_output_dir(&self, base_dir: &Path) -> PathBuf {
        let out = Path::new(&self.output_dir);
        if out.is_absolute() {
            out.to_path_buf()
        } else {
            base_dir.join(out)
        }
    }

    /// 读取配置，返回配置与它所在目录（用于解析相对路径）。
    pub fn load(path: &Path) -> Result<(Self, PathBuf), String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("无法读取配置 {}：{e}", path.display()))?;
        let mut config: AppConfig = serde_json::from_str(&text)
            .map_err(|e| format!("配置 JSON 无效 {}：{e}", path.display()))?;
        config.normalize_modules();
        let base_dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        Ok((config, base_dir))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("无法创建配置目录 {}：{e}", parent.display()))?;
            }
        }
        let text =
            serde_json::to_string_pretty(self).map_err(|e| format!("无法序列化配置：{e}"))?;
        fs::write(path, text + "\n").map_err(|e| format!("无法写入配置 {}：{e}", path.display()))
    }

    /// 把相对路径解析到配置文件目录，并校验所有运行前置条件。
    pub fn resolve(&self, base_dir: &Path) -> Result<ResolvedConfig, String> {
        self.validate_structure()?;
        let mut engines = self.engines.clone();
        for engine in &mut engines {
            let path = engine.resolved_path(base_dir);
            engine.path = path.to_string_lossy().into_owned();
        }
        let out = Path::new(&self.output_dir);
        let output_dir = if out.is_absolute() {
            out.to_path_buf()
        } else {
            base_dir.join(out)
        };
        let resolve_record = |raw: &str| {
            let path = Path::new(raw);
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                base_dir.join(path)
            }
        };
        let record_dirs = ResolvedRecordDirs {
            red_win: resolve_record(&self.game.record_dirs.red_win),
            black_win: resolve_record(&self.game.record_dirs.black_win),
            draw: resolve_record(&self.game.record_dirs.draw),
        };
        let resolved = ResolvedConfig {
            variant: self.variant.clone(),
            engines,
            selected: self.selected.clone(),
            game: self.game.clone(),
            output_dir,
            record_dirs,
            ui: self.ui.clone(),
            base_dir: base_dir.to_path_buf(),
        };
        resolved.validate_runtime()?;
        Ok(resolved)
    }

    /// 补齐/去重模块首选项；兼容旧配置或缺失某个模块。
    pub fn normalize_modules(&mut self) {
        // 旧版把“引擎管理”和“引擎参数”拆成两个模块。升级时合并为一个
        // “引擎与参数”模块：只要旧引擎参数模块开启，整合模块就保持开启。
        let legacy_parameters_enabled = self
            .ui
            .modules
            .iter()
            .any(|pref| pref.id == "parameters" && pref.enabled);
        let mut seen = std::collections::HashSet::new();
        self.ui
            .modules
            .retain(|pref| MODULE_IDS.contains(&pref.id.as_str()) && seen.insert(pref.id.clone()));
        for default in default_module_prefs() {
            if !seen.contains(&default.id) {
                self.ui.modules.push(default);
            }
        }
        if legacy_parameters_enabled {
            if let Some(engines) = self.ui.modules.iter_mut().find(|pref| pref.id == "engines") {
                engines.enabled = true;
            }
        }
        // 旧存档的模块顺序可能把“引擎日志与诊断”夹在左侧栏中间；
        // 诊断日志会持续增长，统一移到最后，避免把对局记录/棋谱挤到下面。
        if let Some(index) = self
            .ui
            .modules
            .iter()
            .position(|pref| pref.id == "diagnostics")
        {
            let diagnostics = self.ui.modules.remove(index);
            self.ui.modules.push(diagnostics);
        }
    }

    pub fn validate_structure(&self) -> Result<(), String> {
        if self.variant != "xiangqi" {
            return Err(format!(
                "暂不支持棋种 '{}'；当前只内置 xiangqi（接口已为其他棋种预留）",
                self.variant
            ));
        }
        let game = &self.game;
        if game.total_games == 0 || game.total_games > 100_000 {
            return Err("总盘数必须在 1 到 100000 之间".into());
        }
        if game.game_time_sec == 0 || game.game_time_sec > 86_400 {
            return Err("局时必须在 1 秒到 24 小时之间".into());
        }
        if game.increment_sec > 3_600 {
            return Err("每步加秒必须在 0 到 3600 之间".into());
        }
        if game.move_time_sec > 86_400 {
            return Err("步时上限不能超过 24 小时（0 表示不限）".into());
        }
        if game.max_plies < 4 {
            return Err("安全步数上限不能小于 4".into());
        }
        game.opening.validate()?;
        if !(0.5..=0.999).contains(&game.confidence) || !game.confidence.is_finite() {
            return Err("统计置信水平必须在 0.5 到 0.999 之间".into());
        }
        if !(1..=8).contains(&game.parallel_games) {
            return Err("并行对局数必须在 1 到 8 之间".into());
        }
        if game.sprt.enabled && self.selected.len() != 2 {
            return Err("SPRT 提前停止仅在恰好两个已选引擎时可用".into());
        }
        game.sprt.validate()?;
        if game.record_formats.is_empty() {
            return Err("至少选择一种棋谱格式（PGN / TXT / JSON）".into());
        }
        let mut formats = std::collections::HashSet::new();
        for format in &game.record_formats {
            if !formats.insert(*format) {
                return Err(format!("棋谱格式 '{}' 重复", format.code()));
            }
        }
        if !(1..=120).contains(&game.startup_timeout_sec) {
            return Err("引擎启动超时必须在 1 到 120 秒之间".into());
        }
        if self.output_dir.trim().is_empty() {
            return Err("棋谱输出目录不能为空".into());
        }
        let record_dirs = &game.record_dirs;
        if record_dirs.red_win.trim().is_empty()
            || record_dirs.black_win.trim().is_empty()
            || record_dirs.draw.trim().is_empty()
        {
            return Err("红胜、黑胜、和棋的棋谱文件夹都不能为空".into());
        }
        if !["ink", "midnight", "cinnabar", "paper"].contains(&self.ui.theme.as_str()) {
            return Err(format!("未知颜色主题 '{}'", self.ui.theme));
        }
        if !["comfortable", "compact"].contains(&self.ui.density.as_str()) {
            return Err(format!("未知界面密度 '{}'", self.ui.density));
        }
        if !crate::i18n::LANGUAGES
            .iter()
            .any(|(code, _)| *code == self.ui.language)
        {
            return Err(format!("未知界面语言 '{}'", self.ui.language));
        }
        if !(0..=30_000).contains(&self.ui.cloud_score_threshold) {
            return Err("云库分差阈值必须在 0 到 30000 之间".into());
        }
        for id in MODULE_IDS {
            if !self.ui.modules.iter().any(|pref| pref.id == id) {
                return Err(format!("界面模块缺少 '{id}'"));
            }
        }
        if self.selected.len() < 2 {
            return Err("至少勾选两个引擎才能开始对战".into());
        }
        let mut seen_ids = std::collections::HashSet::new();
        for engine in &self.engines {
            if engine.id.trim().is_empty() || engine.name.trim().is_empty() {
                return Err("引擎的 ID 与显示名不能为空".into());
            }
            if !seen_ids.insert(engine.id.clone()) {
                return Err(format!("引擎 ID '{}' 重复", engine.id));
            }
            if !matches!(
                engine.protocol.to_ascii_lowercase().as_str(),
                "uci" | "ucci"
            ) {
                return Err(format!(
                    "引擎 '{}' 的协议 '{}' 不受支持；可选 uci / ucci",
                    engine.name, engine.protocol
                ));
            }
            if engine.variant != self.variant {
                return Err(format!("引擎 '{}' 的棋种与配置不一致", engine.name));
            }
            if engine.threads == 0 {
                return Err(format!("引擎 '{}' 的线程数必须至少为 1", engine.name));
            }
            if engine.hash_mb == 0 {
                return Err(format!("引擎 '{}' 的 Hash 必须至少为 1 MB", engine.name));
            }
        }
        let mut seen_selected = std::collections::HashSet::new();
        for id in &self.selected {
            if !seen_selected.insert(id) {
                return Err(format!("已选引擎列表重复包含 '{id}'"));
            }
            if !self.engines.iter().any(|engine| &engine.id == id) {
                return Err(format!("已选引擎 '{id}' 不存在于引擎列表"));
            }
        }
        // 也复用总盘数/配对校验（联赛模式会同时验证总盘数与轮转赛程一致）。
        game.league.validate()?;
        self.schedule()?;
        Ok(())
    }

    pub fn validate_runtime(&self) -> Result<(), String> {
        self.validate_structure()?;
        for id in &self.selected {
            let engine = self
                .engines
                .iter()
                .find(|engine| &engine.id == id)
                .ok_or_else(|| format!("找不到引擎 '{id}'"))?;
            let path = Path::new(&engine.path);
            if engine.path.trim().is_empty() {
                return Err(format!("引擎 '{}' 未填写可执行文件路径", engine.name));
            }
            if !path.is_file() {
                return Err(format!(
                    "找不到引擎可执行文件：{}（请检查路径；相对路径以配置文件所在目录为基准）",
                    path.display()
                ));
            }
            if let Some(option) = engine.option_named("Threads") {
                if let Some(max) = option.max {
                    if engine.threads as u64 > max {
                        return Err(format!(
                            "引擎 '{}' 的 Threads={} 超过引擎上限 {}",
                            engine.name, engine.threads, max
                        ));
                    }
                }
            }
            if let Some(option) = engine.option_named("Hash") {
                if let Some(max) = option.max {
                    if engine.hash_mb > max {
                        return Err(format!(
                            "引擎 '{}' 的 Hash={} MB 超过引擎上限 {} MB",
                            engine.name, engine.hash_mb, max
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// 生成首次使用的配置：本软件不内置任何引擎，返回空引擎列表，
    /// 由用户通过窗口“添加引擎”或 `enginepk init --engine <EXE>` 自行登记。
    pub fn default_for(_base_dir: &Path) -> Self {
        Self::default()
    }
}
