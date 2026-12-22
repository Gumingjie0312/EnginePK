//! CLI 与窗口之间的 JSONL 事件契约。窗口只读取这些事件，不直接接触棋规/引擎。

use crate::stats::MatchStats;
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

/// 一步棋的引擎评估（用于评估曲线与复盘）。`cp` / `mate` 均以红方视角为正；
/// `mate` 为正表示红方胜，为负表示黑方胜；`cp` 与 `mate` 至少一个存在。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvaluationPoint {
    pub ply: u32,
    pub side: Color,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cp: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mate: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_move: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_notation: Option<String>,
}

/// 停止时保存的未完成棋谱着法快照（供“继续上次对局”从当前盘面续下）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeMove {
    pub ply: u32,
    pub side: Color,
    pub uci: String,
    pub notation: String,
    pub check: bool,
}

impl EvaluationPoint {
    /// 把 `cp N` / `mate N` 字符串（行棋方视角）转为红方视角。
    pub fn from_score(score: &str, side: Color, ply: u32, depth: Option<u32>) -> Option<Self> {
        let mut parts = score.split_whitespace();
        let kind = parts.next()?;
        let value: i32 = parts.next()?.parse().ok()?;
        let sign = if side == Color::Red { 1 } else { -1 };
        let mut point = Self {
            ply,
            side,
            cp: None,
            mate: None,
            depth,
            best_move: None,
            best_notation: None,
        };
        match kind {
            "cp" => point.cp = Some(value.saturating_mul(sign)),
            "mate" => point.mate = Some(value.saturating_mul(sign)),
            _ => return None,
        }
        Some(point)
    }

    /// 转为绘图用的连续分数（单位近似 centipawn）：杀棋映射到 ±(1000 + 余步)。
    pub fn plot_value(&self) -> f64 {
        if let Some(cp) = self.cp {
            return (cp as f64).clamp(-1000.0, 1000.0);
        }
        if let Some(mate) = self.mate {
            let steps = mate.unsigned_abs().min(60) as f64;
            let sign = if mate >= 0 { 1.0 } else { -1.0 };
            return sign * (1000.0 + 60.0 - steps);
        }
        0.0
    }

    /// 指定一方视角的绘图值：红方视角为 `plot_value`，黑方视角取相反数。
    pub fn plot_value_for(&self, side: Color) -> f64 {
        if side == Color::Red {
            self.plot_value()
        } else {
            -self.plot_value()
        }
    }

    /// 指定一方视角的人类可读评分（正数表示该方占优）。
    pub fn display_for(&self, side: Color) -> String {
        let sign = if side == Color::Red { 1 } else { -1 };
        if let Some(mate) = self.mate {
            let mate = mate * sign;
            if mate > 0 {
                return format!("{}胜（{} 步）", side.label_zh(), mate);
            }
            return format!("{}负（{} 步）", side.label_zh(), mate.abs());
        }
        let cp = self.cp.unwrap_or(0) * sign;
        format!("{:+.2}", cp as f64 / 100.0)
    }

    /// 人类可读的评估：`+1.25` / `-0.30` / `红胜(3步)` / `黑胜(5步)`。
    pub fn display(&self) -> String {
        if let Some(mate) = self.mate {
            if mate > 0 {
                return format!("红胜（{mate} 步）");
            }
            return format!("黑胜（{} 步）", mate.abs());
        }
        let cp = self.cp.unwrap_or(0);
        format!("{:+.2}", cp as f64 / 100.0)
    }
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
        #[serde(default)]
        opening: Option<String>,
        time_control: TimeControlBrief,
        /// 续下未完成棋谱时：已经走过的着法快照；新对局为空。
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        resume_moves: Vec<ResumeMove>,
        /// 续下时恢复评估曲线。
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        resume_evaluations: Vec<EvaluationPoint>,
        /// 续下时恢复双方剩余时间（毫秒）；新对局为 None。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resume_clocks_ms: Option<[u64; 2]>,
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
        #[serde(default)]
        stats: Option<MatchStats>,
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
        #[serde(default)]
        stats: Option<MatchStats>,
    },
    /// 引擎日志文件位置及崩溃诊断（若发生）。
    EngineDiagnostic {
        game: u32,
        side: Color,
        name: String,
        log_path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        crash_path: Option<String>,
        #[serde(default)]
        summary: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tail: Vec<String>,
    },
    Error {
        message: String,
        fatal: bool,
    },
}
