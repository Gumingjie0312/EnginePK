//! 棋种抽象。
//!
//! 对战调度、引擎进程、计时与窗口事件都不认识“象棋棋子”。它们只通过
//! [`Variant`] 取得初始局面、合法性、裁决、记谱和协议命令。新增棋种时实现
//! 这个 trait，并在 `AnyVariant` 中登记即可。

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

pub mod xiangqi;

pub use xiangqi::{Xiangqi, XiangqiMove, XiangqiPosition, CYCLE_LIMIT_PLIES};

/// 红/黑在通用接口里也代表先手/后手。国际象棋可把 Red 映射为 White。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Color {
    Red,
    Black,
}

impl Color {
    pub fn opposite(self) -> Self {
        match self {
            Color::Red => Color::Black,
            Color::Black => Color::Red,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Color::Red => 0,
            Color::Black => 1,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Color::Red => "red",
            Color::Black => "black",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Color::Red => "红方",
            Color::Black => "黑方",
        }
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 可程序化的循环棋规。全部规则都是“简化版”，边界见 docs/RULES.md。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RuleSet {
    /// 中规（简化）：第三次重复时，把循环内每一步判为将/捉/闲；
    /// 长将最重，长捉次之；重的一方判负，同等判和。
    #[default]
    Chinese,
    /// 亚规（简化）：第二次重复即可处罚单方长将、或长捉同一子；其余三次重复判和。
    Asian,
    /// 天天象棋规则（简化）：单方长将按一子 6 / 两子 12 / 三子以上 18 回合；
    /// 长捉同一子 6 回合；一将一捉交替按 12 / 18 回合；互长将/互长捉 6 次和；
    /// 非将非捉局面第五次出现和；总步数 400 步和。
    #[serde(rename = "tian_tian")]
    TianTian,
    /// 世界象棋规则（简化）：第三次重复才裁决；只处罚纯长将或长捉同一子，
    /// 一将一捉、轮捉不同子均允许。
    World,
    /// 程序竞赛约定（简化）：第三次重复；长将 > 长捉 > 将捉混循环 > 闲。
    Computer,
    /// 只禁止长将（简化）；其余循环着法允许，第三次重复判和。
    #[serde(rename = "allow_chase")]
    AllowChase,
    /// 不判循环责任；同一局面重复不直接终局，只受自然限着与安全上限约束。
    #[serde(rename = "no_judgement")]
    NoJudgement,
}

impl RuleSet {
    pub fn code(self) -> &'static str {
        match self {
            RuleSet::Chinese => "chinese",
            RuleSet::Asian => "asian",
            RuleSet::TianTian => "tian_tian",
            RuleSet::World => "world",
            RuleSet::Computer => "computer",
            RuleSet::AllowChase => "allow_chase",
            RuleSet::NoJudgement => "no_judgement",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            RuleSet::Chinese => "中规（简化）",
            RuleSet::Asian => "亚规（简化）",
            RuleSet::TianTian => "天天象棋规则（简化）",
            RuleSet::World => "世规（简化）",
            RuleSet::Computer => "程序竞赛规（简化）",
            RuleSet::AllowChase => "只禁长将（简化）",
            RuleSet::NoJudgement => "不判循环（简化）",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            RuleSet::Chinese => "中规",
            RuleSet::Asian => "亚规",
            RuleSet::TianTian => "天天象棋",
            RuleSet::World => "世规",
            RuleSet::Computer => "程序竞赛规",
            RuleSet::AllowChase => "只禁长将",
            RuleSet::NoJudgement => "不判循环",
        }
    }

    pub fn all() -> [RuleSet; 7] {
        [
            RuleSet::Chinese,
            RuleSet::Asian,
            RuleSet::TianTian,
            RuleSet::World,
            RuleSet::Computer,
            RuleSet::AllowChase,
            RuleSet::NoJudgement,
        ]
    }

    /// 供设置面板悬停解释的规则摘要。
    pub fn summary_zh(self) -> &'static str {
        match self {
            RuleSet::Chinese => {
                "同一局面第三次出现时裁决：长将 / 将捉循环 > 长捉 > 闲。循环内每步都捉（可捉不同子）即长捉；责任重者负，同等判和。"
            }
            RuleSet::Asian => {
                "同一局面第二次出现即可处罚单方长将或长捉同一子；一将一捉、轮捉不同子允许；未决出时第三次重复判和。"
            }
            RuleSet::TianTian => {
                "参考天天象棋官方棋规（简化）：单方一子长将限 6 回合、两子 12、三子及以上 18；长捉同一子限 6 回合；一子将捉交替限 12、多子交替限 18。双方互长将或互长捉同一子满 6 次判和；非将非捉局面第 5 次出现判和；无进攻子力和 60 回合自然限着判和；总 400 步判和。实际为确定性简化裁决，不是腾讯官方裁判器。"
            }
            RuleSet::World => {
                "世界象棋规则（简化）：第三次重复才裁决；只处罚纯长将、或每步都捉同一枚棋子的长捉；一将一捉等允许。"
            }
            RuleSet::Computer => {
                "程序竞赛约定（简化）：第三次重复；纯长将 > 纯长捉 > 将捉混合循环 / 一将一捉 > 闲；责任重者负，同等判和。"
            }
            RuleSet::AllowChase => {
                "只禁止单方长将（第二次出现即可处罚）；长捉及其他循环允许，第三次重复判和。"
            }
            RuleSet::NoJudgement => {
                "不判长将、长捉等循环责任；重复不直接判和，直到 60 回合自然限着或安全步数上限。"
            }
        }
    }
}

