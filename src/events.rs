//! CLI 与窗口之间的 JSONL 事件契约。窗口只读取这些事件，不直接接触棋规/引擎。

use crate::variant::{Color, EndReason, RuleSet};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchState {
    Initializing,
    Running,
    Pausing,
    Paused,
    Stopping,
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameResult {
    RedWin,
    BlackWin,
    Draw,
}

impl GameResult {
    pub fn pgn(self) -> &'static str {
        match self {
            GameResult::RedWin => "1-0",
            GameResult::BlackWin => "0-1",
            GameResult::Draw => "1/2-1/2",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            GameResult::RedWin => "红胜",
            GameResult::BlackWin => "黑胜",
            GameResult::Draw => "和棋",
        }
    }

    pub fn winner(self) -> Option<Color> {
        match self {
            GameResult::RedWin => Some(Color::Red),
            GameResult::BlackWin => Some(Color::Black),
            GameResult::Draw => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineBrief {
    pub id: String,
    pub name: String,
    pub threads: u32,
    pub hash_mb: u64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct TimeControlBrief {
    pub game_time_ms: u64,
    pub increment_ms: u64,
    pub move_time_ms: Option<u64>,
    pub ponder: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScheduledSummary {
    pub game: u32,
    pub round: u32,
    pub red: String,
    pub black: String,
}

/// UCI `info` 的结构化子集；原始终由 `Thinking.raw` 完整保留。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SearchInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub depth: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seldepth: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub multipv: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nodes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nps: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hashfull: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pv: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScoreRow {
    pub engine_id: String,
    pub name: String,
    pub games: u32,
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
    pub points: f64,
    pub red_games: u32,
    pub black_games: u32,
}

/// 一条 stdout JSONL 事件。字段名稳定，窗口 `enginepk-gui` 直接反序列化此枚举。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MatchEvent {
    Status {
        state: MatchState,
        #[serde(skip_serializing_if = "Option::is_none")]
        game: Option<u32>,
        finished_games: u32,
        total_games: u32,
        message: String,
    },
    MatchStart {
        software: String,
        version: String,
        variant: String,
        rule: RuleSet,
        total_games: u32,
        time_control: TimeControlBrief,
        engines: Vec<EngineBrief>,
        schedule: Vec<ScheduledSummary>,
    },
    GameStart {
        game: u32,
        total_games: u32,
        round: u32,
        red: EngineBrief,
        black: EngineBrief,
        rule: RuleSet,
        initial_fen: String,
        time_control: TimeControlBrief,
    },
    EngineReady {
        game: u32,
        side: Color,
        name: String,
        author: String,
        option_count: usize,
        threads: u32,
        hash_mb: u64,
        ponder_supported: bool,
        ponder_enabled: bool,
    },
    TurnStart {
        game: u32,
        ply: u32,
        move_number: u32,
        side: Color,
        remaining_ms: u64,
        move_time_ms: Option<u64>,
        budget_ms: u64,
        ponderhit: bool,
    },
    Thinking {
        game: u32,
        side: Color,
        name: String,
        ply: u32,
        pondering: bool,
        final_info: bool,
        /// 引擎原始 UCI info 行（保留给调试/JSONL 消费者；界面不直接显示）。
        raw: String,
        /// 面向前台的中文摘要：`NPS 1,234,567 · 推测步：炮二平五 马8进7 …`。
        summary: String,
        /// 主变着法转换后的中文纵线记谱（最多前 12 步）。
        pv_notation: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        info: Option<SearchInfo>,
    },
    MovePlayed {
        game: u32,
        ply: u32,
        move_number: u32,
        side: Color,
        uci: String,
        notation: String,
        fen: String,
        remaining_ms: u64,
        elapsed_ms: u64,
        captured: bool,
        check: bool,
        by_ponderhit: bool,
    },
    GameEnd {
        game: u32,
        result: GameResult,
        winner: Option<Color>,
        reason: EndReason,
        reason_label: String,
        detail: String,
        plies: u32,
        /// 本盘实际导出的全部棋谱文件（每种格式一个；可能为空）。
        record_paths: Vec<String>,
        /// 本盘棋谱所在的分类目录（若实际写了文件）。
        record_dir: Option<String>,
        remaining_ms: [u64; 2],
    },
    Progress {
        finished_games: u32,
        total_games: u32,
        decided: u32,
        draws: u32,
        red_wins: u32,
        black_wins: u32,
        scoreboard: Vec<ScoreRow>,
    },
    Log {
        level: String,
        message: String,
    },
    MatchEnd {
        total_games: u32,
        finished_games: u32,
        decided: u32,
        draws: u32,
        red_wins: u32,
        black_wins: u32,
        aborted: bool,
        records: Vec<String>,
        scoreboard: Vec<ScoreRow>,
        elapsed_ms: u64,
    },
    Error {
        message: String,
        fatal: bool,
    },
}