impl fmt::Display for RuleSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// 可导出的棋谱格式。具体渲染由各 [`Variant`] 实现，调度/导出层只决定格式集合与目录。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RecordFormat {
    /// ICCS/UCI 坐标 + 中文纵线注释的标准 PGN。
    Pgn,
    /// 方便直接阅读的中文记谱文本。
    Txt,
    /// 含标签、ICCS、中文记谱、结果的 UTF-8 JSON，方便二次处理。
    Json,
}

impl RecordFormat {
    pub fn all() -> [RecordFormat; 3] {
        [RecordFormat::Pgn, RecordFormat::Txt, RecordFormat::Json]
    }

    pub fn code(self) -> &'static str {
        match self {
            RecordFormat::Pgn => "pgn",
            RecordFormat::Txt => "txt",
            RecordFormat::Json => "json",
        }
    }

    pub fn extension(self) -> &'static str {
        self.code()
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            RecordFormat::Pgn => "PGN（ICCS + 中文注释）",
            RecordFormat::Txt => "TXT（中文记谱文本）",
            RecordFormat::Json => "JSON（结构化数据）",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_lowercase().as_str() {
            "pgn" => Some(RecordFormat::Pgn),
            "txt" | "text" => Some(RecordFormat::Txt),
            "json" => Some(RecordFormat::Json),
            _ => None,
        }
    }
}

impl fmt::Display for RecordFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl FromStr for RecordFormat {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_code(s).ok_or_else(|| format!("未知棋谱格式 '{s}'，可选 pgn / txt / json"))
    }
}

/// 规则层可以给出的终局。引擎异常、超时、非法着由对战层补充。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Verdict {
    Win { winner: Color, reason: EndReason },
    Draw { reason: EndReason },
}

impl Verdict {
    pub fn reason(&self) -> EndReason {
        match self {
            Verdict::Win { reason, .. } | Verdict::Draw { reason } => *reason,
        }
    }

    pub fn winner(&self) -> Option<Color> {
        match self {
            Verdict::Win { winner, .. } => Some(*winner),
            Verdict::Draw { .. } => None,
        }
    }
}

/// 终局原因。`time_forfeit` / `illegal_move` / `engine_error` 由对战层生成。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    Checkmate,
    Stalemate,
    PerpetualCheck,
    PerpetualChase,
    CycleViolation,
    ThreefoldRepetition,
    FivefoldRepetition,
    RepetitionDraw,
    SixtyMoveRule,
    TianTianMoveLimit,
    InsufficientMaterial,
    MoveLimit,
    TimeForfeit,
    IllegalMove,
    EngineError,
}

impl EndReason {
    pub fn code(self) -> &'static str {
        match self {
            EndReason::Checkmate => "checkmate",
            EndReason::Stalemate => "stalemate",
            EndReason::PerpetualCheck => "perpetual_check",
            EndReason::PerpetualChase => "perpetual_chase",
            EndReason::CycleViolation => "cycle_violation",
            EndReason::ThreefoldRepetition => "threefold_repetition",
            EndReason::FivefoldRepetition => "fivefold_repetition",
            EndReason::RepetitionDraw => "repetition_draw",
            EndReason::SixtyMoveRule => "sixty_move_rule",
            EndReason::TianTianMoveLimit => "tian_tian_move_limit",
            EndReason::InsufficientMaterial => "insufficient_material",
            EndReason::MoveLimit => "move_limit",
            EndReason::TimeForfeit => "time_forfeit",
            EndReason::IllegalMove => "illegal_move",
            EndReason::EngineError => "engine_error",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            EndReason::Checkmate => "将死",
            EndReason::Stalemate => "困毙",
            EndReason::PerpetualCheck => "长将判负",
            EndReason::PerpetualChase => "长捉判负",
            EndReason::CycleViolation => "循环违例判负",
            EndReason::ThreefoldRepetition => "三次重复 · 和棋",
            EndReason::FivefoldRepetition => "五次重复 · 和棋",
            EndReason::RepetitionDraw => "循环上限 · 和棋",
            EndReason::SixtyMoveRule => "六十回合自然限着 · 和棋",
            EndReason::TianTianMoveLimit => "天天象棋 200 回合上限 · 和棋",
            EndReason::InsufficientMaterial => "双方均无取胜可能 · 和棋",
            EndReason::MoveLimit => "安全步数上限 · 和棋",
            EndReason::TimeForfeit => "超时判负",
            EndReason::IllegalMove => "非法着法判负",
            EndReason::EngineError => "引擎异常判负",
        }
    }

    pub fn is_draw(self) -> bool {
        matches!(
            self,
            EndReason::ThreefoldRepetition
                | EndReason::FivefoldRepetition
                | EndReason::RepetitionDraw
                | EndReason::SixtyMoveRule
                | EndReason::TianTianMoveLimit
                | EndReason::InsufficientMaterial
                | EndReason::MoveLimit
        )
    }
}

/// 传给 `go` 的毫秒时钟。`increment` 是走完一步后加回的时间。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClockState {
    pub remaining_ms: [u64; 2],
    pub increment_ms: u64,
    pub move_time_ms: Option<u64>,
}

impl ClockState {
    pub fn remaining(&self, color: Color) -> u64 {
        self.remaining_ms[color.index()]
    }

    pub fn go_command(&self, ponder: bool) -> String {
        let mut cmd = String::from("go");
        if ponder {
            cmd.push_str(" ponder");
        }
        cmd.push_str(&format!(
            " wtime {} btime {} winc {} binc {}",
            self.remaining_ms[0], self.remaining_ms[1], self.increment_ms, self.increment_ms
        ));
        if let Some(ms) = self.move_time_ms {
            cmd.push_str(&format!(" movetime {ms}"));
        }
        cmd
    }
}

/// 应用一步后的结果，用于思考流、棋谱注释与裁决。
#[derive(Clone, Debug)]
pub struct AppliedMove<P> {
    pub position: P,
    pub captured: bool,
    pub gives_check: bool,
    pub notation: String,
}

/// 只读对局轨迹。`positions.len() == moves.len() + 1`。
#[derive(Clone, Copy)]
pub struct GameView<'a, P, M> {
    pub initial: &'a P,
    pub positions: &'a [P],
    pub moves: &'a [M],
}

/// 导出棋谱需要的元数据（与引擎/棋种无关）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecordMeta {
    pub event: String,
    pub site: String,
    pub date: String,
    pub round: u32,
    pub game_number: u32,
    pub red: String,
    pub black: String,
    pub result: String,
    pub termination: String,
    pub termination_code: String,
    pub detail: String,
    pub rule: String,
    pub initial_fen: String,
    pub time_control: String,
    pub red_time_ms: u64,
    pub black_time_ms: u64,
    pub event_software: String,
    /// 每步的前台搜索评估（红方视角），用于评估曲线与复盘；无评估时为空。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evaluations: Vec<crate::events::EvaluationPoint>,
}

/// 一个棋种需要向通用对战层提供的全部能力。
///
/// 复杂逻辑都在自带类型内部；调度层只操作这些方法。`Position`/`Move`
/// 不要求序列化，因为引擎通信只传走法字符串与 FEN，记录由本 trait 渲染。
pub trait Variant: Send + Sync {
    type Position: Clone + Send + Sync;
    type Move: Clone + Send + Sync;

    fn id(&self) -> &'static str;
    fn display_name(&self) -> &'static str;
    fn initial_position(&self) -> Self::Position;
    fn initial_fen(&self) -> String;
    fn parse_fen(&self, fen: &str) -> Result<Self::Position, String>;
    fn position_fen(&self, position: &Self::Position) -> String;
    fn side_to_move(&self, position: &Self::Position) -> Color;
    fn parse_move(&self, position: &Self::Position, text: &str) -> Result<Self::Move, String>;
    fn move_text(&self, position: &Self::Position, mv: &Self::Move) -> String;
    fn apply_move(
        &self,
        position: &Self::Position,
        mv: &Self::Move,
    ) -> Result<AppliedMove<Self::Position>, String>;
    fn legal_moves(&self, position: &Self::Position) -> Vec<Self::Move>;
    fn judge(
        &self,
        view: GameView<'_, Self::Position, Self::Move>,
        rule: RuleSet,
    ) -> Option<Verdict>;
    /// 把引擎主变（UCI 着法字符串）转换为该棋种的中文/可读记谱。
    /// 默认空实现；象棋必须实现以便窗口显示“推测步”。
    fn pv_notation(&self, _position: &Self::Position, _pv: &[String]) -> Vec<String> {
        Vec::new()
    }
    fn render_record(
        &self,
        format: RecordFormat,
        meta: &RecordMeta,
        view: GameView<'_, Self::Position, Self::Move>,
    ) -> String;
    fn engine_position_command(&self, initial_fen: Option<&str>, moves: &[String]) -> String;
}

/// 当前内置棋种的选择器，供配置按字符串分派。
pub enum AnyVariant {
    Xiangqi(Xiangqi),
}

impl AnyVariant {
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "xiangqi" => Some(AnyVariant::Xiangqi(Xiangqi)),
            _ => None,
        }
    }

    pub fn id(&self) -> &'static str {
        match self {
            AnyVariant::Xiangqi(v) => v.id(),
        }
    }
}
