//! 窗口主体。所有对局逻辑在 `enginepk` CLI 中；这里只负责配置编辑、子进程管理与事件画布。

use super::platform::pick_engine_executable;
use super::theme;

#[path = "modules.rs"]
mod modules;
use crate::cloud::{self, CloudResult, CloudStatus};
use crate::config::{sync_rule_options, AppConfig, EngineConfig, ModuleZone};
use crate::engine::{EngineInfo, EngineOption, OptionType};
use crate::events::{
    EngineBrief, GameResult, MatchEvent, MatchState, ResumeMove, ScheduledSummary, ScoreRow,
    SearchInfo,
};
use crate::i18n;
use crate::import::{self, ImportedPosition};
use crate::match_runner::ResumeState;
use crate::record_view::{scan_record_dirs, ArchivedRecord, RecordView};
use crate::session::{
    recover_legacy_temp_records, resolve_record_dir, MatchSession, SessionCurrentGame,
    SessionGameRow, SessionMove, SessionStatus, SESSION_FILE_NAME, SESSION_SCHEMA_VERSION,
};
use crate::stats::{GameRecord, MatchStats};
use crate::thinking_arrow::ThinkingArrow;
use crate::update::UpdateInfo;
use crate::variant::xiangqi::notation::piece_short_name;
use crate::variant::xiangqi::{
    board::{file_of, rank_of, square},
    Piece, PieceKind, XiangqiMove, XiangqiPosition, INITIAL_FEN,
};
use crate::variant::{Color, RecordFormat, RuleSet};
use eframe::egui::{
    self, Align, Align2, Color32, FontFamily, FontId, Layout, RichText, ScrollArea, Sense, Stroke,
    Ui, Vec2,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::str::FromStr;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

const THOUGHT_LIMIT: usize = 260;
const DIAG_LIMIT: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    Initializing,
    Running,
    Pausing,
    Paused,
    Stopping,
    Finished,
}

impl Phase {
    fn from_state(state: MatchState) -> Self {
        match state {
            MatchState::Initializing => Phase::Initializing,
            MatchState::Running => Phase::Running,
            MatchState::Pausing => Phase::Pausing,
            MatchState::Paused => Phase::Paused,
            MatchState::Stopping => Phase::Stopping,
            MatchState::Finished => Phase::Finished,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Phase::Idle => i18n::t("等待开始", "Ready"),
            Phase::Initializing => i18n::t("准备引擎", "Preparing engines"),
            Phase::Running => i18n::t("对局进行中", "Playing"),
            Phase::Pausing => i18n::t("正在暂停…", "Pausing…"),
            Phase::Paused => i18n::t("已暂停", "Paused"),
            Phase::Stopping => i18n::t("正在停止…", "Stopping…"),
            Phase::Finished => i18n::t("对战结束", "Finished"),
        }
    }

    fn colors(self) -> (Color32, Color32) {
        match self {
            Phase::Idle => (theme::p().muted, theme::p().panel_alt),
            Phase::Initializing => (theme::p().amber, theme::p().amber_dim),
            Phase::Running => (theme::p().jade, theme::p().jade_dark),
            Phase::Pausing => (theme::p().amber, theme::p().amber_dim),
            Phase::Paused => (theme::p().amber, theme::p().amber_dim),
            Phase::Stopping => (theme::p().red_soft, theme::p().red_dim),
            Phase::Finished => (theme::p().jade, theme::p().jade_dark),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum EngineMode {
    #[default]
    Idle,
    Searching,
    Pondering,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BoardMode {
    Play,
    Edit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BoardAction {
    None,
    Undo,
    Reset,
    SetStart,
    ClearStart,
    ModePlay,
    ModeEdit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuKind {
    Engines,
    Match,
    League,
    Records,
    Board,
    Theme,
    Modules,
    System,
}

impl MenuKind {
    const ALL: [MenuKind; 8] = [
        MenuKind::Engines,
        MenuKind::Match,
        MenuKind::League,
        MenuKind::Records,
        MenuKind::Board,
        MenuKind::Theme,
        MenuKind::Modules,
        MenuKind::System,
    ];

    fn label(self) -> &'static str {
        match self {
            MenuKind::Engines => i18n::t("引擎", "Engines"),
            MenuKind::Match => i18n::t("对战", "Match"),
            MenuKind::League => i18n::t("联赛", "League"),
            MenuKind::Records => i18n::t("棋谱", "Records"),
            MenuKind::Board => i18n::t("棋盘", "Board"),
            MenuKind::Theme => i18n::t("主题", "Theme"),
            MenuKind::Modules => i18n::t("模块", "Modules"),
            MenuKind::System => i18n::t("系统", "System"),
        }
    }
}

#[derive(Clone)]
struct ThoughtLine {
    text: String,
    pondering: bool,
    /// 该条主变推演到终点的局面（悬停时显示迷你棋盘）。
    predicted_fen: Option<String>,
}

#[derive(Clone, Default)]
struct ThoughtState {
    lines: Vec<ThoughtLine>,
    mode: EngineMode,
    last_depth: Option<u32>,
    last_score: Option<String>,
    /// 引擎当前首选着（仅在确认是当前盘面、当前行棋方的合法着时显示）。
    arrow: Option<ThinkingArrow>,
    /// 首选着的中文纵线记谱（来自同一 `info` 的 `pv_notation[0]`）。
    arrow_label: Option<String>,
    arrow_depth: Option<u32>,
    /// 该方上一手实际走出的首选着；对手思考时继续以该方颜色显示。
    last_arrow: Option<ThinkingArrow>,
    last_arrow_label: Option<String>,
    last_arrow_depth: Option<u32>,
    /// 后台思考推演出的己方预计应着（PV 第二着，画在预测局面上）。
    ponder_arrow: Option<ThinkingArrow>,
    ponder_arrow_label: Option<String>,
    /// 最近一次 info 的 NPS 与 PV 终点局面。
    last_nps: Option<u64>,
    last_predicted_fen: Option<String>,
    last_pv_notation: Vec<String>,
}

impl ThoughtState {
    /// 清除思考箭头与附属标签；保留思考文本、深度、评分等历史记录。
    fn clear_arrow(&mut self) {
        self.arrow = None;
        self.arrow_label = None;
        self.arrow_depth = None;
        self.ponder_arrow = None;
        self.ponder_arrow_label = None;
    }

    /// 结束该引擎的思考状态并移除箭头。
    fn stop_thinking(&mut self) {
        self.mode = EngineMode::Idle;
        self.clear_arrow();
    }
}

#[derive(Clone, Copy)]
struct ClockAnchor {
    side: Color,
    started: Instant,
    remaining_at_start: u64,
}

#[derive(Clone)]
struct HistoryRow {
    game: u32,
    red: String,
    black: String,
    result: GameResult,
    reason_label: String,
    detail: String,
    plies: u32,
    record_paths: Vec<String>,
    record_dir: Option<String>,
}

#[derive(Clone)]
struct MoveChip {
    ply: u32,
    side: Color,
    uci: String,
    notation: String,
    check: bool,
    /// 这步走完后的局面 FEN；悬停时显示迷你棋盘。
    fen_after: Option<String>,
}

#[derive(Clone, Copy)]
struct BoardArrow {
    arrow: ThinkingArrow,
    side: Color,
    /// 非当前行棋方/后台参考箭头：虚线、较低不透明度。
    secondary: bool,
}

#[derive(Clone)]
struct BoardMoveAnimation {
    piece: Piece,
    from: u8,
    to: u8,
    started: Instant,
    duration: Duration,
}

/// 并行批次中每一盘的独立界面状态。详细思考/NPS 只在聚焦盘上更新；但棋盘、
/// 着法、计时、结果与积分归属都按 `game` 独立保存，切换焦点不会串盘。
#[derive(Clone)]
struct ParallelGameState {
    game: u32,
    round: u32,
    red: EngineBrief,
    black: EngineBrief,
    initial_fen: String,
    board_position: XiangqiPosition,
    board_last_move: Option<(u8, u8)>,
    last_moves: Vec<MoveChip>,
    thoughts: [ThoughtState; 2],
    evaluation_points: std::collections::BTreeMap<u32, crate::events::EvaluationPoint>,
    clocks: [u64; 2],
    finished: bool,
    result: Option<GameResult>,
    result_label: String,
}

impl BoardMoveAnimation {
    fn progress(&self) -> f32 {
        (self.started.elapsed().as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0)
    }

    fn finished(&self) -> bool {
        self.progress() >= 1.0
    }
}

/// 棋谱预览窗口状态：可含同一文件里的多局（PGN 多局），可逐步回放。
struct RecordPreview {
    views: Vec<RecordView>,
    view_index: usize,
    step: usize,
    /// 打开来源（文件名或“对局记录”里的标题）。
    opened_from: String,
    auto_play: bool,
    last_tick: Option<Instant>,
}

impl RecordPreview {
    fn view(&self) -> &RecordView {
        let index = self.view_index.min(self.views.len().saturating_sub(1));
        &self.views[index]
    }

    fn step_count(&self) -> usize {
        self.view().step_count()
    }

    fn clamp_step(&mut self) {
        self.step = self.step.min(self.step_count());
    }
}

struct Notice {
    text: String,
    error: bool,
}

enum ProbeStatus {
    Running,
    Error(String),
}

#[derive(Clone)]
struct AddForm {
    open: bool,
    name: String,
    path: String,
    args: String,
    protocol: String,
    error: Option<String>,
}

impl Default for AddForm {
    fn default() -> Self {
        Self {
            open: false,
            name: String::new(),
            path: String::new(),
            args: String::new(),
            protocol: "uci".into(),
            error: None,
        }
    }
}

struct RunningRun {
    id: u64,
    child: Child,
    stdin: Option<ChildStdin>,
    snapshot: PathBuf,
    resume_file: Option<PathBuf>,
    stdout_closed: bool,
    exit_status: Option<ExitStatus>,
    stop_sent_at: Option<Instant>,
    stdout_closed_at: Option<Instant>,
}

enum WorkerMsg {
    ProbeResult {
        engine_id: String,
        result: Result<EngineInfo, String>,
    },
    RunnerEvent {
        run_id: u64,
        event: MatchEvent,
    },
    RunnerDiag {
        run_id: u64,
        line: String,
    },
    RunnerStreamClosed {
        run_id: u64,
    },
    CloudFinished {
        query_id: u64,
        results: Vec<CloudResult>,
    },
    /// 检查 GitHub Releases 的结果（在后台线程中请求，不阻塞界面）。
    UpdateFinished {
        result: Result<UpdateInfo, String>,
    },
}

fn hide_console(_command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        _command.creation_flags(CREATE_NO_WINDOW);
    }
}

fn format_clock(ms: u64) -> String {
    let tenths = ms / 100;
    let seconds = tenths / 10;
    format!("{:02}:{:02}.{}", seconds / 60, seconds % 60, tenths % 10)
}

fn friendly_score(score: &str) -> String {
    let mut parts = score.split_whitespace();
    match (parts.next(), parts.next()) {
        (Some("cp"), Some(value)) => match value.parse::<i64>() {
            Ok(v) if v > 0 => i18n::pick(format!("评分 +{v}"), format!("Score +{v}")),
            Ok(v) => i18n::pick(format!("评分 {v}"), format!("Score {v}")),
            Err(_) => i18n::t("评分 —", "Score —").to_string(),
        },
        (Some("mate"), Some(value)) => match value.parse::<i64>() {
            Ok(v) if v > 0 => i18n::pick(format!("杀棋 +{v}"), format!("Mate +{v}")),
            Ok(v) => i18n::pick(format!("杀棋 {v}"), format!("Mate {v}")),
            Err(_) => i18n::t("杀棋 —", "Mate —").to_string(),
        },
        _ => i18n::t("评分 —", "Score —").to_string(),
    }
}

/// 将 NPS 压缩成原生状态栏常见的 `245.3k` / `1.24M` 形式。
fn compact_nps(nps: u64) -> String {
    if nps >= 1_000_000 {
        let value = format!("{:.2}", nps as f64 / 1_000_000.0);
        format!("{}M", value.trim_end_matches('0').trim_end_matches('.'))
    } else if nps >= 1_000 {
        let value = format!("{:.1}", nps as f64 / 1_000.0);
        format!("{}k", value.trim_end_matches('0').trim_end_matches('.'))
    } else {
        nps.to_string()
    }
}

fn nps_from_info(info: &SearchInfo) -> Option<u64> {
    info.nps.or_else(|| {
        let nodes = info.nodes?;
        let millis = info.time_ms.filter(|ms| *ms > 0)?;
        Some((nodes as u128 * 1000 / millis as u128).min(u64::MAX as u128) as u64)
    })
}

/// 从 `base_fen` 开始顺序推演 UCI 着法；返回最后一个合法推演位置（PV 中途不合法时停止）。
fn predicted_position_fen(base_fen: &str, pv: &[String]) -> Option<String> {
    let mut position = XiangqiPosition::from_fen(base_fen).ok()?;
    let mut moved = false;
    for text in pv.iter().take(24) {
        let Ok(mv) = XiangqiMove::from_str(text) else {
            break;
        };
        let Ok(next) = position.apply_legal(mv) else {
            break;
        };
        position = next;
        moved = true;
    }
    moved.then(|| position.to_fen())
}

/// 后台思考的 PV 是“对手将走 → 己方应着…”：算出己方预计应着的箭头，仅当合法时保留。
fn ponder_reply_arrow(base_fen: &str, pv: &[String]) -> Option<ThinkingArrow> {
    let first = XiangqiMove::from_str(pv.first()?).ok()?;
    let base = XiangqiPosition::from_fen(base_fen).ok()?;
    let after_predicted_reply = base.apply_legal(first).ok()?;
    let reply = ThinkingArrow::from_uci(pv.get(1)?)?;
    reply.is_legal_in(&after_predicted_reply).then_some(reply)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn square_label(sq: u8) -> String {
    format!("{}{}", (b'a' + file_of(sq) as u8) as char, rank_of(sq))
}

fn rule_sync_summary(synced: &[crate::config::RuleOptionSync]) -> String {
    synced
        .iter()
        .map(|item| format!("{} → {}={}", item.engine_name, item.option, item.value))
        .collect::<Vec<_>>()
        .join("；")
}

fn file_label(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

/// 历史对局行与下方“历史棋谱”列表共用同一份文件：先按归档列表的
/// 最新修改顺序找对应文件（即下方列表点击“查看”会打开的那一份），再回退到扩展名偏好。
fn preferred_history_record_path(paths: &[String], archives: &[ArchivedRecord]) -> Option<PathBuf> {
    if let Some(record) = archives
        .iter()
        .find(|record| paths.iter().any(|path| Path::new(path) == record.path))
    {
        return Some(record.path.clone());
    }
    preferred_record_path(paths)
}

/// 历史对局行里挑一个最适合预览的棋谱文件（优先 JSON，其次 PGN、TXT）。
fn preferred_record_path(paths: &[String]) -> Option<PathBuf> {
    for extension in ["json", "pgn", "txt"] {
        if let Some(path) = paths.iter().find(|path| {
            Path::new(path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
        }) {
            return Some(PathBuf::from(path));
        }
    }
    paths.first().map(PathBuf::from)
}

/// 从续下快照的着法重建左侧着法列表、当前局面与上一步高亮。
fn move_chips_from_resume(
    initial_fen: &str,
    moves: &[ResumeMove],
) -> (Vec<MoveChip>, Option<XiangqiPosition>, Option<(u8, u8)>) {
    let mut replay = XiangqiPosition::from_fen(initial_fen).ok();
    let mut chips = Vec::with_capacity(moves.len());
    for prior in moves {
        let fen_after = replay.as_mut().and_then(|position| {
            let mv = XiangqiMove::from_str(&prior.uci).ok()?;
            let next = position.apply_legal(mv).ok()?;
            *position = next;
            Some(position.to_fen())
        });
        chips.push(MoveChip {
            ply: prior.ply,
            side: prior.side,
            uci: prior.uci.clone(),
            notation: prior.notation.clone(),
            check: prior.check,
            fen_after,
        });
    }
    let board = chips
        .last()
        .and_then(|chip| chip.fen_after.as_deref())
        .and_then(|fen| XiangqiPosition::from_fen(fen).ok())
        .or(replay);
    let last_move = chips.last().and_then(|chip| {
        XiangqiMove::from_str(&chip.uci)
            .ok()
            .map(|mv| (mv.from, mv.to))
    });
    (chips, board, last_move)
}

/// 可增长列表/日志区块统一使用的“收起/展开”小开关。
fn collapse_toggle_button(ui: &mut Ui, collapsed: bool) -> bool {
    let (arrow, tooltip) = if collapsed {
        (
            ">",
            i18n::t(
                "展开这个列表；展开后仍会保留标题与数量",
                "Expand this list; its heading and count stay visible",
            ),
        )
    } else {
        (
            "v",
            i18n::t(
                "收起这个列表；收起后仍会保留标题与数量",
                "Collapse this list; its heading and count stay visible",
            ),
        )
    };
    ui.small_button(arrow).on_hover_text(tooltip).clicked()
}

fn split_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        match (quote, ch) {
            (Some(active), c) if c == active => quote = None,
            (Some(_), c) => current.push(c),
            (None, '"') | (None, '\'') => quote = Some(ch),
            (None, c) if c.is_whitespace() => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            (None, c) => current.push(c),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

fn unique_engine_id(base: &str, engines: &[EngineConfig]) -> String {
    let mut cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    while cleaned.contains("--") {
        cleaned = cleaned.replace("--", "-");
    }
    let cleaned = cleaned.trim_matches('-');
    let mut base = if cleaned.is_empty() {
        "engine".to_string()
    } else {
        cleaned.to_string()
    };
    if base.len() > 32 {
        base.truncate(32);
    }
    let mut candidate = base.clone();
    let mut n = 2;
    while engines.iter().any(|engine| engine.id == candidate) {
        candidate = format!("{base}-{n}");
        n += 1;
    }
    candidate
}

fn primary_button(text: &str, width: f32) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.to_string())
            .size(12.5)
            .strong()
            .color(theme::p().on_accent),
    )
    .fill(theme::p().jade)
    .stroke(Stroke::NONE)
    .corner_radius(4.0)
    .min_size(Vec2::new(width, 32.0))
}

fn secondary_button(text: &str, width: f32) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.to_string())
            .size(12.0)
            .color(theme::p().text),
    )
    .fill(theme::p().card_alt)
    .stroke(Stroke::new(1.0_f32, theme::p().border))
    .corner_radius(4.0)
    .min_size(Vec2::new(width, 30.0))
}

fn danger_button(text: &str, width: f32) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.to_string())
            .size(12.0)
            .color(theme::p().red_soft),
    )
    .fill(theme::p().red_dim)
    .stroke(Stroke::new(1.0_f32, theme::p().border))
    .corner_radius(4.0)
    .min_size(Vec2::new(width, 30.0))
}

fn field_label<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.vertical(|ui| {
        ui.add_space(1.0);
        ui.label(RichText::new(label).size(11.0).color(theme::p().muted));
        ui.add_space(1.0);
        add(ui)
    })
    .inner
}

fn thin_progress(ui: &mut Ui, fraction: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(3), theme::p().panel_alt);
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        let mut fill = rect;
        fill.set_width((rect.width() * fraction).max(4.0));
        ui.painter()
            .rect_filled(fill, egui::CornerRadius::same(3), theme::p().jade);
    }
}

/// 在棋盘上绘制引擎思考箭头。箭头按格子尺寸缩放：细杆 + 宽三角箭头 + 圆尾，
/// 底层加一圈半透明阴影，保证在米白棋子、深色棋盘与浅色宣纸主题上都清晰可辨。
fn paint_thinking_arrow(
    painter: &egui::Painter,
    from: egui::Pos2,
    to: egui::Pos2,
    cell: f32,
    color: Color32,
    dark_theme: bool,
    alpha: u8,
    dashed: bool,
) {
    let delta = to - from;
    let distance = delta.length();
    if distance < 1.0 || cell <= 0.0 {
        return;
    }
    let dir = delta / distance;
    let perp = Vec2::new(-dir.y, dir.x);
    let tip = to;
    let head_len = (distance * 0.46).clamp(cell * 0.30, cell * 0.48);
    let head_half = cell * 0.235;
    let shaft_half = cell * 0.085;
    let tail = from;
    let base = tip - dir * head_len;
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha);
    let shadow = if dark_theme {
        Color32::from_rgba_unmultiplied(4, 8, 9, 150)
    } else {
        Color32::from_rgba_unmultiplied(48, 35, 20, 115)
    };
    // 阴影：线段与放大的三角头分别描边，比单独偏移整个形状更均匀。
    let shadow_extra = cell * 0.05;
    let paint_shaft = |painter: &egui::Painter, stroke: Stroke| {
        if dashed {
            let total = (base - tail).length();
            let dash = (cell * 0.26).max(4.0);
            let gap = (cell * 0.15).max(3.0);
            let dir = (base - tail) / total.max(1.0);
            let mut at = 0.0;
            while at < total {
                let end = (at + dash).min(total);
                painter.line_segment([tail + dir * at, tail + dir * end], stroke);
                at += dash + gap;
            }
        } else {
            painter.line_segment([tail, base], stroke);
        }
    };
    paint_shaft(
        painter,
        Stroke::new(shaft_half * 2.0 + shadow_extra * 2.0, shadow),
    );
    let grow = shadow_extra;
    let shadow_head = vec![
        tip + dir * grow,
        base + perp * (head_half + grow) - dir * grow,
        base - perp * (head_half + grow) - dir * grow,
    ];
    painter.add(egui::Shape::convex_polygon(
        shadow_head,
        shadow,
        Stroke::NONE,
    ));
    // 箭杆、圆润的尾部与箭头本体。
    paint_shaft(painter, Stroke::new(shaft_half * 2.0, fill));
    painter.circle_filled(tail, shaft_half, fill);
    painter.add(egui::Shape::convex_polygon(
        vec![tip, base + perp * head_half, base - perp * head_half],
        fill,
        Stroke::NONE,
    ));
}

fn paint_xiangqi_piece(
    painter: &egui::Painter,
    center: egui::Pos2,
    cell: f32,
    piece: Piece,
    palette: &theme::Palette,
    scale: f32,
) {
    let color = if piece.color == Color::Red {
        palette.board_red
    } else {
        palette.board_black
    };
    let radius = cell * 0.415 * scale;
    // 滑行时轻微抬高并带投影；落定后 scale 回到 1.0，正好落在交点中心。
    if scale > 1.01 {
        painter.circle_filled(
            center + Vec2::new(0.0, cell * 0.035),
            radius * 1.02,
            Color32::from_rgba_unmultiplied(0, 0, 0, 48),
        );
    }
    painter.circle_filled(center, radius, palette.board_piece_bg);
    painter.circle_stroke(center, radius, Stroke::new(1.8_f32, color));
    painter.circle_stroke(
        center,
        radius * 0.82,
        Stroke::new(0.8_f32, color.gamma_multiply(0.55)),
    );
    painter.text(
        center + Vec2::new(0.0, -0.5),
        Align2::CENTER_CENTER,
        piece_short_name(piece),
        FontId::new((cell * 0.53 * scale).max(16.0), FontFamily::Proportional),
        color,
    );
}

pub struct GuiApp {
    ctx: egui::Context,
    /// 真实 `assets/icon.png` 解码后的品牌纹理（顶栏标志、关于区使用）。
    icon_texture: egui::TextureHandle,
    config_path: PathBuf,
    base_dir: PathBuf,
    cli_path: PathBuf,
    config: AppConfig,
    phase: Phase,
    status_message: String,
    notice: Option<Notice>,
    dirty: bool,
    worker_tx: Sender<WorkerMsg>,
    worker_rx: Receiver<WorkerMsg>,
    probe_status: HashMap<String, ProbeStatus>,
    auto_name_ids: HashSet<String>,
    running: Option<RunningRun>,
    run_id_counter: u64,
    saw_match_end: bool,
    pause_requested_ui: bool,
    stop_confirm_open: bool,
    last_diag: VecDeque<String>,
    current_game: Option<u32>,
    round: u32,
    total_games: u32,
    finished_games: u32,
    decided: u32,
    draws: u32,
    red_wins: u32,
    black_wins: u32,
    current_red: Option<EngineBrief>,
    current_black: Option<EngineBrief>,
    clocks: [u64; 2],
    clock_anchor: Option<ClockAnchor>,
    thoughts: [ThoughtState; 2],
    last_moves: Vec<MoveChip>,
    /// 最近一次 MatchStart 事件携带的实际赛程（联赛模块显示对阵进度）。
    match_schedule: Vec<ScheduledSummary>,
    /// 并行批次的逐盘状态（键为盘号）；单盘顺序模式保持空。
    parallel_games: std::collections::BTreeMap<u32, ParallelGameState>,
    /// 已发出 GameEnd 的逐盘结果（按盘号），Progress 时按赛程顺序重建 game_results。
    completed_games: std::collections::BTreeMap<u32, GameRecord>,
    history: Vec<HistoryRow>,
    records: Vec<String>,
    scoreboard: Vec<ScoreRow>,
    add_form: AddForm,
    open_menu: Option<MenuKind>,
    imported_positions: Vec<ImportedPosition>,
    import_errors: Vec<String>,
    board_position: XiangqiPosition,
    board_history: Vec<XiangqiPosition>,
    board_selected: Option<u8>,
    board_legal_targets: Vec<u8>,
    board_last_move: Option<(u8, u8)>,
    /// 主棋盘落子动画：移动中的棋子从起点滑到目标交点并缓出落定。
    board_move_animation: Option<BoardMoveAnimation>,
    board_mode: BoardMode,
    edit_piece: Option<Piece>,
    edit_erase: bool,
    board_message: Option<String>,
    cloud_results: Vec<CloudResult>,
    cloud_status: String,
    cloud_running: bool,
    cloud_query_id: u64,
    sleep_guard: super::sleep::SleepGuard,
    /// 当前盘起始局面 FEN（写入任务存档用）。
    current_initial_fen: String,
    /// 棋谱预览窗口（`Some` 时显示）。
    preview: Option<RecordPreview>,
    /// 对局任务存档（开始对战后存在；可跨窗口重启续赛）。
    session: Option<MatchSession>,
    session_path: PathBuf,
    session_dirty: bool,
    last_session_save: Option<Instant>,
    /// 当前 CLI 运行是否为续赛运行（MatchStart 时不能清空已恢复的历史）。
    resuming: bool,
    /// 扫描棋谱目录得到的历史棋谱文件。
    archive_records: Vec<ArchivedRecord>,
    /// 正在重命名的引擎：(引擎 id, 草稿名称)。
    rename_engine: Option<(String, String)>,
    /// 已完成盘次的累计用时（毫秒，来自 CLI 的 MatchEnd 事件；写入任务存档）。
    elapsed_ms: u64,
    /// 是否正在后台检查 GitHub Releases 更新。
    update_checking: bool,
    /// 最近一次检查更新的结果（`None` = 还没检查过）。
    update_result: Option<Result<UpdateInfo, String>>,
    /// 最新批量统计（Elo/置信区间/SPRT）。
    match_stats: Option<MatchStats>,
    /// 当前盘每步的前台评估（红方视角，按 ply 索引），用于实时评估曲线。
    evaluation_points: std::collections::BTreeMap<u32, crate::events::EvaluationPoint>,
    /// 已完成盘次的逐盘结果（逐对统计/SPRT）。
    game_results: Vec<GameRecord>,
    /// 引擎日志与崩溃诊断（最近若干条）。
    engine_diagnostics: Vec<EngineDiagnosticView>,
    /// 最近一盘的评估曲线（供预览窗口使用）。
    last_evaluations: Vec<crate::events::EvaluationPoint>,
    /// 缓存：仅当棋盘局面变化时重新验证的合法局面状态。
    board_valid_cache: Option<(String, Option<XiangqiPosition>)>,
    /// 可能不断增多的列表/日志区块的收起状态（跨重绘保留，按区块 id 记录）。
    collapsed_sections: HashSet<String>,
}

#[derive(Clone)]
struct EngineDiagnosticView {
    game: u32,
    side: Color,
    name: String,
    log_path: String,
    crash_path: Option<String>,
    summary: String,
    tail: Vec<String>,
}

impl GuiApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::configure(&cc.egui_ctx);
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("enginepk-gui"));
        let exe_dir = exe
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let exe_config = exe_dir.join("config.json");
        let cwd_config = cwd.join("config.json");
        // 优先级：程序旁配置 → 当前目录配置 → 开发/便携目录的上级配置（含 engines/）。
        // 这样从任意工作目录启动 target/debug/enginepk-gui 也能找到仓库根配置。
        let ancestor_config = exe_dir
            .ancestors()
            .skip(1)
            .take(4)
            .map(|dir| dir.join("config.json"))
            .find(|path| {
                path.is_file()
                    && path
                        .parent()
                        .map_or(false, |dir| dir.join("engines").is_dir())
            });
        // macOS .app（dmg）包：可执行文件在 Contents/MacOS，配置应写到用户目录，
        // 首次启动从 Contents/Resources/config.json 复制默认配置。
        let is_mac_bundle = cfg!(target_os = "macos")
            && exe_dir.file_name().is_some_and(|name| name == "MacOS")
            && exe_dir
                .parent()
                .and_then(|dir| dir.file_name())
                .is_some_and(|name| name == "Contents");
        let mac_user_config = if is_mac_bundle {
            std::env::var_os("HOME").map(|home| {
                PathBuf::from(home).join("Library/Application Support/EnginePK/config.json")
            })
        } else {
            None
        };
        let env_config_dir = std::env::var_os("ENGINEPK_CONFIG_DIR")
            .map(PathBuf::from)
            .filter(|dir| !dir.as_os_str().is_empty());
        let config_path = if let Some(dir) = &env_config_dir {
            let _ = fs::create_dir_all(dir);
            dir.join("config.json")
        } else if let Some(user_config) = &mac_user_config {
            if !user_config.is_file() {
                if let Some(dir) = user_config.parent() {
                    let _ = fs::create_dir_all(dir);
                }
                let bundled = exe_dir
                    .parent()
                    .map(|contents| contents.join("Resources/config.json"));
                if let Some(bundled) = bundled.filter(|path| path.is_file()) {
                    let _ = fs::copy(bundled, user_config);
                }
            }
            user_config.clone()
        } else if exe_config.is_file() {
            exe_config
        } else if cwd_config.is_file() {
            cwd_config
        } else if let Some(path) = ancestor_config {
            path
        } else if exe_dir.join("engines").is_dir() {
            exe_config
        } else {
            cwd_config
        };
        let base_dir = config_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let cli_name = if cfg!(windows) {
            "enginepk.exe"
        } else {
            "enginepk"
        };
        let cli_path = exe_dir.join(cli_name);
        let (worker_tx, worker_rx) = mpsc::channel();

        let mut notice = None;
        let mut config = if config_path.is_file() {
            match AppConfig::load(&config_path) {
                Ok((config, _)) => config,
                Err(error) => {
                    notice = Some(Notice {
                        text: format!("{error}；已使用默认配置但不覆盖原文件。"),
                        error: true,
                    });
                    AppConfig::default_for(&base_dir)
                }
            }
        } else {
            let config = AppConfig::default_for(&base_dir);
            if let Err(error) = config.save(&config_path) {
                notice = Some(Notice {
                    text: error,
                    error: true,
                });
            }
            config
        };
        config.normalize_modules();
        let initial_board_fen = config
            .game
            .initial_fen
            .clone()
            .unwrap_or_else(|| INITIAL_FEN.to_string());
        let board_position = XiangqiPosition::from_fen(&initial_board_fen)
            .unwrap_or_else(|_| XiangqiPosition::default());
        let total_games = config.game.total_games;
        let session_path = base_dir.join(SESSION_FILE_NAME);
        let brand_image =
            super::icon::color_image().expect("内置 assets/icon.png 必须是可解码的 RGBA PNG");
        let icon_texture = cc.egui_ctx.load_texture(
            "enginepk_brand_icon",
            brand_image,
            egui::TextureOptions::LINEAR,
        );
        let mut app = Self {
            ctx: cc.egui_ctx.clone(),
            icon_texture,
            config_path,
            base_dir,
            cli_path,
            config,
            phase: Phase::Idle,
            status_message: "选择引擎、确认参数，然后开始对战".into(),
            notice,
            dirty: false,
            worker_tx,
            worker_rx,
            probe_status: HashMap::new(),
            auto_name_ids: HashSet::new(),
            running: None,
            run_id_counter: 0,
            saw_match_end: false,
            pause_requested_ui: false,
            stop_confirm_open: false,
            last_diag: VecDeque::new(),
            current_game: None,
            round: 0,
            total_games,
            finished_games: 0,
            decided: 0,
            draws: 0,
            red_wins: 0,
            black_wins: 0,
            current_red: None,
            current_black: None,
            clocks: [0, 0],
            clock_anchor: None,
            thoughts: [ThoughtState::default(), ThoughtState::default()],
            last_moves: Vec::new(),
            match_schedule: Vec::new(),
            parallel_games: std::collections::BTreeMap::new(),
            completed_games: std::collections::BTreeMap::new(),
            history: Vec::new(),
            records: Vec::new(),
            scoreboard: Vec::new(),
            add_form: AddForm::default(),
            open_menu: None,
            imported_positions: Vec::new(),
            import_errors: Vec::new(),
            board_position,
            board_history: Vec::new(),
            board_selected: None,
            board_legal_targets: Vec::new(),
            board_last_move: None,
            board_move_animation: None,
            board_mode: BoardMode::Play,
            edit_piece: Some(Piece::new(Color::Red, PieceKind::Horse)),
            edit_erase: false,
            board_message: None,
            cloud_results: Vec::new(),
            cloud_status: "尚未查询云库".into(),
            cloud_running: false,
            cloud_query_id: 0,
            sleep_guard: super::sleep::SleepGuard::default(),
            current_initial_fen: initial_board_fen.clone(),
            preview: None,
            session: None,
            session_path,
            session_dirty: false,
            last_session_save: None,
            resuming: false,
            archive_records: Vec::new(),
            rename_engine: None,
            elapsed_ms: 0,
            update_checking: false,
            update_result: None,
            match_stats: None,
            evaluation_points: std::collections::BTreeMap::new(),
            game_results: Vec::new(),
            engine_diagnostics: Vec::new(),
            last_evaluations: Vec::new(),
            board_valid_cache: None,
            collapsed_sections: HashSet::new(),
        };
        let theme_name = app.config.ui.theme.clone();
        let density = app.config.ui.density.clone();
        crate::i18n::set_language(&app.config.ui.language);
        theme::apply_theme(&cc.egui_ctx, &theme_name, &density);
        if app.config.ui.prevent_sleep {
            if let Err(error) = app.sleep_guard.set(true) {
                app.notice = Some(Notice {
                    text: error,
                    error: true,
                });
            }
        }
        if app.config.engines.is_empty() {
            app.notice = Some(Notice {
                text: "还没有引擎。打开左上角「引擎」菜单添加，选择支持 UCI 的中国象棋引擎可执行文件。"
                    .into(),
                error: false,
            });
        }
        // 恢复上次对局任务存档（若有）：显示历史/当前局面，未下完的任务给出“继续”入口。
        let mut startup_notes: Vec<String> = Vec::new();
        match MatchSession::load(&app.session_path) {
            Ok(Some(session)) => {
                let can_resume = session.can_resume();
                let summary = format!("{} / {} 盘", session.finished_games, session.total_games);
                app.restore_session(session);
                if can_resume {
                    startup_notes.push(format!(
                        "检测到上次未完成的对局任务（已完成 {summary}）。点击主区域上方的“继续上次对局”即可接着下完剩余对局。"
                    ));
                } else if app
                    .session
                    .as_ref()
                    .is_some_and(|s| s.status == SessionStatus::Completed)
                {
                    startup_notes.push(format!("已恢复上次对局记录（{summary}）。"));
                }
            }
            Ok(None) => {}
            Err(error) => {
                // 存档损坏时不要覆盖它：提示用户，但保留原文件。
                startup_notes.push(format!("{error}；未恢复上次对局任务。"));
            }
        }
        // 旧版窗口把棋谱写进了 %TEMP%/enginepk/runs/records；启动时复制回配置的棋谱目录。
        let recovered = recover_legacy_temp_records(&app.base_dir, &app.config.game);
        if recovered > 0 {
            startup_notes.push(format!(
                "已从临时目录找回上次导出的 {recovered} 份历史棋谱，并复制到当前配置的棋谱文件夹。"
            ));
        }
        app.refresh_archive_records();
        if !startup_notes.is_empty() {
            let keep_error = app.notice.as_ref().is_some_and(|notice| notice.error);
            let merged = match app.notice.take() {
                Some(existing) if existing.error => {
                    format!("{} {}", existing.text, startup_notes.join(" "))
                }
                _ => startup_notes.join(" "),
            };
            app.notice = Some(Notice {
                text: merged,
                error: keep_error,
            });
        }
        let ids: Vec<String> = app.config.engines.iter().map(|e| e.id.clone()).collect();
        for id in ids {
            app.start_probe(&id);
        }
        app
    }

    fn is_locked(&self) -> bool {
        self.running.is_some()
            || matches!(
                self.phase,
                Phase::Initializing
                    | Phase::Running
                    | Phase::Pausing
                    | Phase::Paused
                    | Phase::Stopping
            )
    }

    fn save_config(&mut self) {
        match self.config.save(&self.config_path) {
            Ok(()) => self.dirty = false,
            Err(error) => {
                self.dirty = false;
                self.notice = Some(Notice {
                    text: error,
                    error: true,
                });
            }
        }
    }

    fn set_notice(&mut self, text: impl Into<String>, error: bool) {
        self.notice = Some(Notice {
            text: text.into(),
            error,
        });
    }

    fn start_probe(&mut self, engine_id: &str) {
        if self.probe_status.contains_key(engine_id) {
            return;
        }
        let Some(engine) = self.config.engines.iter().find(|e| e.id == engine_id) else {
            return;
        };
        let path = engine.resolved_path(&self.base_dir);
        let args = engine.args.clone();
        let protocol = engine.protocol.clone();
        let id = engine_id.to_string();
        let cli = self.cli_path.clone();
        let tx = self.worker_tx.clone();
        let ctx = self.ctx.clone();
        self.probe_status.insert(id.clone(), ProbeStatus::Running);
        thread::spawn(move || {
            let result = if !cli.is_file() {
                Err(format!(
                    "找不到命令行程序 {}；请保持 enginepk 与 enginepk-gui 在同一目录",
                    cli.display()
                ))
            } else {
                let mut command = Command::new(&cli);
                command
                    .arg("probe")
                    .arg("--path")
                    .arg(&path)
                    .arg("--json")
                    .arg("--timeout-sec")
                    .arg("15")
                    .arg("--protocol")
                    .arg(&protocol);
                for arg in &args {
                    command.arg("--arg").arg(arg);
                }
                hide_console(&mut command);
                match command.output() {
                    Ok(output) if output.status.success() => {
                        serde_json::from_slice::<EngineInfo>(&output.stdout)
                            .map_err(|e| format!("探测输出无法解析：{e}"))
                    }
                    Ok(output) => {
                        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                        Err(if stderr.is_empty() {
                            format!("探测失败（退出状态 {}）", output.status)
                        } else {
                            stderr
                        })
                    }
                    Err(error) => Err(format!("无法启动命令行探测：{error}")),
                }
            };
            let _ = tx.send(WorkerMsg::ProbeResult {
                engine_id: id,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn handle_probe_result(&mut self, engine_id: String, result: Result<EngineInfo, String>) {
        match result {
            Ok(info) => {
                self.probe_status.remove(&engine_id);
                if let Some(engine) = self.config.engines.iter_mut().find(|e| e.id == engine_id) {
                    engine.known_options = info.options.clone();
                    engine.engine_name = info.name.clone();
                    engine.engine_author = info.author.clone();
                    if let Some(option) = engine.option_named("Threads") {
                        let min = option.min.unwrap_or(1).max(1);
                        let max = option.max.unwrap_or(u64::MAX).max(min);
                        engine.threads =
                            (engine.threads as u64).clamp(min, max).min(u32::MAX as u64) as u32;
                    }
                    if let Some(option) = engine.option_named("Hash") {
                        let min = option.min.unwrap_or(1).max(1);
                        let max = option.max.unwrap_or(1024).max(min);
                        engine.hash_mb = engine.hash_mb.clamp(min, max);
                    }
                    // 只有用户没填自定义显示名时才采用引擎自报名称；
                    // 用户填写的名称在探测（含重新探测）后必须保留。
                    if self.auto_name_ids.remove(&engine_id) {
                        let reported = info.name.trim();
                        if !reported.is_empty() {
                            engine.name = reported.to_string();
                        }
                    }
                    if engine.name.trim().is_empty() {
                        engine.name = if info.name.trim().is_empty() {
                            engine_id.clone()
                        } else {
                            info.name.trim().to_string()
                        };
                    }
                    let display_name = engine.name.clone();
                    self.dirty = true;
                    let mut notice_text = format!(
                        "已识别引擎「{}」：{} 项 UCI 选项。展开引擎参数即可调整。",
                        display_name,
                        info.options.len()
                    );
                    let synced = sync_rule_options(&mut self.config);
                    if !synced.is_empty() {
                        notice_text.push_str(&format!(
                            " 已按当前棋规自动设置：{}。",
                            rule_sync_summary(&synced)
                        ));
                    }
                    self.notice = Some(Notice {
                        text: notice_text,
                        error: false,
                    });
                }
            }
            Err(error) => {
                self.probe_status
                    .insert(engine_id.clone(), ProbeStatus::Error(error.clone()));
                let name = self
                    .config
                    .engines
                    .iter()
                    .find(|e| e.id == engine_id)
                    .map(|e| e.name.clone())
                    .unwrap_or(engine_id);
                self.set_notice(format!("探测「{name}」失败：{error}"), true);
            }
        }
    }

    fn toggle_selection(&mut self, id: &str) {
        if let Some(index) = self.config.selected.iter().position(|item| item == id) {
            self.config.selected.remove(index);
        } else {
            self.config.selected.push(id.to_string());
        }
        self.dirty = true;
    }

    fn remove_engine(&mut self, index: usize) {
        if self.is_locked() || index >= self.config.engines.len() {
            return;
        }
        let id = self.config.engines.remove(index).id;
        self.config.selected.retain(|item| item != &id);
        self.probe_status.remove(&id);
        self.auto_name_ids.remove(&id);
        if self
            .rename_engine
            .as_ref()
            .is_some_and(|(renaming_id, _)| renaming_id == &id)
        {
            self.rename_engine = None;
        }
        self.dirty = true;
    }

    fn confirm_add_engine(&mut self, mut form: AddForm) {
        let raw_path = form.path.trim().trim_matches('"');
        if raw_path.is_empty() {
            form.error = Some("请填写或选择引擎可执行文件".into());
            self.add_form = form;
            return;
        }
        let mut path = PathBuf::from(raw_path);
        if !path.is_absolute() {
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            path = cwd.join(path);
        }
        if !path.is_file() {
            form.error = Some(format!("文件不存在：{}", path.display()));
            self.add_form = form;
            return;
        }
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "engine".into());
        let typed_name = form.name.trim().to_string();
        let name = if typed_name.is_empty() {
            stem.clone()
        } else {
            typed_name.clone()
        };
        // 留在输入框里的文件名（未改动）不算自定义名称：探测后仍自动换成引擎自报名称；
        // 用户亲手填写的显示名则不再被探测结果覆盖。
        let custom_name = !typed_name.is_empty() && typed_name != stem;
        let id = unique_engine_id(&stem, &self.config.engines);
        let args = split_args(&form.args);
        self.config.engines.push(EngineConfig {
            id: id.clone(),
            name: name.clone(),
            path: path.to_string_lossy().into_owned(),
            args,
            protocol: form.protocol.clone(),
            variant: self.config.variant.clone(),
            threads: 1,
            hash_mb: 64,
            custom_options: Default::default(),
            known_options: Vec::new(),
            engine_name: String::new(),
            engine_author: String::new(),
        });
        if self.config.selected.len() < 2 {
            self.config.selected.push(id.clone());
        }
        if !custom_name {
            self.auto_name_ids.insert(id.clone());
        }
        self.add_form = AddForm::default();
        self.dirty = true;
        self.set_notice(
            if custom_name {
                format!("已添加引擎「{name}」，正在调用命令行探测 UCI 选项（显示名称会保留）。")
            } else {
                "已添加引擎，正在调用命令行探测 UCI 选项…".to_string()
            },
            false,
        );
        self.start_probe(&id);
    }

    fn freeze_clock_anchor(&mut self) {
        if self.phase != Phase::Running {
            return;
        }
        if let Some(anchor) = &mut self.clock_anchor {
            let elapsed = anchor.started.elapsed().as_millis().min(u64::MAX as u128) as u64;
            anchor.remaining_at_start = anchor.remaining_at_start.saturating_sub(elapsed);
            anchor.started = Instant::now();
        }
    }

    fn clock_display(&self, side: Color) -> u64 {
        if let Some(anchor) = self.clock_anchor {
            if anchor.side == side && self.phase == Phase::Running {
                let elapsed = anchor.started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                return anchor.remaining_at_start.saturating_sub(elapsed);
            }
            if anchor.side == side {
                return anchor.remaining_at_start;
            }
        }
        self.clocks[side.index()]
    }

    fn event_game(event: &MatchEvent) -> Option<u32> {
        match event {
            MatchEvent::GameStart { game, .. }
            | MatchEvent::EngineReady { game, .. }
            | MatchEvent::TurnStart { game, .. }
            | MatchEvent::Thinking { game, .. }
            | MatchEvent::MovePlayed { game, .. }
            | MatchEvent::GameEnd { game, .. }
            | MatchEvent::EngineDiagnostic { game, .. } => Some(*game),
            MatchEvent::Status {
                game: Some(game), ..
            } => Some(*game),
            _ => None,
        }
    }

    /// 把当前聚焦盘的状态镜像到并行状态表；只有并行盘数 >1 时才保留逐盘快照。
    fn sync_parallel_focus(&mut self) {
        if self.config.game.parallel_games <= 1 {
            self.parallel_games.clear();
            return;
        }
        let Some(game) = self.current_game else {
            return;
        };
        let (Some(red), Some(black)) = (self.current_red.clone(), self.current_black.clone())
        else {
            return;
        };
        {
            let state = self
                .parallel_games
                .entry(game)
                .or_insert_with(|| ParallelGameState {
                    game,
                    round: self.round,
                    red: red.clone(),
                    black: black.clone(),
                    initial_fen: self.current_initial_fen.clone(),
                    board_position: self.board_position.clone(),
                    board_last_move: self.board_last_move,
                    last_moves: Vec::new(),
                    thoughts: Default::default(),
                    evaluation_points: Default::default(),
                    clocks: self.clocks,
                    finished: false,
                    result: None,
                    result_label: String::new(),
                });
            state.round = self.round;
            state.red = red;
            state.black = black;
            state.initial_fen = self.current_initial_fen.clone();
            state.board_position = self.board_position.clone();
            state.board_last_move = self.board_last_move;
            state.last_moves = self.last_moves.clone();
            state.thoughts = self.thoughts.clone();
            state.evaluation_points = self.evaluation_points.clone();
            state.clocks = self.clocks;
        }
        // 并行总览要列出本次对局任务里的全部对局（包括已完成的旧盘），
        // 不再只保留最近 16 盘。
    }

    /// 切换当前查看/操作的并行对局；只复制该盘自己的状态，绝不共享棋步、局面或时钟。
    fn focus_parallel_game(&mut self, game: u32) {
        if self.current_game == Some(game) {
            return;
        }
        self.sync_parallel_focus();
        let Some(state) = self.parallel_games.get(&game).cloned() else {
            return;
        };
        self.current_game = Some(game);
        self.round = state.round;
        self.current_red = Some(state.red);
        self.current_black = Some(state.black);
        self.current_initial_fen = state.initial_fen;
        self.board_position = state.board_position;
        self.board_last_move = state.board_last_move;
        self.last_moves = state.last_moves;
        self.thoughts = state.thoughts;
        self.evaluation_points = state.evaluation_points;
        self.clocks = state.clocks;
        self.clock_anchor = None;
        self.board_history.clear();
        self.clear_board_selection();
        self.board_mode = BoardMode::Play;
        self.board_move_animation = None;
        self.board_message = Some(format!("当前查看第 {game} 盘（并行对局）"));
        self.status_message = format!("并行对局：当前查看第 {game} 盘");
        self.mark_session_dirty();
    }

    /// 非聚焦的并行盘事件：只更新该盘自己的棋盘/着法/计时/结果与全局积分账本，
    /// 不触碰当前焦点的 thoughts、last_moves、board_position 等字段。
    fn apply_background_event(&mut self, game: u32, event: &MatchEvent) {
        match event {
            MatchEvent::GameStart {
                game,
                round,
                red,
                black,
                initial_fen,
                time_control,
                resume_moves,
                resume_evaluations,
                resume_clocks_ms,
                ..
            } => {
                let (chips, board, last_move) = move_chips_from_resume(initial_fen, resume_moves);
                let board = board
                    .unwrap_or_else(|| XiangqiPosition::from_fen(initial_fen).unwrap_or_default());
                let evaluations = resume_evaluations
                    .iter()
                    .cloned()
                    .map(|point| (point.ply, point))
                    .collect();
                self.parallel_games.insert(
                    *game,
                    ParallelGameState {
                        game: *game,
                        round: *round,
                        red: red.clone(),
                        black: black.clone(),
                        initial_fen: initial_fen.clone(),
                        board_position: board,
                        board_last_move: last_move,
                        last_moves: chips,
                        thoughts: Default::default(),
                        evaluation_points: evaluations,
                        clocks: resume_clocks_ms.unwrap_or([time_control.game_time_ms; 2]),
                        finished: false,
                        result: None,
                        result_label: String::new(),
                    },
                );
            }
            MatchEvent::TurnStart {
                side, remaining_ms, ..
            } => {
                if let Some(state) = self.parallel_games.get_mut(&game) {
                    state.clocks[side.index()] = *remaining_ms;
                }
            }
            MatchEvent::MovePlayed {
                side,
                ply,
                notation,
                uci,
                fen,
                remaining_ms,
                check,
                ..
            } => {
                if let Some(state) = self.parallel_games.get_mut(&game) {
                    state.clocks[side.index()] = *remaining_ms;
                    state.last_moves.push(MoveChip {
                        ply: *ply,
                        side: *side,
                        uci: uci.clone(),
                        notation: notation.clone(),
                        check: *check,
                        fen_after: Some(fen.clone()),
                    });
                    if let Ok(position) = XiangqiPosition::from_fen(fen) {
                        state.board_position = position;
                    }
                    state.board_last_move =
                        XiangqiMove::from_str(uci).ok().map(|mv| (mv.from, mv.to));
                }
            }
            MatchEvent::Thinking {
                side,
                ply,
                pondering,
                info: Some(info),
                pv_notation,
                ..
            } => {
                // 后台盘的思考流不更新焦点思考面板，但同样把前台主变评分
                // 记入该盘自己的评估曲线，停止保存后切到该盘也能恢复。
                if let Some(state) = self.parallel_games.get_mut(&game) {
                    if !*pondering
                        && info.multipv.unwrap_or(1) == 1
                        && state.board_position.side_to_move() == *side
                    {
                        if let Some(score) = info.score.as_deref() {
                            if let Some(mut point) = crate::events::EvaluationPoint::from_score(
                                score, *side, *ply, info.depth,
                            ) {
                                if let Some(best) = info.pv.first() {
                                    point.best_move = Some(best.clone());
                                    point.best_notation = pv_notation.first().cloned();
                                }
                                state.evaluation_points.insert(*ply, point);
                            }
                        }
                    }
                }
            }
            MatchEvent::GameEnd {
                game,
                result,
                reason,
                reason_label,
                detail,
                plies,
                record_paths,
                record_dir,
                remaining_ms,
                ..
            } => {
                let label = if reason_label.is_empty() {
                    reason.label_zh().to_string()
                } else {
                    reason_label.clone()
                };
                let Some((red, black, record)) = self.parallel_games.get_mut(game).map(|state| {
                    state.finished = true;
                    state.result = Some(*result);
                    state.result_label = label.clone();
                    state.clocks = *remaining_ms;
                    (
                        state.red.name.clone(),
                        state.black.name.clone(),
                        GameRecord {
                            red_id: state.red.id.clone(),
                            black_id: state.black.id.clone(),
                            result: *result,
                        },
                    )
                }) else {
                    return;
                };
                self.history.push(HistoryRow {
                    game: *game,
                    red,
                    black,
                    result: *result,
                    reason_label: label,
                    detail: detail.clone(),
                    plies: *plies,
                    record_paths: record_paths.clone(),
                    record_dir: record_dir.clone(),
                });
                self.history.sort_by_key(|row| row.game);
                self.records.extend(record_paths.iter().cloned());
                self.completed_games.insert(*game, record);
                self.refresh_live_standings();
            }
            _ => {}
        }
    }

    fn rebuild_game_results(&mut self, finished_games: u32) {
        let ordered: Vec<GameRecord> = self
            .completed_games
            .range(..=finished_games)
            .map(|(_, record)| record.clone())
            .collect();
        if ordered.len() == finished_games as usize {
            self.game_results = ordered;
        }
    }

    /// 并行对局滚动补位时，各盘结束顺序可能与赛程顺序不同：按已经收到
    /// GameEnd 的全部盘实时重算积分榜与 Elo 等统计，不等 Progress 的
    /// “已完成前缀”。官方 Progress 到达后也会再调用一次，保持权威一致。
    fn refresh_live_standings(&mut self) {
        if self.config.game.parallel_games <= 1 || self.completed_games.is_empty() {
            return;
        }
        let mut rows: Vec<ScoreRow> = Vec::new();
        for id in &self.config.selected {
            let Some(engine) = self.config.engines.iter().find(|engine| &engine.id == id) else {
                continue;
            };
            rows.push(ScoreRow {
                engine_id: engine.id.clone(),
                name: engine.name.clone(),
                games: 0,
                wins: 0,
                losses: 0,
                draws: 0,
                points: 0.0,
                red_games: 0,
                black_games: 0,
            });
        }
        let mut results: Vec<GameRecord> = Vec::new();
        for record in self.completed_games.values() {
            let red = rows.iter().position(|row| row.engine_id == record.red_id);
            let black = rows.iter().position(|row| row.engine_id == record.black_id);
            let (Some(red), Some(black)) = (red, black) else {
                continue;
            };
            if red == black {
                continue;
            }
            rows[red].games += 1;
            rows[black].games += 1;
            rows[red].red_games += 1;
            rows[black].black_games += 1;
            match record.result {
                GameResult::RedWin => {
                    rows[red].wins += 1;
                    rows[red].points += 1.0;
                    rows[black].losses += 1;
                }
                GameResult::BlackWin => {
                    rows[black].wins += 1;
                    rows[black].points += 1.0;
                    rows[red].losses += 1;
                }
                GameResult::Draw => {
                    rows[red].draws += 1;
                    rows[black].draws += 1;
                    rows[red].points += 0.5;
                    rows[black].points += 0.5;
                }
            }
            results.push(record.clone());
        }
        self.scoreboard = rows;
        self.match_stats = Some(crate::stats::compute_stats(
            &self.scoreboard,
            &results,
            self.config.game.confidence,
            &self.config.game.sprt,
        ));
    }

    fn apply_event(&mut self, event: MatchEvent) {
        if self.config.game.parallel_games > 1 {
            if let Some(game) = Self::event_game(&event) {
                let focus_finished = self
                    .current_game
                    .and_then(|focused| self.parallel_games.get(&focused))
                    .map_or(true, |state| state.finished);
                let is_game_start = matches!(event, MatchEvent::GameStart { .. });
                let is_global_diag = matches!(event, MatchEvent::EngineDiagnostic { .. });
                if self.current_game.is_some()
                    && self.current_game != Some(game)
                    && !(is_game_start && focus_finished)
                    && !is_global_diag
                {
                    self.apply_background_event(game, &event);
                    return;
                }
            }
        }
        match event {
            MatchEvent::Status {
                state,
                game,
                finished_games,
                total_games,
                message,
            } => {
                let next = Phase::from_state(state);
                if self.phase == Phase::Running && next != Phase::Running {
                    self.freeze_clock_anchor();
                }
                if self.phase == Phase::Paused && next == Phase::Running {
                    if let Some(anchor) = &mut self.clock_anchor {
                        anchor.started = Instant::now();
                    }
                }
                if next == Phase::Running {
                    self.pause_requested_ui = false;
                }
                if next == Phase::Paused {
                    // CLI 在进入暂停前会发送 stop 并消费旧 bestmove，不会再有显式的
                    // “思考结束”info 行；界面在此把两方状态统一标为等待。
                    for thought in &mut self.thoughts {
                        thought.stop_thinking();
                    }
                }
                if matches!(next, Phase::Stopping | Phase::Finished) {
                    self.pause_requested_ui = false;
                    for thought in &mut self.thoughts {
                        thought.stop_thinking();
                    }
                }
                self.phase = next;
                self.status_message = message;
                if let Some(game) = game {
                    self.current_game = Some(game);
                }
                self.finished_games = finished_games;
                self.total_games = total_games;
                self.mark_session_dirty();
            }
            MatchEvent::MatchStart {
                total_games,
                rule,
                time_control,
                schedule,
                ..
            } => {
                self.total_games = total_games;
                self.match_schedule = schedule;
                if !self.resuming {
                    // 新任务：清空上一次的显示状态。续赛运行时必须保留已恢复的历史与统计，
                    // 等待 CLI 的累计事件接续。
                    self.finished_games = 0;
                    self.decided = 0;
                    self.draws = 0;
                    self.red_wins = 0;
                    self.black_wins = 0;
                    self.elapsed_ms = 0;
                    self.history.clear();
                    self.records.clear();
                    self.scoreboard.clear();
                    self.current_game = None;
                    self.current_red = None;
                    self.current_black = None;
                    self.game_results.clear();
                    self.completed_games.clear();
                    self.match_stats = None;
                }
                self.parallel_games.clear();
                self.thoughts = [ThoughtState::default(), ThoughtState::default()];
                self.last_moves.clear();
                self.clocks = [time_control.game_time_ms; 2];
                self.clock_anchor = None;
                self.config.game.rule = rule;
                self.mark_session_dirty();
            }
            MatchEvent::GameStart {
                game,
                total_games,
                round,
                red,
                black,
                initial_fen,
                opening,
                time_control,
                resume_moves,
                resume_evaluations,
                resume_clocks_ms,
                ..
            } => {
                self.current_game = Some(game);
                self.total_games = total_games;
                self.round = round;
                self.current_red = Some(red);
                self.current_black = Some(black);
                self.current_initial_fen = initial_fen.clone();
                self.evaluation_points = resume_evaluations
                    .iter()
                    .cloned()
                    .map(|point| (point.ply, point))
                    .collect();
                self.thoughts = [ThoughtState::default(), ThoughtState::default()];
                self.clocks = resume_clocks_ms.unwrap_or([time_control.game_time_ms; 2]);
                self.clock_anchor = None;
                self.sync_board_from_fen(&initial_fen, None, true);
                if resume_moves.is_empty() {
                    self.last_moves.clear();
                } else {
                    let (chips, board, last_move) =
                        move_chips_from_resume(&initial_fen, &resume_moves);
                    self.last_moves = chips;
                    if let Some(board) = board {
                        self.board_position = board;
                    }
                    self.board_last_move = last_move;
                    self.board_move_animation = None;
                    self.clear_board_selection();
                }
                if let Some(label) = opening {
                    self.status_message = format!("本盘开局：{label}");
                }
                if !resume_moves.is_empty() {
                    self.status_message = format!(
                        "继续未完成棋谱：第 {game} 盘，直接从第 {} 步接着下",
                        resume_moves.len() + 1
                    );
                }
                self.mark_session_dirty();
            }
            MatchEvent::EngineReady { .. } => {}
            MatchEvent::TurnStart {
                side,
                remaining_ms,
                ponderhit,
                ..
            } => {
                let thought = &mut self.thoughts[side.index()];
                // ponderhit 时引擎之前针对“实际走出的这步”计算的箭头仍然有效；
                // 其余新回合从空箭头开始，等新搜索的 info 到达后再绘制。
                let promote_ponder_arrow = ponderhit && thought.mode == EngineMode::Pondering;
                thought.mode = EngineMode::Searching;
                if !promote_ponder_arrow {
                    thought.clear_arrow();
                }
                self.clocks[side.index()] = remaining_ms;
                self.clock_anchor = Some(ClockAnchor {
                    side,
                    started: Instant::now(),
                    remaining_at_start: remaining_ms,
                });
            }
            MatchEvent::Thinking {
                side,
                pondering,
                raw,
                summary,
                info,
                pv_notation,
                ..
            } => {
                let base_fen = self.board_position.to_fen();
                let side_to_move = self.board_position.side_to_move();
                let thought = &mut self.thoughts[side.index()];
                thought.mode = if pondering {
                    EngineMode::Pondering
                } else {
                    EngineMode::Searching
                };
                let mut line_predicted = None;
                if let Some(info) = &info {
                    if let Some(depth) = info.depth {
                        thought.last_depth = Some(depth);
                    }
                    if let Some(score) = &info.score {
                        thought.last_score = Some(friendly_score(score));
                    }
                    if let Some(nps) = nps_from_info(info) {
                        thought.last_nps = Some(nps);
                    }
                    let predicted = predicted_position_fen(&base_fen, &info.pv);
                    let is_pv1 = info.multipv.unwrap_or(1) == 1;
                    if is_pv1 {
                        thought.last_predicted_fen = predicted.clone();
                        thought.last_pv_notation = pv_notation.clone();
                    }
                    // 只采用前台搜索的主变第一选（multipv 省略时约定为 1）。
                    if !pondering && is_pv1 && !info.pv.is_empty() && side_to_move == side {
                        thought.arrow = ThinkingArrow::from_pv(&info.pv, &self.board_position);
                        if thought.arrow.is_some() {
                            thought.arrow_label = pv_notation.first().cloned();
                            thought.arrow_depth = info.depth.or(thought.last_depth);
                        } else {
                            thought.clear_arrow();
                        }
                    }
                    // 后台思考：PV 为“对手预测着 → 己方预计应着”。取第二着画在
                    // 预测后的局面上，作为该方的虚线参考箭头；预测不合法则不画。
                    if pondering && is_pv1 {
                        thought.ponder_arrow = ponder_reply_arrow(&base_fen, &info.pv);
                        thought.ponder_arrow_label = if thought.ponder_arrow.is_some() {
                            pv_notation.get(1).cloned()
                        } else {
                            None
                        };
                    }
                    // 评估曲线：只记录前台搜索首选着（multipv 1 或缺省）的评分，
                    // 统一换算为红方视角，按 ply 保存最新值。
                    if !pondering && is_pv1 && side_to_move == side {
                        let ply = self.last_moves.len() as u32 + 1;
                        if let Some(score) = info.score.as_deref() {
                            if let Some(mut point) = crate::events::EvaluationPoint::from_score(
                                score, side, ply, info.depth,
                            ) {
                                if let Some(best) = info.pv.first() {
                                    point.best_move = Some(best.clone());
                                    point.best_notation = pv_notation.first().cloned();
                                }
                                self.evaluation_points.insert(ply, point);
                            }
                        }
                    }
                    line_predicted = predicted;
                }
                if thought.lines.len() >= THOUGHT_LIMIT {
                    thought.lines.remove(0);
                }
                // 思考流只展示推测着法本身：NPS 单独显示在引擎卡片的独立框里，
                // 不再重复“NPS … · 推测步：…”前缀。
                let text = if info.is_some() {
                    if pv_notation.is_empty() {
                        i18n::t("正在计算…", "Calculating…").to_string()
                    } else {
                        pv_notation.join(" ")
                    }
                } else if summary.trim().is_empty() {
                    raw
                } else {
                    summary
                };
                thought.lines.push(ThoughtLine {
                    text,
                    pondering,
                    predicted_fen: line_predicted,
                });
            }
            MatchEvent::MovePlayed {
                side,
                ply,
                notation,
                uci,
                fen,
                remaining_ms,
                check,
                ..
            } => {
                {
                    let thought = &mut self.thoughts[side.index()];
                    // 已走出的首选着转存为“上一手箭头”：对手思考期间仍以该方颜色
                    // 显示在棋盘上，直到该方下一次搜索更新自己的箭头。
                    if let Some(arrow) = ThinkingArrow::from_uci(&uci) {
                        thought.last_arrow = Some(arrow);
                        thought.last_arrow_label = Some(notation.clone());
                        thought.last_arrow_depth = thought.arrow_depth.or(thought.last_depth);
                    }
                    thought.stop_thinking();
                }
                self.clocks[side.index()] = remaining_ms;
                self.clock_anchor = None;
                self.last_moves.push(MoveChip {
                    ply,
                    side,
                    uci: uci.clone(),
                    notation,
                    check,
                    fen_after: Some(fen.clone()),
                });
                self.sync_board_from_fen(&fen, Some(&uci), false);
                self.mark_session_dirty();
            }
            MatchEvent::GameEnd {
                game,
                result,
                reason,
                reason_label,
                detail,
                plies,
                record_paths,
                record_dir,
                remaining_ms,
                ..
            } => {
                for thought in &mut self.thoughts {
                    thought.stop_thinking();
                }
                self.clocks = remaining_ms;
                self.clock_anchor = None;
                self.pause_requested_ui = false;
                let red = self
                    .current_red
                    .as_ref()
                    .map(|e| e.name.clone())
                    .unwrap_or_else(|| "红方".into());
                let black = self
                    .current_black
                    .as_ref()
                    .map(|e| e.name.clone())
                    .unwrap_or_else(|| "黑方".into());
                let label = if reason_label.is_empty() {
                    reason.label_zh().to_string()
                } else {
                    reason_label
                };
                if let Some(state) = self.parallel_games.get_mut(&game) {
                    state.finished = true;
                    state.result = Some(result);
                    state.result_label = label.clone();
                    state.clocks = remaining_ms;
                }
                self.history.push(HistoryRow {
                    game,
                    red,
                    black,
                    result,
                    reason_label: label,
                    detail,
                    plies,
                    record_paths: record_paths.clone(),
                    record_dir,
                });
                // 立即累计本盘导出的棋谱，界面“已导出 N 份”与任务存档保持同步。
                self.records.extend(record_paths);
                if !self.evaluation_points.is_empty() {
                    self.last_evaluations = self.evaluation_points.values().cloned().collect();
                }
                let red_id = self
                    .current_red
                    .as_ref()
                    .map(|e| e.id.clone())
                    .unwrap_or_default();
                let black_id = self
                    .current_black
                    .as_ref()
                    .map(|e| e.id.clone())
                    .unwrap_or_default();
                self.completed_games.insert(
                    game,
                    GameRecord {
                        red_id,
                        black_id,
                        result,
                    },
                );
                self.history.sort_by_key(|row| row.game);
                self.refresh_archive_records();
                self.refresh_live_standings();
                self.save_session_now();
            }
            MatchEvent::Progress {
                finished_games,
                total_games,
                decided,
                draws,
                red_wins,
                black_wins,
                scoreboard,
                stats,
            } => {
                self.finished_games = finished_games;
                self.total_games = total_games;
                self.decided = decided;
                self.draws = draws;
                self.red_wins = red_wins;
                self.black_wins = black_wins;
                self.scoreboard = scoreboard;
                if let Some(stats) = stats {
                    self.match_stats = Some(stats);
                }
                self.rebuild_game_results(finished_games);
                self.refresh_live_standings();
                self.mark_session_dirty();
            }
            MatchEvent::EngineDiagnostic {
                game,
                side,
                name,
                log_path,
                crash_path,
                summary,
                tail,
            } => {
                if let Some(crash) = &crash_path {
                    self.set_notice(
                        format!(
                            "{}判负/异常：{}。日志：{}；崩溃报告：{}",
                            name, summary, log_path, crash
                        ),
                        true,
                    );
                }
                self.engine_diagnostics.push(EngineDiagnosticView {
                    game,
                    side,
                    name,
                    log_path,
                    crash_path,
                    summary,
                    tail,
                });
                if self.engine_diagnostics.len() > 24 {
                    self.engine_diagnostics.remove(0);
                }
            }
            MatchEvent::Log { level, message } => {
                if level == "error" {
                    self.notice = Some(Notice {
                        text: message,
                        error: true,
                    });
                } else if level == "warn" && self.notice.as_ref().map_or(true, |n| !n.error) {
                    self.notice = Some(Notice {
                        text: message,
                        error: false,
                    });
                }
            }
            MatchEvent::MatchEnd {
                finished_games,
                decided,
                draws,
                red_wins,
                black_wins,
                aborted,
                records,
                scoreboard,
                elapsed_ms,
                stats,
                ..
            } => {
                self.saw_match_end = true;
                self.finished_games = finished_games;
                self.decided = decided;
                self.draws = draws;
                self.red_wins = red_wins;
                self.black_wins = black_wins;
                self.records = records;
                self.scoreboard = scoreboard;
                if let Some(stats) = stats {
                    self.match_stats = Some(stats);
                }
                // 并行批次若在异常/停止时出现过未按顺序提交的完赛结果，以
                // MatchEnd 的权威 finished_games 为准裁掉“多出来的”临时记录。
                self.history.retain(|row| row.game <= finished_games);
                self.completed_games
                    .retain(|game, _| *game <= finished_games);
                self.rebuild_game_results(finished_games);
                self.elapsed_ms = elapsed_ms;
                self.pause_requested_ui = false;
                self.clock_anchor = None;
                for thought in &mut self.thoughts {
                    thought.stop_thinking();
                }
                if let Some(session) = self.session.as_mut() {
                    session.status = if aborted || finished_games < session.total_games {
                        SessionStatus::Active
                    } else {
                        SessionStatus::Completed
                    };
                }
                if aborted {
                    self.phase = Phase::Idle;
                    if self.session.is_none() {
                        self.set_notice(
                            "对战已停止；本次对战记录未保存，已归档的完整棋谱仍保留。",
                            false,
                        );
                    } else {
                        self.set_notice("对战已停止；已经完成的对局棋谱仍保存在棋谱目录。", false);
                    }
                } else {
                    self.phase = Phase::Finished;
                    let seconds = elapsed_ms as f64 / 1000.0;
                    self.set_notice(
                        format!(
                            "全部 {finished_games} 盘完成：{decided} 盘分胜负、{draws} 盘和棋，用时 {seconds:.1} 秒。已导出棋谱 {} 份。",
                            self.records.len()
                        ),
                        false,
                    );
                }
                self.refresh_archive_records();
                self.save_session_now();
            }
            MatchEvent::Error { message, fatal } => {
                self.set_notice(
                    format!("{}{}", if fatal { "致命错误：" } else { "" }, message),
                    true,
                );
            }
        }
        self.sync_parallel_focus();
    }

    fn poll_workers(&mut self, ctx: &egui::Context) {
        // 批量取事件：高速引擎一帧内可能产生数百条 info。连续到达的 Thinking
        // 只需把同一引擎的最后一条交给 UI（最后一条包含最新深度/评分/箭头），
        // 其余事件（MovePlayed/GameEnd/MatchEnd 等）按原顺序完整处理。
        let mut messages: Vec<WorkerMsg> = Vec::new();
        while let Ok(message) = self.worker_rx.try_recv() {
            messages.push(message);
        }
        let thinking_key = |message: &WorkerMsg| -> Option<(u64, u32, Color)> {
            if let WorkerMsg::RunnerEvent {
                run_id,
                event: MatchEvent::Thinking { game, side, .. },
            } = message
            {
                Some((*run_id, *game, *side))
            } else {
                None
            }
        };
        let mut skip: HashSet<usize> = HashSet::new();
        let has_structured_info = |message: &WorkerMsg| -> bool {
            matches!(
                message,
                WorkerMsg::RunnerEvent {
                    event: MatchEvent::Thinking { info: Some(_), .. },
                    ..
                }
            )
        };
        let mut index = 0;
        while index < messages.len() {
            let Some(key) = thinking_key(&messages[index]) else {
                index += 1;
                continue;
            };
            // 同一方连续 Thinking 合并处理，但必须保留“最后一条带结构化
            // info 的事件”：有些引擎紧随 info 后发 `info string ...`（info
            // 为 None），若只留最后一条会丢掉最新 NPS、评分与首选着。
            let mut end = index + 1;
            let mut last_info = has_structured_info(&messages[index]).then_some(index);
            let mut last_overall = index;
            while end < messages.len() && thinking_key(&messages[end]) == Some(key) {
                if has_structured_info(&messages[end]) {
                    last_info = Some(end);
                }
                last_overall = end;
                end += 1;
            }
            for position in index..end {
                if position != last_overall && Some(position) != last_info {
                    skip.insert(position);
                }
            }
            index = end;
        }
        for (index, message) in messages.into_iter().enumerate() {
            if skip.contains(&index) {
                continue;
            }
            match message {
                WorkerMsg::ProbeResult { engine_id, result } => {
                    self.handle_probe_result(engine_id, result);
                }
                WorkerMsg::RunnerEvent { run_id, event } => {
                    if self.running.as_ref().map(|r| r.id) == Some(run_id) {
                        self.apply_event(event);
                    }
                }
                WorkerMsg::RunnerDiag { run_id, line } => {
                    if self.running.as_ref().map(|r| r.id) == Some(run_id) {
                        if self.last_diag.len() >= DIAG_LIMIT {
                            self.last_diag.pop_front();
                        }
                        self.last_diag.push_back(truncate_chars(&line, 320));
                    }
                }
                WorkerMsg::RunnerStreamClosed { run_id } => {
                    if let Some(run) = self.running.as_mut().filter(|r| r.id == run_id) {
                        run.stdout_closed = true;
                        run.stdout_closed_at = Some(Instant::now());
                    }
                }
                WorkerMsg::CloudFinished { query_id, results } => {
                    if query_id == self.cloud_query_id {
                        self.cloud_running = false;
                        self.cloud_status = format!(
                            "云库查询完成：{} 个局面，{} 个达到阈值",
                            results.len(),
                            results
                                .iter()
                                .filter(|result| result
                                    .passes_threshold(self.config.ui.cloud_score_threshold))
                                .count()
                        );
                        self.cloud_results = results;
                    }
                }
                WorkerMsg::UpdateFinished { result } => {
                    self.update_checking = false;
                    match &result {
                        Ok(info) if info.update_available => {
                            self.set_notice(
                                format!(
                                    "发现新版本 {}（当前 v{}）。打开“系统”菜单可查看发布说明并下载。",
                                    info.latest_tag, info.current_version
                                ),
                                false,
                            );
                        }
                        Ok(info) => {
                            self.set_notice(
                                format!(
                                    "已是最新版本（v{}；GitHub 最新发布 {}）。",
                                    info.current_version, info.latest_tag
                                ),
                                false,
                            );
                        }
                        Err(error) => {
                            self.set_notice(format!("检查更新失败：{error}"), true);
                        }
                    }
                    self.update_result = Some(result);
                }
            }
        }
        // 每帧给引擎输出线程一个重绘机会；UI 不阻塞等对局。
        if self.running.is_some() || self.cloud_running || self.update_checking {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }

    fn poll_child(&mut self, ctx: &egui::Context) {
        let mut finish: Option<ExitStatus> = None;
        let mut force_kill = false;
        if let Some(run) = self.running.as_mut() {
            if run.exit_status.is_none() {
                match run.child.try_wait() {
                    Ok(Some(status)) => run.exit_status = Some(status),
                    Ok(None) => {}
                    Err(_) => {}
                }
            }
            if run.stdout_closed {
                if let Some(status) = run.exit_status {
                    finish = Some(status);
                } else if run
                    .stdout_closed_at
                    .map_or(false, |t| t.elapsed() > Duration::from_secs(2))
                {
                    force_kill = true;
                }
            }
            if let Some(stop_at) = run.stop_sent_at {
                if run.exit_status.is_none() && stop_at.elapsed() > Duration::from_secs(3) {
                    force_kill = true;
                }
            }
            if force_kill && run.exit_status.is_none() {
                let _ = run.child.kill();
            }
        }
        if let Some(status) = finish {
            self.finalize_run(status, ctx);
        }
    }

    fn finalize_run(&mut self, status: ExitStatus, ctx: &egui::Context) {
        let Some(run) = self.running.take() else {
            return;
        };
        let _ = fs::remove_file(&run.snapshot);
        if let Some(path) = &run.resume_file {
            let _ = fs::remove_file(path);
        }
        let success = status.success();
        if !self.saw_match_end || !success {
            self.phase = Phase::Idle;
            self.pause_requested_ui = false;
            self.clock_anchor = None;
            for thought in &mut self.thoughts {
                thought.stop_thinking();
            }
            let suffix = self
                .last_diag
                .iter()
                .rev()
                .find(|line| !line.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| "没有诊断输出".into());
            self.set_notice(
                format!(
                    "命令行进程异常结束（{}）：{suffix}",
                    status
                        .code()
                        .map(|c| format!("退出码 {c}"))
                        .unwrap_or_else(|| "被终止".into())
                ),
                true,
            );
        }
        // 把最终状态写回任务存档：正常结束时为 Completed；
        // 进程异常退出/被强制关闭时仍是 Active，下次打开可“继续上次对局”。
        if self.session.is_some() {
            self.save_session_now();
        }
        ctx.request_repaint();
    }

    fn start_match(&mut self) {
        if self.running.is_some() || self.is_locked() {
            return;
        }
        // 运行时再兜底同步一次规则选项（例如引擎选项来自旧配置缓存）。
        if !sync_rule_options(&mut self.config).is_empty() {
            self.dirty = true;
        }
        if let Err(error) = self.config.validate_structure() {
            self.set_notice(error, true);
            return;
        }
        let resolved = match self.config.resolve(&self.base_dir) {
            Ok(resolved) => resolved,
            Err(error) => {
                self.set_notice(error, true);
                return;
            }
        };
        if !self.cli_path.is_file() {
            self.set_notice(
                format!(
                    "找不到命令行程序 {}；请保持 enginepk（Windows 为 enginepk.exe）与 enginepk-gui 在同一目录。",
                    self.cli_path.display()
                ),
                true,
            );
            return;
        }
        self.save_config();
        let snapshot_config = resolved.to_config();
        let total_games = snapshot_config.game.total_games;
        let previous_session = self.session.take();
        self.resuming = false;
        let new_session = MatchSession {
            version: SESSION_SCHEMA_VERSION,
            status: SessionStatus::Active,
            config: snapshot_config.clone(),
            total_games,
            saved_at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            ..Default::default()
        };
        if self.launch_run(snapshot_config, None) {
            self.session = Some(new_session);
            self.session_dirty = true;
            self.save_session_now();
        } else {
            // 启动失败（例如快照写不进去）：保留原来的任务存档。
            self.session = previous_session;
            self.resuming = false;
        }
    }

    /// 任务存档是否处于“未下完、可续赛”的状态。
    fn session_can_resume(&self) -> bool {
        self.session.as_ref().is_some_and(MatchSession::can_resume)
    }

    /// 继续上次未完成的对局任务：用存档里的任务配置快照重新启动 CLI，
    /// 并通过 `--resume` 让它跳过已完成盘次、只下剩余对局。
    fn resume_last_match(&mut self) {
        if self.running.is_some() || self.is_locked() {
            return;
        }
        let Some(session) = self.session.clone() else {
            return;
        };
        if !session.can_resume() {
            return;
        }
        if let Err(error) = session.config.validate_structure() {
            self.set_notice(
                format!(
                    "无法继续上次对局任务：任务配置快照无效（{error}）。可点“放弃续赛”后重新开始新的对战。"
                ),
                true,
            );
            return;
        }
        let resolved = match session.config.resolve(&self.base_dir) {
            Ok(resolved) => resolved,
            Err(error) => {
                self.set_notice(
                    format!(
                        "无法继续上次对局任务：{error}。请恢复引擎文件/配置，或点“放弃续赛”后重新开始。"
                    ),
                    true,
                );
                return;
            }
        };
        if !self.cli_path.is_file() {
            self.set_notice(
                format!(
                    "找不到命令行程序 {}；请保持 enginepk（Windows 为 enginepk.exe）与 enginepk-gui 在同一目录。",
                    self.cli_path.display()
                ),
                true,
            );
            return;
        }
        let snapshot_config = resolved.to_config();
        let next_game = session.next_game_number();
        let finished = session.finished_games;
        let total = session.total_games;
        if self.launch_run(snapshot_config, Some(session.resume_state())) {
            self.set_notice(
                format!(
                    "正在继续上次对局任务：已完成 {finished} / {total} 盘，接下来从第 {next_game} 盘开始。"
                ),
                false,
            );
        }
    }

    /// 放弃续赛：保留显示的历史与已导出的棋谱文件，只是不再提示“继续上次对局”。
    fn abandon_session(&mut self) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if !session.can_resume() {
            return;
        }
        session.status = SessionStatus::Abandoned;
        self.session_dirty = true;
        self.save_session_now();
        self.status_message = "已放弃续赛；上次对局进度保留显示，可随时开始新的对战。".into();
        self.set_notice(
            "已放弃上次未完成的对局任务；已导出的棋谱文件不会被删除。",
            false,
        );
    }

    /// 把窗口中的对局进度同步进内存里的任务存档对象。
    fn sync_session(&mut self) {
        let focus_game = self.current_game;
        let focus_completed = focus_game.is_some_and(|game| {
            self.completed_games.contains_key(&game)
                || self.history.iter().any(|row| row.game == game)
                || self
                    .parallel_games
                    .get(&game)
                    .is_some_and(|state| state.finished)
        });
        let to_session_move = |mv: &MoveChip| SessionMove {
            ply: mv.ply,
            side: mv.side,
            uci: mv.uci.clone(),
            notation: mv.notation.clone(),
            check: mv.check,
        };
        let current_snapshot = focus_game.map(|game| SessionCurrentGame {
            game,
            round: self.round,
            total_games: self.total_games,
            red: self.current_red.clone(),
            black: self.current_black.clone(),
            initial_fen: self.current_initial_fen.clone(),
            moves: self.last_moves.iter().map(&to_session_move).collect(),
            clocks_ms: [
                self.clock_display(Color::Red),
                self.clock_display(Color::Black),
            ],
            board_fen: self.board_position.to_fen(),
            evaluations: self.evaluation_points.values().cloned().collect(),
            ended: focus_completed,
        });
        let mut partial_games: Vec<SessionCurrentGame> = Vec::new();
        if let Some(snapshot) = &current_snapshot {
            if !focus_completed && !snapshot.moves.is_empty() {
                partial_games.push(snapshot.clone());
            }
        }
        if self.config.game.parallel_games > 1 {
            for state in self.parallel_games.values() {
                // 焦点盘来自上面的 top-level 快照；其余并行盘的棋谱、着法、
                // 剩余时间与评估也分别保存，续赛时全部恢复到各自当前盘面。
                if state.finished
                    || state.game <= self.finished_games
                    || self.current_game == Some(state.game)
                    || state.last_moves.is_empty()
                {
                    continue;
                }
                partial_games.push(SessionCurrentGame {
                    game: state.game,
                    round: state.round,
                    total_games: self.total_games,
                    red: Some(state.red.clone()),
                    black: Some(state.black.clone()),
                    initial_fen: state.initial_fen.clone(),
                    moves: state.last_moves.iter().map(&to_session_move).collect(),
                    clocks_ms: state.clocks,
                    board_fen: state.board_position.to_fen(),
                    evaluations: state.evaluation_points.values().cloned().collect(),
                    ended: false,
                });
            }
        }
        partial_games.sort_by_key(|game| game.game);
        partial_games.dedup_by_key(|game| game.game);
        let Some(session) = self.session.as_mut() else {
            return;
        };
        session.total_games = self.total_games;
        session.finished_games = self.finished_games;
        session.decided = self.decided;
        session.draws = self.draws;
        session.red_wins = self.red_wins;
        session.black_wins = self.black_wins;
        session.elapsed_ms = self.elapsed_ms;
        session.scoreboard = self.scoreboard.clone();
        // 只保存与已完成盘次一致的逐盘结果，避免 GameEnd 与 Progress 之间的中间态。
        let recorded = (self.finished_games as usize).min(self.game_results.len());
        session.results = self.game_results[..recorded].to_vec();
        // 只有 CLI 的 Progress 事件才更新 finished_games，它与 GameEnd 之间可能有一帧的
        // “中间态”（history 已多出一行、finished_games 还没加）。存档只截取前
        // finished_games 盘，并据此派生 records，保证存档始终自洽、续赛不会重复计盘。
        let completed = (self.finished_games as usize).min(self.history.len());
        session.history = self
            .history
            .get(..completed)
            .unwrap_or(&[])
            .iter()
            .map(|row| SessionGameRow {
                game: row.game,
                red: row.red.clone(),
                black: row.black.clone(),
                result: row.result,
                reason_label: row.reason_label.clone(),
                detail: row.detail.clone(),
                plies: row.plies,
                record_paths: row.record_paths.clone(),
                record_dir: row.record_dir.clone(),
            })
            .collect();
        session.records = session
            .history
            .iter()
            .flat_map(|row| row.record_paths.iter().cloned())
            .collect();
        session.current_game = current_snapshot;
        session.partial_games = partial_games;
        session.saved_at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    }

    fn mark_session_dirty(&mut self) {
        if self.session.is_some() {
            self.session_dirty = true;
        }
    }

    /// 立即把当前进度写入 `match_session.json`。
    fn save_session_now(&mut self) {
        if self.session.is_none() {
            return;
        }
        self.sync_session();
        let Some(session) = self.session.clone() else {
            return;
        };
        match session.save(&self.session_path) {
            Ok(()) => {
                self.session_dirty = false;
                self.last_session_save = Some(Instant::now());
            }
            Err(error) => {
                self.session_dirty = false;
                if !self.is_locked() {
                    self.set_notice(error, true);
                }
            }
        }
    }

    /// 用任务存档恢复界面：历史对局、着法列表、积分榜、棋盘与统计。
    fn restore_session(&mut self, session: MatchSession) {
        self.total_games = session.total_games;
        self.finished_games = session.finished_games;
        self.decided = session.decided;
        self.draws = session.draws;
        self.red_wins = session.red_wins;
        self.black_wins = session.black_wins;
        self.elapsed_ms = session.elapsed_ms;
        self.records = session.records.clone();
        self.scoreboard = session.scoreboard.clone();
        self.game_results = session.results.clone();
        // 旧存档的 results 按赛程完成顺序保存（并行批次也按赛程顺序提交）；
        // 按盘号重建账本，Progress 到达后即可按盘号重组而不依赖完成先后。
        self.completed_games.clear();
        let order: Vec<u32> = session
            .config
            .schedule()
            .map(|games| games.iter().map(|game| game.number).collect())
            .unwrap_or_else(|_| (1..=session.finished_games).collect());
        for (index, record) in session
            .results
            .iter()
            .take(session.finished_games as usize)
            .enumerate()
        {
            if let Some(number) = order.get(index).copied() {
                self.completed_games.insert(number, record.clone());
            }
        }
        self.match_stats = Some(crate::stats::compute_stats(
            &self.scoreboard,
            &self.game_results,
            self.config.game.confidence,
            &self.config.game.sprt,
        ));
        self.history = session
            .history
            .iter()
            .map(|row| HistoryRow {
                game: row.game,
                red: row.red.clone(),
                black: row.black.clone(),
                result: row.result,
                reason_label: row.reason_label.clone(),
                detail: row.detail.clone(),
                plies: row.plies,
                record_paths: row.record_paths.clone(),
                record_dir: row.record_dir.clone(),
            })
            .collect();
        if let Some(current) = &session.current_game {
            self.current_game = Some(current.game);
            self.round = current.round;
            self.current_red = current.red.clone();
            self.current_black = current.black.clone();
            // 旧版任务存档不保存每一步 FEN：从起始局面重放一次，供着法悬停预览。
            let restore_fen = if current.initial_fen.trim().is_empty() {
                INITIAL_FEN
            } else {
                current.initial_fen.as_str()
            };
            let mut replay = XiangqiPosition::from_fen(restore_fen).ok();
            self.last_moves = current
                .moves
                .iter()
                .map(|mv| {
                    let fen_after = replay.as_mut().and_then(|position| {
                        let mv = XiangqiMove::from_str(&mv.uci).ok()?;
                        let next = position.apply_legal(mv).ok()?;
                        *position = next;
                        Some(position.to_fen())
                    });
                    MoveChip {
                        ply: mv.ply,
                        side: mv.side,
                        uci: mv.uci.clone(),
                        notation: mv.notation.clone(),
                        check: mv.check,
                        fen_after,
                    }
                })
                .collect();
            self.evaluation_points = current
                .evaluations
                .iter()
                .cloned()
                .map(|point| (point.ply, point))
                .collect();
            self.clocks = current.clocks_ms;
            if !current.initial_fen.trim().is_empty() {
                self.current_initial_fen = current.initial_fen.clone();
            }
            if let Ok(position) = XiangqiPosition::from_fen(&current.board_fen) {
                self.board_position = position;
            }
            self.board_last_move = current
                .moves
                .last()
                .and_then(|mv| XiangqiMove::from_str(&mv.uci).ok())
                .map(|mv| (mv.from, mv.to));
            self.board_history.clear();
            self.board_selected = None;
            self.board_legal_targets.clear();
            self.board_mode = BoardMode::Play;
            self.board_message = None;
            self.clock_anchor = None;
        }
        // 并行批次停止时可能同时保存了多盘未完成棋谱；重开后先把它们都恢复
        // 到并行总览，切换查看任意一盘时不会丢其他盘的状态。
        if self.config.game.parallel_games > 1 && !session.partial_games.is_empty() {
            self.parallel_games.clear();
            for partial in &session.partial_games {
                let (Some(red), Some(black)) = (partial.red.clone(), partial.black.clone()) else {
                    continue;
                };
                let resume_moves: Vec<ResumeMove> = partial
                    .moves
                    .iter()
                    .map(|mv| ResumeMove {
                        ply: mv.ply,
                        side: mv.side,
                        uci: mv.uci.clone(),
                        notation: mv.notation.clone(),
                        check: mv.check,
                    })
                    .collect();
                let (chips, board, last_move) =
                    move_chips_from_resume(&partial.initial_fen, &resume_moves);
                let board = board
                    .or_else(|| XiangqiPosition::from_fen(&partial.board_fen).ok())
                    .unwrap_or_default();
                self.parallel_games.insert(
                    partial.game,
                    ParallelGameState {
                        game: partial.game,
                        round: partial.round,
                        red,
                        black,
                        initial_fen: partial.initial_fen.clone(),
                        board_position: board,
                        board_last_move: last_move,
                        last_moves: chips,
                        thoughts: Default::default(),
                        evaluation_points: partial
                            .evaluations
                            .iter()
                            .cloned()
                            .map(|point| (point.ply, point))
                            .collect(),
                        clocks: partial.clocks_ms,
                        finished: false,
                        result: None,
                        result_label: String::new(),
                    },
                );
            }
        }
        self.status_message = if session.can_resume() {
            format!(
                "上次对局任务未完成：已完成 {} / {} 盘。点击上方“继续上次对局”接着下完剩余 {} 盘。",
                session.finished_games,
                session.total_games,
                session.remaining_games()
            )
        } else if session.status == SessionStatus::Completed
            || session.finished_games >= session.total_games
        {
            format!(
                "上次对局已完成：{} / {} 盘。",
                session.finished_games, session.total_games
            )
        } else {
            format!(
                "上次对局任务已放弃（{} / {} 盘）。",
                session.finished_games, session.total_games
            )
        };
        self.session = Some(session);
        self.session_dirty = false;
        self.sync_parallel_focus();
    }

    /// 重新扫描红胜/黑胜/和棋三个棋谱目录，更新“历史棋谱”列表。
    fn refresh_archive_records(&mut self) {
        let dirs: Vec<(String, PathBuf)> = [
            (
                i18n::t("红胜", "Red win").to_string(),
                resolve_record_dir(&self.base_dir, &self.config.game.record_dirs.red_win),
            ),
            (
                i18n::t("黑胜", "Black win").to_string(),
                resolve_record_dir(&self.base_dir, &self.config.game.record_dirs.black_win),
            ),
            (
                i18n::t("和棋", "Draw").to_string(),
                resolve_record_dir(&self.base_dir, &self.config.game.record_dirs.draw),
            ),
        ]
        .to_vec();
        let refs: Vec<(&str, &Path)> = dirs
            .iter()
            .map(|(label, path)| (label.as_str(), path.as_path()))
            .collect();
        self.archive_records = scan_record_dirs(&refs);
    }

    fn open_record_preview(&mut self, views: Vec<RecordView>, opened_from: String) {
        if views.is_empty() {
            return;
        }
        self.preview = Some(RecordPreview {
            views,
            view_index: 0,
            step: 0,
            opened_from,
            auto_play: false,
            last_tick: None,
        });
    }

    /// 从联赛关系图/并行总览点进某一盘：仍在内存中的盘切换到主棋盘；已归档的
    /// 盘打开棋谱预览。未知或未开始的盘只提示，不乱切换当前局面。
    fn open_game_view(&mut self, game: u32) {
        if self.current_game == Some(game) {
            self.set_notice(format!("第 {game} 盘已是当前查看盘。"), false);
            return;
        }
        if self.parallel_games.contains_key(&game) {
            self.focus_parallel_game(game);
            self.set_notice(format!("已切换到第 {game} 盘。"), false);
            return;
        }
        let record_path = self
            .history
            .iter()
            .find(|row| row.game == game)
            .map(|row| row.record_paths.first().cloned());
        match record_path {
            Some(Some(path)) => self.open_record_file(Path::new(&path)),
            Some(None) => self.set_notice(format!("第 {game} 盘没有可打开的棋谱文件。"), false),
            None => self.set_notice(
                format!("第 {game} 盘尚未开始，或不在当前并行保留批次中。"),
                false,
            ),
        }
    }

    /// 打开棋谱文件并显示预览（不修改棋盘；可在预览窗口里把局面载入棋盘）。
    fn open_record_file(&mut self, path: &Path) {
        // 棋谱文件可能被移动过：按文件名在当前棋谱目录的扫描结果里找回。
        let resolved = if path.is_file() {
            path.to_path_buf()
        } else {
            self.archive_records
                .iter()
                .find(|record| record.path.file_name() == path.file_name())
                .map(|record| record.path.clone())
                .unwrap_or_else(|| path.to_path_buf())
        };
        let path = resolved.as_path();
        match RecordView::from_file(path) {
            Ok(views) => {
                let count = views.len();
                let title = file_label(&path.to_string_lossy());
                self.open_record_preview(views, title.clone());
                if count > 1 {
                    self.set_notice(
                        format!("已打开棋谱 {title}：文件内含 {count} 局，可在预览窗口切换。"),
                        false,
                    );
                }
            }
            Err(error) => {
                self.set_notice(format!("无法打开棋谱 {}：{error}", path.display()), true);
            }
        }
    }

    /// 从统计面板的局势图点击某一步：用当前盘的着法/评估构造一份临时只读棋谱，
    /// 打开棋谱预览并定位到该步，不修改主棋盘、不打断正在进行的对局。
    pub(super) fn open_current_game_review_at(&mut self, step: usize) {
        let start_fen = if self.current_initial_fen.trim().is_empty() {
            self.config
                .game
                .initial_fen
                .clone()
                .filter(|fen| XiangqiPosition::from_fen(fen).is_ok())
                .unwrap_or_else(|| INITIAL_FEN.to_string())
        } else {
            self.current_initial_fen.clone()
        };
        let Ok(start) = XiangqiPosition::from_fen(&start_fen) else {
            self.set_notice("当前对局起始局面无效，无法回看局势图。", true);
            return;
        };
        let mut positions = Vec::with_capacity(self.last_moves.len() + 1);
        positions.push(start);
        for chip in &self.last_moves {
            let Some(fen) = chip.fen_after.as_deref() else {
                self.set_notice("当前对局的部分局面记录缺失，无法回看。", true);
                return;
            };
            match XiangqiPosition::from_fen(fen) {
                Ok(position) => positions.push(position),
                Err(error) => {
                    self.set_notice(format!("无法解析当前对局的局面：{error}"), true);
                    return;
                }
            }
        }
        let game_no = self.current_game.unwrap_or(0);
        let finished = self.history.iter().rev().find(|row| row.game == game_no);
        let (result_code, result_label, termination, detail, red, black) = match finished {
            Some(row) => (
                row.result.pgn().to_string(),
                row.result.label_zh().to_string(),
                row.reason_label.clone(),
                row.detail.clone(),
                row.red.clone(),
                row.black.clone(),
            ),
            None => (
                String::new(),
                i18n::t("进行中", "In progress").to_string(),
                String::new(),
                String::new(),
                self.current_red
                    .as_ref()
                    .map(|engine| engine.name.clone())
                    .unwrap_or_default(),
                self.current_black
                    .as_ref()
                    .map(|engine| engine.name.clone())
                    .unwrap_or_default(),
            ),
        };
        let initial_fen = positions
            .first()
            .map(XiangqiPosition::to_fen)
            .unwrap_or(start_fen);
        let final_fen = positions
            .last()
            .map(XiangqiPosition::to_fen)
            .unwrap_or_default();
        let view = RecordView {
            title: i18n::pick(
                format!("第 {game_no} 盘 · 当前对局"),
                format!("Game {game_no} · current game"),
            ),
            source: "current".into(),
            name: "current".into(),
            index: 0,
            red,
            black,
            result: result_code,
            result_label,
            termination,
            detail,
            date: String::new(),
            event: i18n::t("EnginePK 当前对局", "EnginePK current game").to_string(),
            rule: i18n::rule_label(self.config.game.rule).to_string(),
            initial_fen,
            final_fen,
            moves: self
                .last_moves
                .iter()
                .map(|chip| chip.uci.clone())
                .collect(),
            notations: self
                .last_moves
                .iter()
                .map(|chip| chip.notation.clone())
                .collect(),
            positions,
            evaluations: self.evaluation_points.values().cloned().collect(),
        };
        let step = step.min(view.step_count());
        self.preview = Some(RecordPreview {
            views: vec![view],
            view_index: 0,
            step,
            opened_from: i18n::t("当前对局局势图", "Current game eval graph").to_string(),
            auto_play: false,
            last_tick: None,
        });
    }

    /// 预览“棋谱导入与云库”列表中某一项。
    fn open_imported_preview(&mut self, index: usize) {
        let Some(item) = self.imported_positions.get(index) else {
            return;
        };
        match RecordView::from_imported(item) {
            Ok(view) => {
                let title = view.title.clone();
                self.open_record_preview(vec![view], title);
            }
            Err(error) => {
                self.set_notice(format!("无法预览这局棋谱：{error}"), true);
            }
        }
    }

    /// 写出运行快照并启动 `enginepk run --events jsonl`；成功返回 true。
    /// `resume` 为 `Some` 时附带 `--resume <FILE>`（只下剩余盘次并累计成绩）。
    fn launch_run(&mut self, snapshot_config: AppConfig, resume: Option<ResumeState>) -> bool {
        let run_id = self.run_id_counter + 1;
        self.run_id_counter = run_id;
        let run_dir = std::env::temp_dir().join("enginepk").join("runs");
        if let Err(error) = fs::create_dir_all(&run_dir) {
            self.set_notice(format!("无法创建运行目录：{error}"), true);
            return false;
        }
        let snapshot = run_dir.join(format!("run-{}-{run_id}.json", std::process::id()));
        let snapshot_json = match serde_json::to_string_pretty(&snapshot_config) {
            Ok(json) => json,
            Err(error) => {
                self.set_notice(format!("无法生成运行快照：{error}"), true);
                return false;
            }
        };
        if let Err(error) = fs::write(&snapshot, snapshot_json) {
            self.set_notice(format!("无法写入运行快照：{error}"), true);
            return false;
        }
        let mut resume_file: Option<PathBuf> = None;
        if let Some(state) = &resume {
            let path = run_dir.join(format!("run-{}-{run_id}.resume.json", std::process::id()));
            let json = match serde_json::to_string_pretty(state) {
                Ok(json) => json,
                Err(error) => {
                    let _ = fs::remove_file(&snapshot);
                    self.set_notice(format!("无法生成续赛状态：{error}"), true);
                    return false;
                }
            };
            if let Err(error) = fs::write(&path, json) {
                let _ = fs::remove_file(&snapshot);
                self.set_notice(format!("无法写入续赛状态：{error}"), true);
                return false;
            }
            resume_file = Some(path);
        }
        let mut command = Command::new(&self.cli_path);
        command
            .arg("run")
            .arg("--config")
            .arg(&snapshot)
            .arg("--events")
            .arg("jsonl")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(path) = &resume_file {
            command.arg("--resume").arg(path);
        }
        hide_console(&mut command);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                let _ = fs::remove_file(&snapshot);
                if let Some(path) = &resume_file {
                    let _ = fs::remove_file(path);
                }
                self.set_notice(format!("无法启动命令行对战进程：{error}"), true);
                return false;
            }
        };
        let stdin = child.stdin.take();
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = fs::remove_file(&snapshot);
            if let Some(path) = &resume_file {
                let _ = fs::remove_file(path);
            }
            self.set_notice("无法取得命令行 stdout", true);
            return false;
        };
        let stderr = child.stderr.take();

        let resuming = resume.is_some();
        self.resuming = resuming;
        self.saw_match_end = false;
        self.pause_requested_ui = false;
        self.stop_confirm_open = false;
        self.last_diag.clear();
        self.notice = None;
        self.phase = Phase::Initializing;
        self.status_message = if resuming {
            "正在继续上次对局任务…".into()
        } else {
            "正在启动命令行与双方引擎…".into()
        };
        self.thoughts = [ThoughtState::default(), ThoughtState::default()];
        self.clock_anchor = None;
        self.parallel_games.clear();
        if resuming {
            // 续赛：保留已恢复的历史/统计/棋盘，等 CLI 事件接着累计。
            self.total_games = snapshot_config.game.total_games;
        } else {
            self.finished_games = 0;
            self.decided = 0;
            self.draws = 0;
            self.red_wins = 0;
            self.black_wins = 0;
            self.elapsed_ms = 0;
            self.history.clear();
            self.records.clear();
            self.scoreboard.clear();
            self.match_stats = None;
            self.game_results.clear();
            self.completed_games.clear();
            self.engine_diagnostics.clear();
            self.evaluation_points.clear();
            self.last_evaluations.clear();
            self.current_game = None;
            self.current_red = None;
            self.current_black = None;
            self.last_moves.clear();
            self.clocks = [
                snapshot_config.game.game_time_ms(),
                snapshot_config.game.game_time_ms(),
            ];
            self.total_games = snapshot_config.game.total_games;
            self.current_initial_fen = snapshot_config
                .game
                .initial_fen
                .clone()
                .unwrap_or_else(|| INITIAL_FEN.to_string());
        }
        if resuming {
            // 恢复事件（带 resume_moves 的 GameStart）尚未到达前，别让节流
            // 自动保存用空 last_moves 覆盖刚载入的总/并行续下快照。
            self.last_session_save = Some(Instant::now());
            self.last_moves.clear();
        }
        self.running = Some(RunningRun {
            id: run_id,
            child,
            stdin,
            snapshot,
            resume_file,
            stdout_closed: false,
            exit_status: None,
            stop_sent_at: None,
            stdout_closed_at: None,
        });

        let tx = self.worker_tx.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if line.trim().is_empty() {
                    continue;
                }
                match serde_json::from_str::<MatchEvent>(&line) {
                    Ok(event) => {
                        if tx.send(WorkerMsg::RunnerEvent { run_id, event }).is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        if tx
                            .send(WorkerMsg::RunnerDiag {
                                run_id,
                                line: format!("无法解析事件：{error}；原文：{line}"),
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
            let _ = tx.send(WorkerMsg::RunnerStreamClosed { run_id });
            ctx.request_repaint();
        });
        if let Some(stderr) = stderr {
            let tx = self.worker_tx.clone();
            let ctx = self.ctx.clone();
            thread::spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines() {
                    let Ok(line) = line else { break };
                    if tx.send(WorkerMsg::RunnerDiag { run_id, line }).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }
        true
    }

    fn send_control(&mut self, text: &str) -> bool {
        let Some(run) = self.running.as_mut() else {
            return false;
        };
        let Some(stdin) = run.stdin.as_mut() else {
            self.set_notice("命令行控制管道不可用", true);
            return false;
        };
        let ok = writeln!(stdin, "{text}")
            .and_then(|_| stdin.flush())
            .is_ok();
        if !ok {
            self.set_notice("无法向命令行发送控制指令", true);
        }
        ok
    }

    /// 用户确认停止后：先通知 CLI 立即停所有引擎；`save_record` 时把当前
    /// 未完成棋谱（并行批次中的各盘）写入任务存档以便下次从当前盘面续下；
    /// 不保存时删除任务存档并不再写入任何记录。
    fn perform_stop(&mut self, save_record: bool) {
        if self.running.is_none() {
            self.stop_confirm_open = false;
            return;
        }
        let sent = self.send_control("stop");
        if save_record {
            if let Some(session) = self.session.as_mut() {
                if session.finished_games < session.total_games {
                    session.status = SessionStatus::Active;
                }
            }
            self.session_dirty = true;
            // 发送 stop 后立刻保存（事件尚未被 poll 前），此时 phase 仍是 Running，
            // clock_display 能扣掉当前思考已用时间，保存最准确的剩余时间。
            self.save_session_now();
        } else if sent {
            // “停止对战并不保存记录”：丢弃任务存档；已完成的归档棋谱文件不动。
            self.session = None;
            self.session_dirty = false;
            let _ = fs::remove_file(&self.session_path);
        }
        if sent {
            self.pause_requested_ui = false;
            self.phase = Phase::Stopping;
            for thought in &mut self.thoughts {
                thought.stop_thinking();
            }
            if let Some(run) = self.running.as_mut() {
                run.stop_sent_at = Some(Instant::now());
            }
            if save_record {
                self.set_notice(
                    "已立即停止一切引擎思考；当前未完成棋谱已保存，下次打开点“继续上次对局”可直接从当前盘面继续。",
                    false,
                );
            } else {
                self.set_notice(
                    "已立即停止一切引擎思考；本次对战记录未保存（棋谱目录中已归档的完整棋谱仍保留）。",
                    false,
                );
            }
        } else {
            self.set_notice("无法向命令行发送停止指令；对局仍在进行。", true);
        }
    }

    // ───────────────────────── 棋盘：实况同步、自由走子、摆棋编辑 ─────────────────────────

    /// 只在棋盘局面变化时重新做合法性校验，避免每帧多次生成/解析 FEN。
    fn board_valid(&mut self) -> Option<XiangqiPosition> {
        let fen = self.board_position.to_fen();
        if let Some((cached_fen, cached_valid)) = &self.board_valid_cache {
            if cached_fen == &fen {
                return cached_valid.clone();
            }
        }
        let valid = XiangqiPosition::from_fen(&fen).ok();
        self.board_valid_cache = Some((fen, valid.clone()));
        valid
    }

    fn clear_board_selection(&mut self) {
        self.board_selected = None;
        self.board_legal_targets.clear();
    }

    fn sync_board_from_fen(&mut self, fen: &str, last_move: Option<&str>, clear_history: bool) {
        let Ok(position) = XiangqiPosition::from_fen(fen) else {
            return;
        };
        let previous = self.board_position.clone();
        if clear_history {
            self.board_history.clear();
        } else if self.board_history.len() < 400 {
            self.board_history.push(self.board_position.clone());
        }
        self.board_position = position;
        self.clear_board_selection();
        self.board_mode = BoardMode::Play;
        let moved = last_move
            .and_then(|text| XiangqiMove::from_str(text).ok())
            .map(|mv| (mv.from, mv.to));
        self.board_last_move = moved;
        // 真实落子：记录移动的棋子，绘制时在起点/目标交点之间缓入-缓出，最后
        // 精确落在目标交点中心；重载局面/换盘不播放动画。
        self.board_move_animation = moved.and_then(|(from, to)| {
            previous.piece_at(from).map(|piece| BoardMoveAnimation {
                piece,
                from,
                to,
                started: Instant::now(),
                duration: Duration::from_millis(240),
            })
        });
        self.board_message = None;
    }

    fn enable_board_module(&mut self) {
        if let Some(pref) = self
            .config
            .ui
            .modules
            .iter_mut()
            .find(|pref| pref.id == "board")
        {
            if !pref.enabled {
                pref.enabled = true;
                self.dirty = true;
            }
        }
    }

    fn load_board_position(&mut self, fen: &str, message: impl Into<String>) {
        let canonical = match XiangqiPosition::from_fen(fen) {
            Ok(position) => position.to_fen(),
            Err(error) => {
                self.set_notice(format!("无法加载局面：{error}"), true);
                return;
            }
        };
        self.sync_board_from_fen(&canonical, None, true);
        self.board_mode = BoardMode::Play;
        self.edit_erase = false;
        self.board_message = Some(message.into());
        self.enable_board_module();
        self.set_notice(
            "局面已加载到棋盘；可继续在棋盘上走子/摆棋，或设为对战起始局面。",
            false,
        );
    }

    fn reset_board_to_start(&mut self) {
        let fen = self
            .config
            .game
            .initial_fen
            .clone()
            .filter(|fen| XiangqiPosition::from_fen(fen).is_ok())
            .unwrap_or_else(|| INITIAL_FEN.to_string());
        let label = if self.config.game.initial_fen.is_some() {
            "已重置为配置的对战起始局面"
        } else {
            "已重置为标准初始局面"
        };
        self.load_board_position(&fen, label);
    }

    fn apply_board_action(&mut self, action: BoardAction) {
        match action {
            BoardAction::None => {}
            BoardAction::Undo => {
                if self.is_locked() {
                    return;
                }
                if let Some(previous) = self.board_history.pop() {
                    self.board_position = previous;
                    self.clear_board_selection();
                    self.board_last_move = None;
                    self.board_move_animation = None;
                    self.board_message = Some("已撤销上一步".into());
                } else {
                    self.board_message = Some("没有可撤销的着法或摆棋记录".into());
                }
            }
            BoardAction::Reset => {
                if !self.is_locked() {
                    self.reset_board_to_start();
                }
            }
            BoardAction::SetStart => {
                if self.is_locked() {
                    return;
                }
                match self.board_valid() {
                    Some(position) => {
                        let fen = position.to_fen();
                        self.config.game.initial_fen = Some(fen.clone());
                        self.board_position = position;
                        self.board_history.clear();
                        self.board_mode = BoardMode::Play;
                        self.clear_board_selection();
                        self.dirty = true;
                        self.board_message = Some(format!("当前局面已设为对战起始局面：{fen}"));
                        self.set_notice(
                            "已把棋盘当前局面设为下一场对战的起始局面（写入 config.json）。",
                            false,
                        );
                    }
                    None => self.set_notice(
                        "局面不合法，无法设为起始局面：双方必须各恰有一个将/帅，士象兵等位置与数量必须合法。",
                        true,
                    ),
                }
            }
            BoardAction::ClearStart => {
                if self.is_locked() {
                    return;
                }
                self.config.game.initial_fen = None;
                self.dirty = true;
                self.board_message = Some("已清除自定义起始局面；下一场从标准初始局面开始".into());
                self.set_notice("已清除对战起始局面，恢复标准开局。", false);
            }
            BoardAction::ModePlay => {
                if self.is_locked() {
                    return;
                }
                match self.board_valid() {
                    Some(position) => {
                        self.board_position = position;
                        self.board_mode = BoardMode::Play;
                        self.clear_board_selection();
                        self.board_message = Some("走棋模式：点选己方棋子，再点高亮目标格".into());
                    }
                    None => self.set_notice(
                        "当前摆出的局面不合法，暂不能切回走棋模式；请补齐双方将/帅、调整士象兵位置或点“重置”。",
                        true,
                    ),
                }
            }
            BoardAction::ModeEdit => {
                if self.is_locked() {
                    return;
                }
                self.board_mode = BoardMode::Edit;
                self.clear_board_selection();
                self.board_message =
                    Some("摆棋模式：选择棋子后点棋盘放置；点“擦除”或右键格子可清空该格".into());
            }
        }
    }

    fn handle_board_click(&mut self, clicked: Option<u8>, secondary: Option<u8>) {
        if (clicked.is_none() && secondary.is_none()) || self.is_locked() {
            return;
        }
        if self.board_mode == BoardMode::Edit {
            let Some(target) = clicked.or(secondary) else {
                return;
            };
            if self.board_history.len() >= 200 {
                self.board_history.remove(0);
            }
            self.board_history.push(self.board_position.clone());
            if secondary.is_some() || self.edit_erase {
                self.board_position.board[target as usize] = None;
                self.board_message = Some(format!("已清空 {}", square_label(target)));
            } else {
                self.board_position.board[target as usize] = self.edit_piece;
                self.board_message = Some(format!(
                    "已在 {} 放置{}",
                    square_label(target),
                    self.edit_piece.map(piece_short_name).unwrap_or("空格")
                ));
            }
            self.board_position.rule60 = 0;
            self.board_position.check_counts = [0, 0];
            self.board_position.fullmove = 1;
            self.board_last_move = None;
            self.clear_board_selection();
            return;
        }

        // 走棋模式：严格按照中国象棋合法着法在棋盘上落子。
        let Some(valid) = self.board_valid() else {
            self.board_message =
                Some("局面不合法：请点“摆棋”补全将/帅或修正棋子位置，也可以点“重置”。".into());
            return;
        };
        if secondary.is_some() {
            self.clear_board_selection();
            return;
        }
        let Some(target) = clicked else {
            return;
        };
        if let Some(from) = self.board_selected {
            if self.board_legal_targets.contains(&target) {
                let mv = XiangqiMove { from, to: target };
                match valid.apply_legal(mv) {
                    Ok(next) => {
                        if self.board_history.len() >= 200 {
                            self.board_history.remove(0);
                        }
                        self.board_history.push(self.board_position.clone());
                        if let Some(piece) = self.board_position.piece_at(from) {
                            self.board_move_animation = Some(BoardMoveAnimation {
                                piece,
                                from,
                                to: target,
                                started: Instant::now(),
                                duration: Duration::from_millis(220),
                            });
                        }
                        self.board_position = next;
                        self.board_last_move = Some((from, target));
                        self.clear_board_selection();
                        self.board_message = None;
                    }
                    Err(error) => {
                        self.board_message = Some(format!("该着法不合法：{error}"));
                        self.clear_board_selection();
                    }
                }
                return;
            }
        }
        if let Some(piece) = valid.piece_at(target) {
            if piece.color == valid.side_to_move() {
                if self.board_selected == Some(target) {
                    self.clear_board_selection();
                } else {
                    self.board_selected = Some(target);
                    self.board_legal_targets = valid
                        .legal_moves_for(valid.side_to_move())
                        .into_iter()
                        .filter(|mv| mv.from == target)
                        .map(|mv| mv.to)
                        .collect();
                }
            } else {
                self.clear_board_selection();
            }
        } else {
            self.clear_board_selection();
        }
    }

    /// 棋盘上要绘制的箭头：当前行棋方正在搜索时画其实线首选着，另一方保留
    /// 自己的上一手首选作为虚线参考；后台思考则画其预计应着（PV 第二着）。
    fn displayed_arrows(&self) -> Vec<BoardArrow> {
        if !matches!(self.phase, Phase::Running | Phase::Pausing) {
            return Vec::new();
        }
        let moving_side = self.board_position.side_to_move();
        let mut arrows = Vec::new();
        for side in [Color::Red, Color::Black] {
            let thought = &self.thoughts[side.index()];
            if side == moving_side && thought.mode == EngineMode::Searching {
                if let Some(arrow) = thought
                    .arrow
                    .filter(|arrow| arrow.is_legal_in(&self.board_position))
                {
                    arrows.push(BoardArrow {
                        arrow,
                        side,
                        secondary: false,
                    });
                    continue;
                }
            } else if side != moving_side && thought.mode == EngineMode::Pondering {
                if let Some(arrow) = thought.ponder_arrow {
                    arrows.push(BoardArrow {
                        arrow,
                        side,
                        secondary: true,
                    });
                    continue;
                }
            }
            // 非行棋方（或新搜索尚无输出时）保留该方上一手首选箭头，虚线淡显。
            if let Some(arrow) = thought.last_arrow {
                arrows.push(BoardArrow {
                    arrow,
                    side,
                    secondary: true,
                });
            }
        }
        arrows
    }

    fn arrow_badge(&self, side: Color, arrow: ThinkingArrow, secondary: bool) -> (String, String) {
        let thought = &self.thoughts[side.index()];
        let label = if secondary && thought.mode == EngineMode::Pondering {
            thought
                .ponder_arrow_label
                .clone()
                .filter(|label| !label.trim().is_empty())
        } else if secondary {
            thought
                .last_arrow_label
                .clone()
                .filter(|label| !label.trim().is_empty())
        } else {
            thought
                .arrow_label
                .clone()
                .filter(|label| !label.trim().is_empty())
        }
        .unwrap_or_else(|| arrow.uci());
        let depth = if secondary {
            thought.arrow_depth.or(thought.last_depth)
        } else {
            thought.arrow_depth
        };
        let detail = depth
            .map(|depth| i18n::pick(format!(" · 深度 {depth}"), format!(" · depth {depth}")))
            .unwrap_or_default();
        let side_label = i18n::t(
            if side == Color::Red {
                "红方"
            } else {
                "黑方"
            },
            if side == Color::Red { "Red" } else { "Black" },
        );
        (
            i18n::pick(
                format!("{side_label} {label}{detail}"),
                format!("{side_label} {label}{detail}"),
            ),
            label,
        )
    }

    /// 悬停时在一个紧凑提示框中显示局面：供思考推测、历史着法和复盘着法共用。
    fn hover_position_preview(ui: &mut Ui, title: &str, fen: &str) {
        ui.set_min_width(276.0);
        ui.set_max_width(276.0);
        ui.label(
            RichText::new(title)
                .size(11.5)
                .strong()
                .color(theme::p().text),
        );
        if let Ok(position) = XiangqiPosition::from_fen(fen) {
            ui.add_space(2.0);
            Self::draw_board_canvas_inner(ui, &position, None, &[], None, &[], None, false, 27.0);
        } else {
            ui.label(i18n::t("局面无效", "Invalid position"));
        }
        ui.label(
            RichText::new(fen)
                .monospace()
                .size(8.5)
                .color(theme::p().muted),
        );
    }

    fn draw_board_canvas(&self, ui: &mut Ui) -> (Option<u8>, Option<u8>) {
        Self::draw_board_canvas_inner(
            ui,
            &self.board_position,
            self.board_selected,
            &self.board_legal_targets,
            self.board_last_move,
            &self.displayed_arrows(),
            self.board_move_animation.as_ref(),
            true,
            42.0,
        )
    }

    /// 在 `ui` 中绘制中国象棋棋盘。`position` 为要显示的局面；`selected`、
    /// `legal_targets` 与 `last_move` 控制高亮，`arrows` 为双方引擎箭头（主/参考）；
    /// `move_animation` 让刚落下的棋子从起点滑到目标交点；`allow_input == false`
    /// 时只读（棋谱预览与悬停预览使用，不影响主棋盘状态）。
    #[allow(clippy::too_many_arguments)]
    fn draw_board_canvas_inner(
        ui: &mut Ui,
        position: &XiangqiPosition,
        selected: Option<u8>,
        legal_targets: &[u8],
        last_move: Option<(u8, u8)>,
        arrows: &[BoardArrow],
        move_animation: Option<&BoardMoveAnimation>,
        allow_input: bool,
        max_cell: f32,
    ) -> (Option<u8>, Option<u8>) {
        let palette = theme::p();
        let size = (ui.available_width() / 10.2).clamp(27.0, max_cell).floor();
        let total = Vec2::new(size * 10.0, size * 11.0);
        let (rect, response) = ui.allocate_exact_size(
            total,
            if allow_input {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, egui::CornerRadius::same(8), palette.board_bg);
        painter.rect_stroke(
            rect.shrink(3.0),
            egui::CornerRadius::same(8),
            Stroke::new(1.4_f32, palette.board_line),
            egui::StrokeKind::Inside,
        );
        let origin = rect.min + Vec2::new(size, size * 0.95);
        let point = |file: i8, rank: i8| -> egui::Pos2 {
            origin + Vec2::new(file as f32 * size, (9 - rank) as f32 * size)
        };
        let line = Stroke::new(1.1_f32, palette.board_line);
        let border = Stroke::new(2.0_f32, palette.board_line);
        // 横线
        for rank in 0..=9i8 {
            painter.line_segment([point(0, rank), point(8, rank)], line);
        }
        // 纵线：中间 7 条在河界断开
        for file in 0..=8i8 {
            if file == 0 || file == 8 {
                painter.line_segment([point(file, 0), point(file, 9)], line);
            } else {
                painter.line_segment([point(file, 0), point(file, 4)], line);
                painter.line_segment([point(file, 5), point(file, 9)], line);
            }
        }
        // 外框加粗
        painter.line_segment([point(0, 0), point(8, 0)], border);
        painter.line_segment([point(0, 9), point(8, 9)], border);
        painter.line_segment([point(0, 0), point(0, 9)], border);
        painter.line_segment([point(8, 0), point(8, 9)], border);
        painter.line_segment([point(0, 4), point(8, 4)], border);
        painter.line_segment([point(0, 5), point(8, 5)], border);
        // 九宫斜线
        for (a, b) in [
            ((3, 0), (5, 2)),
            ((5, 0), (3, 2)),
            ((3, 7), (5, 9)),
            ((5, 7), (3, 9)),
        ] {
            painter.line_segment([point(a.0, a.1), point(b.0, b.1)], line);
        }
        // 炮位与兵位的小角标（提升棋盘辨识度）
        for (file, rank) in [
            (1, 2),
            (7, 2),
            (1, 7),
            (7, 7),
            (0, 3),
            (2, 3),
            (4, 3),
            (6, 3),
            (8, 3),
            (0, 6),
            (2, 6),
            (4, 6),
            (6, 6),
            (8, 6),
        ] {
            let center = point(file, rank);
            let gap = size * 0.12;
            let len = size * 0.18;
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                if (file == 0 && sx < 0.0) || (file == 8 && sx > 0.0) {
                    continue;
                }
                let corner = center + Vec2::new(sx * gap, sy * gap);
                painter.line_segment(
                    [corner, corner + Vec2::new(sx * len, 0.0)],
                    Stroke::new(1.0_f32, palette.board_line),
                );
                painter.line_segment(
                    [corner, corner + Vec2::new(0.0, sy * len)],
                    Stroke::new(1.0_f32, palette.board_line),
                );
            }
        }
        // 河界文字
        let river_color = palette.board_gold.gamma_multiply(0.9);
        painter.text(
            // 河界位于第 4、5 横线之间：两处文字都必须放进河带中央，
            // 不能贴到河带外侧的兵线/卒线上。
            point(2, 4) - Vec2::new(0.0, size * 0.5),
            Align2::CENTER_CENTER,
            "楚 河",
            FontId::new((size * 0.38).max(13.0), FontFamily::Proportional),
            river_color,
        );
        painter.text(
            point(6, 5) + Vec2::new(0.0, size * 0.5),
            Align2::CENTER_CENTER,
            "汉 界",
            FontId::new((size * 0.38).max(13.0), FontFamily::Proportional),
            river_color,
        );
        // 中国象棋式纵线编号：以红方视角从右往左为一至九。
        // 上沿用中文数字（九…一），下沿用阿拉伯数字（9…1）；
        // 不再使用国际象棋式的 a–i 文件字母和左侧 0–9 等级线数字。
        let coord_color = palette.board_line.gamma_multiply(0.88);
        let coord_font = FontId::new((size * 0.25).max(9.5), FontFamily::Proportional);
        let chinese_files = ["九", "八", "七", "六", "五", "四", "三", "二", "一"];
        let arabic_files = ["9", "8", "7", "6", "5", "4", "3", "2", "1"];
        for file in 0..9usize {
            painter.text(
                point(file as i8, 9) - Vec2::new(0.0, size * 0.58),
                Align2::CENTER_CENTER,
                chinese_files[file],
                coord_font.clone(),
                coord_color,
            );
            painter.text(
                point(file as i8, 0) + Vec2::new(0.0, size * 0.62),
                Align2::CENTER_CENTER,
                arabic_files[file],
                coord_font.clone(),
                coord_color,
            );
        }
        // 上一步起点/终点高亮
        if let Some((from, to)) = last_move {
            let highlight = Color32::from_rgba_unmultiplied(
                palette.board_highlight.r(),
                palette.board_highlight.g(),
                palette.board_highlight.b(),
                72,
            );
            let ring = Color32::from_rgba_unmultiplied(
                palette.board_highlight.r(),
                palette.board_highlight.g(),
                palette.board_highlight.b(),
                185,
            );
            // 起点：小圆点；目标（落点）：画在棋子外缘之外的外圈，落子后仍清楚可见。
            let start = point(file_of(from), rank_of(from));
            painter.circle_stroke(start, size * 0.20, Stroke::new(1.4_f32, highlight));
            let target = point(file_of(to), rank_of(to));
            painter.circle_filled(target, size * 0.455, highlight);
            painter.circle_stroke(target, size * 0.475, Stroke::new(1.8_f32, ring));
        }
        // 选中棋子与合法目标
        if let Some(from) = selected {
            let center = point(file_of(from), rank_of(from));
            painter.circle_stroke(
                center,
                size * 0.46,
                Stroke::new(2.8_f32, palette.board_highlight),
            );
        }
        for &target in legal_targets {
            let center = point(file_of(target), rank_of(target));
            if position.piece_at(target).is_some() {
                painter.circle_stroke(
                    center,
                    size * 0.43,
                    Stroke::new(2.6_f32, palette.board_highlight),
                );
            } else {
                painter.circle_filled(center, size * 0.12, palette.board_highlight);
            }
        }
        // 棋子（落子动画期间暂不画目标交点上的新棋子，改由下方滑行中的棋子代替）
        let animation = move_animation.filter(|animation| !animation.finished());
        for sq in 0..90u8 {
            if animation.is_some_and(|animation| animation.to == sq) {
                continue;
            }
            let Some(piece) = position.piece_at(sq) else {
                continue;
            };
            let center = point(file_of(sq), rank_of(sq));
            paint_xiangqi_piece(&painter, center, size, piece, &palette, 1.0);
        }
        if let Some(animation) = animation {
            if position.piece_at(animation.to).is_some() {
                let t = animation.progress();
                // 缓出曲线：快速离手、减速落定；终点精确等于目标交点中心。
                let ease = 1.0 - (1.0 - t).powi(3);
                let start = point(file_of(animation.from), rank_of(animation.from));
                let end = point(file_of(animation.to), rank_of(animation.to));
                let lift = (std::f32::consts::PI * t).sin() * size * 0.085;
                let center = start + (end - start) * ease - Vec2::new(0.0, lift);
                let scale = 1.08 - 0.08 * ease;
                paint_xiangqi_piece(&painter, center, size, animation.piece, &palette, scale);
                // 落点处一个淡出的定位环，强调棋子最终落在哪个交点。
                let pulse = 1.0 + (1.0 - ease) * 0.22;
                painter.circle_stroke(
                    end,
                    size * 0.475 * pulse,
                    Stroke::new(
                        1.6_f32,
                        Color32::from_rgba_unmultiplied(
                            palette.board_highlight.r(),
                            palette.board_highlight.g(),
                            palette.board_highlight.b(),
                            (190.0 * (1.0 - t * 0.75)) as u8,
                        ),
                    ),
                );
            }
        }
        // 当前行棋方被将军：给将/帅加醒目光环（仅对合法局面）
        if let Some(valid) = XiangqiPosition::from_fen(&position.to_fen()).ok() {
            let side = valid.side_to_move();
            if valid.is_in_check_for(side) {
                if let Some(king_sq) = valid.find_general(side) {
                    let center = point(file_of(king_sq), rank_of(king_sq));
                    painter.circle_stroke(
                        center,
                        size * 0.48,
                        Stroke::new(3.0_f32, palette.red_soft),
                    );
                }
            }
        }
        // 双方引擎箭头：当前行棋方不透明实线；另一方的上一手/预计应着为虚线参考。
        for item in arrows {
            let color = if item.side == Color::Red {
                palette.red_soft
            } else {
                palette.jade
            };
            paint_thinking_arrow(
                &painter,
                point(file_of(item.arrow.from), rank_of(item.arrow.from)),
                point(file_of(item.arrow.to), rank_of(item.arrow.to)),
                size,
                color,
                palette.dark,
                if item.secondary { 145 } else { 230 },
                item.secondary,
            );
        }
        let square_at = |position: egui::Pos2| -> Option<u8> {
            let file = ((position.x - origin.x) / size).round() as i32;
            let rank = 9 - ((position.y - origin.y) / size).round() as i32;
            if !(0..=8).contains(&file) || !(0..=9).contains(&rank) {
                return None;
            }
            let target = point(file as i8, rank as i8);
            (target.distance(position) <= size * 0.52).then(|| square(file as i8, rank as i8))
        };
        let clicked = (allow_input && response.clicked())
            .then(|| response.interact_pointer_pos().and_then(square_at))
            .flatten();
        let secondary = (allow_input && response.secondary_clicked())
            .then(|| response.interact_pointer_pos().and_then(square_at))
            .flatten();
        (clicked, secondary)
    }

    // ───────────────────────── 棋谱导入、局面库与云库 ─────────────────────────

    fn import_paths(&mut self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        self.import_errors.clear();
        let mut imported = Vec::new();
        let mut file_count = 0usize;
        for path in paths {
            match import::import_file(path) {
                Ok(items) => {
                    file_count += 1;
                    imported.extend(items);
                }
                Err(error) => self
                    .import_errors
                    .push(format!("{}：{error}", path.display())),
            }
        }
        let positions = imported.len();
        self.imported_positions.extend(imported);
        if positions > 0 {
            let mut message = format!(
                "已从 {file_count} 个文件导入 {positions} 个局面/棋谱。点击列表中的“初始/终局”可载入棋盘。"
            );
            if !self.import_errors.is_empty() {
                message.push_str(&format!(" {} 个文件失败。", self.import_errors.len()));
            }
            self.set_notice(message, false);
        } else {
            let first = self
                .import_errors
                .first()
                .cloned()
                .unwrap_or_else(|| "没有导入任何内容".into());
            self.set_notice(format!("导入失败：{first}"), true);
        }
    }

    fn import_dialog(&mut self, multiple: bool) {
        let files = if multiple {
            super::platform::pick_record_files()
        } else {
            super::platform::pick_record_file().map(|path| vec![path])
        };
        if let Some(paths) = files {
            self.import_paths(&paths);
        }
    }

    fn load_imported_position(&mut self, index: usize, use_final: bool) {
        let Some(position) = self.imported_positions.get(index) else {
            return;
        };
        let fen = if use_final {
            position.final_fen.clone()
        } else {
            position.start_fen.clone()
        };
        let label = position.display_name();
        let suffix = if use_final { "终局" } else { "初始局面" };
        self.load_board_position(&fen, format!("来自棋谱 {label} 的{suffix}"));
    }

    fn start_cloud_query(&mut self, include_imports: bool) {
        if self.cloud_running {
            return;
        }
        let mut items: Vec<(String, String)> = Vec::new();
        if include_imports {
            for position in &self.imported_positions {
                let fen = position.final_fen.clone();
                if !items.iter().any(|(_, existing)| existing == &fen) {
                    items.push((position.display_name(), fen));
                }
            }
            if items.is_empty() {
                self.set_notice("请先导入至少一个棋谱/局面（FEN/TXT/PGN/JSON）。", true);
                return;
            }
        } else {
            let Some(valid) = self.board_valid() else {
                self.set_notice("当前棋盘局面不合法，无法查询云库。", true);
                return;
            };
            items.push(("当前棋盘".into(), valid.to_fen()));
        }
        let requested = items.len();
        items.truncate(cloud::MAX_CLOUD_BATCH);
        self.cloud_query_id = self.cloud_query_id.wrapping_add(1);
        let query_id = self.cloud_query_id;
        self.cloud_running = true;
        self.cloud_results.clear();
        self.cloud_status = format!(
            "正在查询中国象棋云库：{} 个局面{}…",
            items.len(),
            if requested > items.len() {
                format!("（本批取前 {} 个）", cloud::MAX_CLOUD_BATCH)
            } else {
                String::new()
            }
        );
        let tx = self.worker_tx.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let results = cloud::query_positions(&items);
            let _ = tx.send(WorkerMsg::CloudFinished { query_id, results });
            ctx.request_repaint();
        });
    }

    fn load_cloud_result(&mut self, index: usize) {
        let Some(result) = self.cloud_results.get(index).cloned() else {
            return;
        };
        self.load_board_position(&result.fen, format!("来自云库结果：{}", result.source));
    }

    /// 在后台线程请求 GitHub Releases 的最新正式版；结果通过 `WorkerMsg::UpdateFinished` 回到 UI。
    fn start_update_check(&mut self) {
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        self.update_result = None;
        let tx = self.worker_tx.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let result = crate::update::check_for_update();
            let _ = tx.send(WorkerMsg::UpdateFinished { result });
            ctx.request_repaint();
        });
    }

    /// 用系统默认浏览器打开链接（发布页面 / 下载地址）。
    fn open_external_url(&mut self, url: &str) {
        match super::platform::open_url(url) {
            Ok(()) => self.set_notice(
                i18n::pick(
                    format!("已在浏览器中打开 {url}"),
                    format!("Opened {url} in your browser"),
                ),
                false,
            ),
            Err(error) => self.set_notice(
                i18n::pick(
                    format!("无法打开浏览器：{error}。链接：{url}"),
                    format!("Could not open a browser: {error}. Link: {url}"),
                ),
                true,
            ),
        }
    }

    /// 用系统默认程序打开一个已存在的本地文件（日志/崩溃诊断）。
    fn open_file_path(&mut self, path: &Path) {
        if !path.is_file() {
            self.set_notice(
                i18n::pick(
                    format!("文件不存在：{}", path.display()),
                    format!("File not found: {}", path.display()),
                ),
                true,
            );
            return;
        }
        let mut command = if cfg!(target_os = "windows") {
            let mut command = Command::new("cmd");
            command.args(["/C", "start", ""]);
            command
        } else if cfg!(target_os = "macos") {
            Command::new("open")
        } else {
            Command::new("xdg-open")
        };
        command.arg(path);
        hide_console(&mut command);
        match command.spawn() {
            Ok(_) => self.set_notice(
                i18n::pick(
                    format!("已打开 {}", path.display()),
                    format!("Opened {}", path.display()),
                ),
                false,
            ),
            Err(error) => self.set_notice(
                i18n::pick(
                    format!("无法打开文件：{error}"),
                    format!("Could not open the file: {error}"),
                ),
                true,
            ),
        }
    }

    /// 用系统文件管理器打开目录（不存在时先创建）。
    fn open_directory(&mut self, path: &Path) {
        if let Err(error) = fs::create_dir_all(path) {
            self.set_notice(
                i18n::pick(
                    format!("无法创建目录 {}：{error}", path.display()),
                    format!("Could not create {}: {error}", path.display()),
                ),
                true,
            );
            return;
        }
        let mut command = if cfg!(target_os = "windows") {
            let mut command = Command::new("explorer");
            command.arg(path);
            command
        } else if cfg!(target_os = "macos") {
            let mut command = Command::new("open");
            command.arg(path);
            command
        } else {
            let mut command = Command::new("xdg-open");
            command.arg(path);
            command
        };
        hide_console(&mut command);
        if let Err(error) = command.spawn() {
            self.set_notice(
                i18n::pick(
                    format!("无法打开目录：{error}"),
                    format!("Could not open the folder: {error}"),
                ),
                true,
            );
        }
    }

    fn empty_engines(&self, ui: &mut Ui) {
        egui::Frame::new()
            .fill(theme::p().panel_alt)
            .stroke(Stroke::new(1.0_f32, theme::p().border))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::same(18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("♞").size(30.0).color(theme::p().jade_dim));
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(i18n::t("尚无参赛引擎", "No engines yet"))
                            .size(14.0)
                            .color(theme::p().text_soft),
                    );
                    ui.label(
                        RichText::new(
                            i18n::t(
                                "本软件不内置引擎\n点下方“添加引擎”选择自备 UCI 中国象棋引擎",
                                "No engines are bundled\nUse “Add engine” below to choose your own UCI Chinese-chess engine",
                            ),
                        )
                        .size(11.5)
                        .color(theme::p().muted),
                    );
                });
            });
    }

    fn sidebar_heading(ui: &mut Ui, title: &str, hint: &str) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(title)
                    .size(13.0)
                    .strong()
                    .color(theme::p().text),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(hint).size(11.0).color(theme::p().muted));
            });
        });
    }

    fn section_collapsed(&self, id: &str) -> bool {
        self.collapsed_sections.contains(id)
    }

    fn toggle_section(&mut self, id: &str) {
        if !self.collapsed_sections.remove(id) {
            self.collapsed_sections.insert(id.to_string());
        }
    }

    fn engine_card(&mut self, ui: &mut Ui, index: usize) {
        let locked = self.is_locked();
        let Some(engine) = self.config.engines.get(index) else {
            return;
        };
        let id = engine.id.clone();
        let name = engine.name.clone();
        let path = engine.path.clone();
        let threads = engine.threads;
        let hash_mb = engine.hash_mb;
        let selected = self.config.selected.iter().any(|item| item == &id);
        let probe_running = matches!(self.probe_status.get(&id), Some(ProbeStatus::Running));
        let probe_error = match self.probe_status.get(&id) {
            Some(ProbeStatus::Error(error)) => Some(error.clone()),
            _ => None,
        };
        let option_count = engine.known_options.len();
        let actual_name = engine.engine_name.clone();
        let mut checked = selected;
        let mut remove = false;
        let mut probe = false;
        let mut rename = false;
        let renaming = self
            .rename_engine
            .as_ref()
            .is_some_and(|(renaming_id, _)| renaming_id == &id);
        let mut rename_draft = if renaming {
            self.rename_engine
                .as_ref()
                .map(|(_, draft)| draft.clone())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let mut rename_commit = false;
        let mut rename_cancel = false;
        let border = if selected {
            theme::p().jade_dim
        } else {
            theme::p().border
        };
        egui::Frame::new()
            .fill(if selected {
                theme::p().card_selected
            } else {
                theme::p().panel
            })
            .stroke(Stroke::new(1.0_f32, border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(9, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!locked, egui::Checkbox::without_text(&mut checked))
                        .on_hover_text("勾选参加循环对战的引擎")
                        .changed()
                    {
                        // 在下方统一提交，避免借用 engine 时修改 selected。
                    }
                    ui.vertical(|ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&name)
                                    .size(13.5)
                                    .strong()
                                    .color(theme::p().text),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&name);
                        ui.add_space(-2.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Threads {threads}  ·  Hash {hash_mb} MB"))
                                    .size(9.8)
                                    .color(theme::p().muted),
                            );
                            if option_count > 0 {
                                ui.label(
                                    RichText::new(i18n::pick(
                                        format!("· {option_count} 项"),
                                        format!("· {option_count} options"),
                                    ))
                                    .size(9.8)
                                    .color(theme::p().faint),
                                );
                            }
                            let file = truncate_chars(&file_label(&path), 22);
                            ui.label(
                                RichText::new(format!("· {file}"))
                                    .font(FontId::monospace(9.8))
                                    .color(theme::p().faint),
                            )
                            .on_hover_text(if actual_name.is_empty() {
                                path.clone()
                            } else {
                                format!("{path}\n引擎自报：{actual_name}")
                            });
                        });
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                !locked,
                                egui::Button::new(
                                    RichText::new(i18n::t("移除", "Remove"))
                                        .size(11.0)
                                        .color(theme::p().muted),
                                )
                                .frame(false),
                            )
                            .on_hover_text("从这个配置中移除引擎")
                            .clicked()
                        {
                            remove = true;
                        }
                        if ui
                            .add_enabled(
                                !locked && !renaming,
                                egui::Button::new(
                                    RichText::new(i18n::t("改名", "Rename"))
                                        .size(11.0)
                                        .color(theme::p().text_soft),
                                )
                                .frame(false),
                            )
                            .on_hover_text(i18n::t(
                                "修改引擎的显示名称；自定义名称不会被探测结果覆盖",
                                "Change the display name; probing will not overwrite a custom name",
                            ))
                            .clicked()
                        {
                            rename = true;
                        }
                        if probe_running {
                            ui.add(egui::Spinner::new().size(12.0));
                        } else if ui
                            .add_enabled(
                                !locked,
                                egui::Button::new(
                                    RichText::new(i18n::t("探测", "Probe"))
                                        .size(11.0)
                                        .color(theme::p().jade),
                                )
                                .frame(false),
                            )
                            .on_hover_text("调用 enginepk probe 重新读取 id 与 UCI 选项")
                            .clicked()
                        {
                            probe = true;
                        }
                    });
                });
                if let Some(error) = &probe_error {
                    ui.add_space(2.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("探测失败：{error}"))
                                .size(11.0)
                                .color(theme::p().red_soft),
                        )
                        .wrap(),
                    );
                }
                if renaming {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        // 固定宽度：不要用 available_width 推导，否则文本编辑框的期望宽度
                        // 会随可伸缩侧栏一起增长，形成“侧栏越撑越宽”的正反馈。
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut rename_draft)
                                .hint_text(i18n::t("引擎显示名称", "Engine display name"))
                                .desired_width(150.0),
                        );
                        if response.lost_focus()
                            && ui.input(|input| input.key_pressed(egui::Key::Enter))
                        {
                            rename_commit = true;
                        }
                        let can_save =
                            !rename_draft.trim().is_empty() && rename_draft.trim() != name;
                        if ui
                            .add_enabled(can_save, secondary_button(i18n::t("保存", "Save"), 56.0))
                            .clicked()
                        {
                            rename_commit = true;
                        }
                        if ui
                            .add(secondary_button(i18n::t("取消", "Cancel"), 56.0))
                            .clicked()
                        {
                            rename_cancel = true;
                        }
                    });
                }
                if selected {
                    ui.add_space(5.0);
                    ui.separator();
                    ui.add_space(2.0);
                    // 参数不再是独立卡片或独立模块：直接展开在所选引擎卡片内部。
                    self.engine_settings(ui, index);
                }
            });
        if rename {
            self.rename_engine = Some((id.clone(), name.clone()));
        } else if renaming {
            if rename_commit {
                let trimmed = rename_draft.trim();
                if trimmed.is_empty() {
                    self.set_notice("显示名称不能为空。", true);
                } else if let Some(engine) = self.config.engines.get_mut(index) {
                    engine.name = trimmed.to_string();
                    self.auto_name_ids.remove(&id);
                    self.dirty = true;
                    self.rename_engine = None;
                    self.set_notice(format!("已将引擎显示名称改为「{trimmed}」。"), false);
                }
            } else if rename_cancel {
                self.rename_engine = None;
            } else {
                self.rename_engine = Some((id.clone(), rename_draft));
            }
        }
        if checked != selected {
            self.toggle_selection(&id);
        }
        if remove {
            self.remove_engine(index);
        } else if probe {
            self.start_probe(&id);
        }
    }

    fn engine_settings(&mut self, ui: &mut Ui, index: usize) {
        let locked = self.is_locked();
        let Some(engine_snapshot) = self.config.engines.get(index).cloned() else {
            return;
        };
        let id = engine_snapshot.id.clone();
        let probe_running = matches!(self.probe_status.get(&id), Some(ProbeStatus::Running));
        let mut threads = engine_snapshot.threads;
        let mut hash_mb = engine_snapshot.hash_mb;
        let mut changed = false;
        let mut reprobe = false;
        let custom_options: Vec<EngineOption> = engine_snapshot
            .known_options
            .iter()
            .filter(|option| !option.is_builtin())
            .cloned()
            .collect();
        let threads_min = engine_snapshot
            .option_named("Threads")
            .and_then(|o| o.min)
            .unwrap_or(1)
            .clamp(1, u32::MAX as u64) as u32;
        let threads_max = engine_snapshot
            .option_named("Threads")
            .and_then(|o| o.max)
            .unwrap_or(256)
            .clamp(threads_min as u64, 4096) as u32;
        let hash_min = engine_snapshot
            .option_named("Hash")
            .and_then(|o| o.min)
            .unwrap_or(1)
            .max(1);
        let hash_max = engine_snapshot
            .option_named("Hash")
            .and_then(|o| o.max)
            .unwrap_or(1_048_576)
            .max(hash_min);
        let option_error = None::<String>;
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(0, 2))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(i18n::t("引擎参数", "Engine parameters"))
                        .size(11.0)
                        .strong()
                        .color(theme::p().muted),
                );
                ui.add_enabled_ui(!locked, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(i18n::t("线程数", "Threads"))
                                .size(12.0)
                                .color(theme::p().muted),
                        );
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut threads)
                                    .range(threads_min..=threads_max)
                                    .speed(1.0),
                            )
                            .on_hover_text(i18n::t(
                                "UCI 选项 Threads：搜索线程数；请结合 CPU 核心数设置",
                                "UCI Threads: number of search threads; match it to your CPU cores",
                            ))
                            .changed();
                        ui.add_space(8.0);
                        ui.label(RichText::new("Hash").size(12.0).color(theme::p().muted));
                        changed |= ui
                            .add(
                                egui::DragValue::new(&mut hash_mb)
                                    .range(hash_min..=hash_max)
                                    .speed(8.0)
                                    .suffix(" MB"),
                            )
                            .on_hover_text(i18n::t(
                                "UCI 选项 Hash：置换表大小",
                                "UCI Hash: transposition table size",
                            ))
                            .changed();
                    });
                    if custom_options.is_empty() {
                        if probe_running {
                            ui.horizontal(|ui| {
                                ui.add(egui::Spinner::new().size(12.0));
                                ui.label(
                                    RichText::new(i18n::t(
                                        "正在探测引擎自带选项…",
                                        "Probing engine options…",
                                    ))
                                        .size(11.5)
                                        .color(theme::p().muted),
                                );
                            });
                        } else {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(i18n::t(
                                        "此引擎没有额外的自带选项，或尚未探测。",
                                        "This engine has no extra options, or it has not been probed yet.",
                                    ))
                                        .size(11.5)
                                        .color(theme::p().muted),
                                );
                                if engine_snapshot.known_options.is_empty()
                                    && ui
                                        .small_button(i18n::t("探测选项", "Probe options"))
                                        .clicked()
                                {
                                    reprobe = true;
                                }
                            });
                        }
                    } else {
                        egui::CollapsingHeader::new(
                            RichText::new(i18n::pick(
                                format!("引擎自带选项  ·  {} 项", custom_options.len()),
                                format!("Engine options  ·  {}", custom_options.len()),
                            ))
                                .size(12.0)
                                .color(theme::p().text_soft),
                        )
                        .id_salt(("engine_options", &id))
                        .default_open(false)
                        .show(ui, |ui| {
                            for option in &custom_options {
                                if let Some(engine) = self.config.engines.get_mut(index) {
                                    changed |= render_custom_option(ui, engine, option, locked);
                                }
                            }
                        });
                    }
                });
            });
        if let Some(engine) = self.config.engines.get_mut(index) {
            if engine.threads != threads || engine.hash_mb != hash_mb {
                engine.threads = threads;
                engine.hash_mb = hash_mb;
                changed = true;
            }
        }
        if changed {
            self.dirty = true;
        }
        if reprobe {
            self.start_probe(&id);
        }
        let _ = option_error;
    }

    fn thought_panel(&self, ui: &mut Ui, side: Color, width: f32, height: f32) {
        let thought = &self.thoughts[side.index()];
        let engine = match side {
            Color::Red => self.current_red.as_ref(),
            Color::Black => self.current_black.as_ref(),
        };
        let name = engine
            .map(|e| e.name.as_str())
            .unwrap_or(if side == Color::Red {
                i18n::t("红方引擎", "Red engine")
            } else {
                i18n::t("黑方引擎", "Black engine")
            });
        let accent = if side == Color::Red {
            theme::p().red_soft
        } else {
            theme::p().jade
        };
        let badge_bg = if side == Color::Red {
            theme::p().red_dim
        } else {
            theme::p().jade_dark
        };
        egui::Frame::new()
            .fill(theme::p().panel)
            .stroke(Stroke::new(1.0_f32, theme::p().border))
            .corner_radius(8.0)
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                let _ = width;
                ui.set_width(ui.available_width());
                ui.set_min_height((height - 34.0).max(172.0));
                ui.horizontal(|ui| {
                    egui::Frame::new()
                        .fill(badge_bg)
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(if side == Color::Red {
                                    i18n::t("红", "R")
                                } else {
                                    i18n::t("黑", "B")
                                })
                                .size(13.0)
                                .strong()
                                .color(accent),
                            );
                        });
                    ui.add(
                        egui::Label::new(
                            RichText::new(name)
                                .size(16.0)
                                .strong()
                                .color(theme::p().text),
                        )
                        .truncate(),
                    )
                    .on_hover_text(name);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // NPS 独立框：归属右侧的红/黑方思考模块，k/M 紧凑显示；
                        // 悬停显示该方主变终点局面的迷你棋盘。
                        let nps_box = egui::Frame::new()
                            .fill(theme::p().panel_alt)
                            .stroke(Stroke::new(1.0_f32, theme::p().border))
                            .corner_radius(4.0)
                            .inner_margin(egui::Margin::symmetric(7, 3))
                            .show(ui, |ui| {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(70.0, 20.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        ui.label(
                                            RichText::new("NPS")
                                                .size(9.5)
                                                .strong()
                                                .color(theme::p().muted),
                                        );
                                        ui.label(
                                            RichText::new(
                                                thought
                                                    .last_nps
                                                    .map(compact_nps)
                                                    .unwrap_or_else(|| "—".into()),
                                            )
                                            .size(12.5)
                                            .strong()
                                            .color(theme::p().text),
                                        );
                                    },
                                );
                            });
                        if let Some(fen) = thought.last_predicted_fen.as_deref() {
                            let title = if side == Color::Red {
                                i18n::t(
                                    "红方推测局面（主变终点）",
                                    "Red predicted position (end of PV)",
                                )
                            } else {
                                i18n::t(
                                    "黑方推测局面（主变终点）",
                                    "Black predicted position (end of PV)",
                                )
                            };
                            nps_box.response.on_hover_ui(|ui| {
                                Self::hover_position_preview(ui, title, fen);
                            }).on_hover_cursor(egui::CursorIcon::PointingHand);
                        } else {
                            nps_box.response.on_hover_text(i18n::t(
                                "引擎输出 info 后显示实时 NPS；悬停可查看当前主变推测的终点局面。",
                                "Real-time NPS appears after the engine emits info; hover for the predicted end-of-PV position.",
                            ));
                        }
                        ui.add_space(6.0);
                        let (label, fg, bg) = match thought.mode {
                            EngineMode::Idle => (
                                i18n::t("等待", "Waiting"),
                                theme::p().muted,
                                theme::p().panel_alt,
                            ),
                            EngineMode::Searching => (
                                i18n::t("前台思考中", "Searching"),
                                theme::p().jade,
                                theme::p().jade_dark,
                            ),
                            EngineMode::Pondering => (
                                i18n::t("后台思考中", "Pondering"),
                                theme::p().amber,
                                theme::p().amber_dim,
                            ),
                        };
                        egui::Frame::new()
                            .fill(bg)
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.label(RichText::new(label).size(10.5).color(fg));
                            });
                    });
                });
                ui.add_space(1.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(i18n::pick(
                            format!("余时 {}", format_clock(self.clock_display(side))),
                            format!("Time {}", format_clock(self.clock_display(side))),
                        ))
                        .size(11.5)
                        .monospace()
                        .color(theme::p().text_soft),
                    );
                    if let Some(depth) = thought.last_depth {
                        ui.label(
                            RichText::new(i18n::pick(
                                format!("·  深度 {depth}"),
                                format!("·  depth {depth}"),
                            ))
                            .size(11.0)
                            .color(theme::p().muted),
                        );
                    }
                    if let Some(score) = &thought.last_score {
                        ui.label(
                            RichText::new(format!("·  {score}"))
                                .size(11.0)
                                .monospace()
                                .color(theme::p().muted),
                        );
                    }
                });
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(2.0);
                if thought.lines.is_empty() {
                    ui.vertical_centered(|ui| {
                        let spare = (height - 205.0).max(18.0);
                        ui.add_space(spare);
                        ui.label(RichText::new("···").size(26.0).color(theme::p().faint));
                        ui.label(
                            RichText::new(if self.running.is_some() {
                                i18n::t("等待引擎输出思考信息", "Waiting for engine output")
                            } else {
                                i18n::t(
                                    "开始对战后，这里显示引擎推测的主变着法；NPS 显示在左侧引擎卡片中",
                                    "Start a match to see the engine's main-line moves here; NPS appears in the engine card on the left",
                                )
                            })
                            .size(11.5)
                            .color(theme::p().muted),
                        );
                    });
                } else {
                    // 思考流虚拟化：只绘制滚动区域内的行；最新行始终带高亮背景。
                    let latest = thought.lines.last();
                    ScrollArea::vertical()
                        .id_salt(("thought_scroll", side.index()))
                        .stick_to_bottom(true)
                        .auto_shrink([false, false])
                        .max_height((height - 104.0).max(104.0))
                        .show_rows(
                            ui,
                            22.0,
                            thought.lines.len().saturating_sub(1),
                            |ui, range| {
                                ui.set_width(ui.available_width());
                                for i in range {
                                    let line = &thought.lines[i];
                                    let color = if line.pondering {
                                        theme::p().thought_pondering
                                    } else {
                                        theme::p().thought_other
                                    };
                                    let response = ui.add(
                                        egui::Label::new(
                                            RichText::new(&line.text)
                                                .font(FontId::monospace(10.8))
                                                .color(color),
                                        )
                                        .wrap(),
                                    );
                                    if let Some(fen) = line.predicted_fen.as_deref() {
                                        let title = i18n::t(
                                            "推测局面（主变终点）",
                                            "Predicted position (end of PV)",
                                        );
                                        response.on_hover_ui(|ui| {
                                            Self::hover_position_preview(ui, title, fen);
                                        }).on_hover_cursor(egui::CursorIcon::PointingHand);
                                    }
                                }
                            },
                        );
                    // 最新一行固定在虚拟列表之后，作为高亮焦点。
                    if let Some(line) = latest {
                        let color = if line.pondering {
                            theme::p().amber
                        } else {
                            theme::p().text
                        };
                        egui::Frame::new()
                            .fill(theme::p().panel_alt)
                            .corner_radius(5.0)
                            .inner_margin(egui::Margin::symmetric(5, 3))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let response = ui.add(
                                    egui::Label::new(
                                        RichText::new(&line.text)
                                            .font(FontId::monospace(10.8))
                                            .color(color),
                                    )
                                    .wrap(),
                                );
                                if let Some(fen) = line.predicted_fen.as_deref() {
                                    let title = i18n::t(
                                        "推测局面（主变终点）",
                                        "Predicted position (end of PV)",
                                    );
                                    response.on_hover_ui(|ui| {
                                        Self::hover_position_preview(ui, title, fen);
                                    }).on_hover_cursor(egui::CursorIcon::PointingHand);
                                }
                            });
                    }
                }
            });
    }

    fn history_card(&mut self, ui: &mut Ui) {
        let p = theme::p();
        let mut preview_request: Option<PathBuf> = None;
        let mut toggle_scoreboard = false;
        let mut toggle_moves = false;
        let mut toggle_completed = false;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(i18n::t("对局记录", "Match history"))
                        .size(15.0)
                        .strong()
                        .color(p.text),
                );
                if !self.records.is_empty() {
                    ui.label(
                        RichText::new(i18n::pick(
                            format!("已导出 {} 份棋谱", self.records.len()),
                            format!("{} record files exported", self.records.len()),
                        ))
                        .size(11.0)
                        .color(p.jade),
                    );
                }
            });
            if !self.scoreboard.is_empty() {
                ui.add_space(2.0);
                let scoreboard_collapsed = self.section_collapsed("history.scoreboard");
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(i18n::pick(
                            format!("积分榜 · {} 个引擎", self.scoreboard.len()),
                            format!("Standings · {} engines", self.scoreboard.len()),
                        ))
                        .size(12.5)
                        .strong()
                        .color(p.text_soft),
                    );
                    if collapse_toggle_button(ui, scoreboard_collapsed) {
                        toggle_scoreboard = true;
                    }
                });
                // 每个引擎一行（而不是并排的长条 chip）：名字过长时截断并可悬停
                // 查看全名，窄侧栏时自动变成“名字 / 战绩”两行，不再撑大最小宽度。
                for row in self.scoreboard.iter().filter(|_| !scoreboard_collapsed) {
                    egui::Frame::new()
                        .fill(p.panel_alt)
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            let inner_width = ui.available_width();
                            if inner_width < 270.0 {
                                ui.add_sized(
                                    [inner_width, 18.0],
                                    egui::Label::new(
                                        RichText::new(&row.name)
                                            .size(11.0)
                                            .color(p.text_soft),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(row.name.clone());
                                ui.label(
                                    RichText::new(format!(
                                        "{:.1} 分 · {}胜 {}和 {}负",
                                        row.points, row.wins, row.draws, row.losses
                                    ))
                                    .size(10.3)
                                    .color(p.muted),
                                );
                            } else {
                                let stats_width = 150.0;
                                let name_width = (inner_width - stats_width).max(40.0);
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        [name_width, 18.0],
                                        egui::Label::new(
                                            RichText::new(&row.name)
                                                .size(11.0)
                                                .color(p.text_soft),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(row.name.clone());
                                    ui.label(
                                        RichText::new(format!("{:.1} 分", row.points))
                                            .size(11.0)
                                            .monospace()
                                            .color(p.text_soft),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{}胜 {}和 {}负",
                                            row.wins, row.draws, row.losses
                                        ))
                                        .size(10.5)
                                        .color(p.muted),
                                    );
                                });
                            }
                        });
                    ui.add_space(3.0);
                }
            }
            ui.add_space(4.0);
            // ── 着法记录：完整保留、不截断；可滚动并默认跟到最新一着，向上滑可回看更早着法 ──
            let moves_label = i18n::pick(
                format!("着法记录 · {} 步", self.last_moves.len()),
                format!("Moves · {} plies", self.last_moves.len()),
            );
            let moves_collapsed = self.section_collapsed("history.moves");
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(moves_label)
                        .size(12.5)
                        .strong()
                        .color(p.text_soft),
                );
                if collapse_toggle_button(ui, moves_collapsed) {
                    toggle_moves = true;
                }
                if !moves_collapsed && !self.last_moves.is_empty() {
                    ui.label(
                        RichText::new(i18n::t(
                            "完整着法 · 列表已加高，向上滚动可回看",
                            "All plies · taller list, scroll up for earlier moves",
                        ))
                        .size(10.5)
                        .color(p.faint),
                    );
                }
            });
            if moves_collapsed {
                ui.label(
                    RichText::new(i18n::pick(
                        format!("着法记录已收起（{} 步）", self.last_moves.len()),
                        format!("Move list collapsed ({} plies)", self.last_moves.len()),
                    ))
                    .size(10.8)
                    .color(p.faint),
                );
            } else if self.last_moves.is_empty() {
                ui.label(
                    RichText::new(i18n::t("尚无着法。", "No moves yet."))
                        .size(11.0)
                        .color(p.faint),
                );
            } else {
                ScrollArea::vertical()
                    .id_salt("move_history_scroll")
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .max_height(360.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::Grid::new("move_history_grid")
                            .num_columns(3)
                            .spacing([12.0, 5.0])
                            .show(ui, |ui| {
                                let moves = &self.last_moves;
                                let mut index = 0usize;
                                while index < moves.len() {
                                    let chip = &moves[index];
                                    let number = (chip.ply + 1) / 2;
                                    ui.label(
                                        RichText::new(format!("{number}."))
                                            .size(12.0)
                                            .monospace()
                                            .color(p.faint),
                                    );
                                    if chip.side == Color::Red {
                                        let response = ui.label(
                                            RichText::new(&chip.notation).size(13.2).color(
                                                if chip.check { p.amber } else { p.text_soft },
                                            ),
                                        );
                                        if let Some(fen) = chip.fen_after.as_deref() {
                                            let title = i18n::pick(
                                                format!("第 {} 步 · {} 之后的局面", chip.ply, chip.notation),
                                                format!("Ply {} · after {}", chip.ply, chip.notation),
                                            );
                                            response.on_hover_ui(|ui| {
                                                Self::hover_position_preview(ui, &title, fen);
                                            }).on_hover_cursor(egui::CursorIcon::PointingHand);
                                        }
                                        index += 1;
                                        if index < moves.len() && moves[index].side == Color::Black {
                                            let reply = &moves[index];
                                            let response = ui.label(
                                                RichText::new(&reply.notation).size(13.2).color(
                                                    if reply.check { p.amber } else { p.text_soft },
                                                ),
                                            );
                                            if let Some(fen) = reply.fen_after.as_deref() {
                                                let title = i18n::pick(
                                                    format!(
                                                        "第 {} 步 · {} 之后的局面",
                                                        reply.ply, reply.notation
                                                    ),
                                                    format!(
                                                        "Ply {} · after {}",
                                                        reply.ply, reply.notation
                                                    ),
                                                );
                                                response.on_hover_ui(|ui| {
                                                    Self::hover_position_preview(ui, &title, fen);
                                                }).on_hover_cursor(egui::CursorIcon::PointingHand);
                                            }
                                            index += 1;
                                        } else {
                                            ui.label("");
                                        }
                                    } else {
                                        // 自定义起始局面可能由黑方先走。
                                        ui.label(RichText::new("…").size(11.0).color(p.faint));
                                        let response = ui.label(
                                            RichText::new(&chip.notation).size(13.2).color(
                                                if chip.check { p.amber } else { p.text_soft },
                                            ),
                                        );
                                        if let Some(fen) = chip.fen_after.as_deref() {
                                            let title = i18n::pick(
                                                format!("第 {} 步 · {} 之后的局面", chip.ply, chip.notation),
                                                format!("Ply {} · after {}", chip.ply, chip.notation),
                                            );
                                            response.on_hover_ui(|ui| {
                                                Self::hover_position_preview(ui, &title, fen);
                                            }).on_hover_cursor(egui::CursorIcon::PointingHand);
                                        }
                                        index += 1;
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            }
            ui.add_space(5.0);
            if self.history.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(i18n::t(
                            "完成的对局会列在这里；点“查看”可预览棋谱、终止原因与棋谱路径",
                            "Finished games will appear here; click “View” to preview the record, termination reason and paths",
                        ))
                        .size(11.5)
                        .color(p.muted),
                    );
                    ui.add_space(8.0);
                });
            } else {
                ui.separator();
                ui.add_space(3.0);
                let completed_collapsed = self.section_collapsed("history.completed");
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(i18n::pick(
                            format!("已完成对局 · {} 盘", self.history.len()),
                            format!("Finished games · {}", self.history.len()),
                        ))
                        .size(12.5)
                        .strong()
                        .color(p.text_soft),
                    );
                    if collapse_toggle_button(ui, completed_collapsed) {
                        toggle_completed = true;
                    }
                    if !completed_collapsed {
                        ui.label(
                            RichText::new(i18n::t(
                                "最新在前 · 随侧栏滚动；可收起",
                                "Newest first · scrolls with the sidebar; collapsible",
                            ))
                            .size(10.5)
                            .color(p.faint),
                        );
                    }
                });
                ui.add_space(3.0);
                for row in self
                    .history
                    .iter()
                    .rev()
                    .filter(|_| !completed_collapsed)
                {
                    egui::Frame::new()
                        .fill(p.panel_alt)
                        .corner_radius(4.0)
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("#{}", row.game))
                                        .size(11.5)
                                        .monospace()
                                        .color(p.muted),
                                );
                                let result_color = match row.result {
                                    GameResult::RedWin => p.red_soft,
                                    GameResult::BlackWin => p.jade,
                                    GameResult::Draw => p.muted,
                                };
                                ui.label(
                                    RichText::new(row.result.label_zh())
                                        .size(11.5)
                                        .strong()
                                        .color(result_color),
                                );
                                ui.label(
                                    RichText::new(i18n::pick(
                                        format!("· {} 步", row.plies),
                                        format!("· {} plies", row.plies),
                                    ))
                                    .size(10.8)
                                    .color(p.muted),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if row.record_paths.is_empty() {
                                        ui.label(
                                            RichText::new(i18n::t("未保存棋谱", "No record saved"))
                                                .size(10.5)
                                                .color(p.faint),
                                        );
                                    } else if ui
                                        .small_button(i18n::t("查看", "View"))
                                        .on_hover_text(i18n::pick(
                                            format!(
                                                "与下方“历史棋谱”的查看相同：在窗口内打开并预览这盘棋的棋谱（可逐步回放）\n{}",
                                                row.record_paths.join("\n")
                                            ),
                                            format!(
                                                "Same preview as Archived records below: open the in-app record preview for this game (step through moves)\n{}",
                                                row.record_paths.join("\n")
                                            ),
                                        ))
                                        .clicked()
                                    {
                                        if let Some(path) = preferred_history_record_path(
                                            &row.record_paths,
                                            &self.archive_records,
                                        )
                                        {
                                            preview_request = Some(path);
                                        }
                                    }
                                    if !row.record_paths.is_empty() {
                                        ui.label(
                                            RichText::new(i18n::pick(
                                                format!("已导出 {} 份", row.record_paths.len()),
                                                format!("{} files", row.record_paths.len()),
                                            ))
                                            .size(10.2)
                                            .color(p.jade),
                                        );
                                    }
                                });
                            });
                            ui.add_space(1.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("红：{}   黑：{}", row.red, row.black))
                                        .size(11.3)
                                        .color(p.text_soft),
                                )
                                .wrap(),
                            );
                            let mut hover = String::new();
                            if let Some(directory) = &row.record_dir {
                                hover.push_str(&format!("目录：{directory}\n"));
                            }
                            hover.push_str(&format!(
                                "终止原因：{}\n详情：{}\n{}",
                                row.reason_label,
                                row.detail,
                                row.record_paths.join("\n")
                            ));
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{} · {}", row.reason_label, row.detail))
                                        .size(10.8)
                                        .color(p.muted),
                                )
                                .truncate(),
                            )
                            .on_hover_text(hover);
                        });
                    ui.add_space(4.0);
                }
            }
        });
        if toggle_scoreboard {
            self.toggle_section("history.scoreboard");
        }
        if toggle_moves {
            self.toggle_section("history.moves");
        }
        if toggle_completed {
            self.toggle_section("history.completed");
        }
        if let Some(path) = preview_request {
            self.open_record_file(&path);
        }
    }

    fn add_engine_window(&mut self, ctx: &egui::Context) {
        if !self.add_form.open {
            return;
        }
        let mut form = self.add_form.clone();
        let mut open = form.open;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new(i18n::t("添加 UCI 引擎", "Add UCI engine"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(520.0)
            .frame(theme::card())
            .show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label(
                    RichText::new(i18n::t(
                        "选择一个支持 UCI 协议的中国象棋引擎",
                        "Choose a Chinese-chess engine that speaks UCI",
                    ))
                        .size(15.0)
                        .strong()
                        .color(theme::p().text),
                );
                ui.label(
                    RichText::new(
                        "添加后会立即调用 enginepk probe，自动列出线程数、Hash 与引擎自带的全部选项。",
                    )
                    .size(11.5)
                    .color(theme::p().muted),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(i18n::t(
                        "显示名称（可选，填写后探测不会覆盖）",
                        "Display name (optional; kept after probing)",
                    ))
                        .size(11.5)
                        .color(theme::p().muted),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut form.name)
                        .hint_text("例如：我的引擎 A")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(5.0);
                ui.label(
                    RichText::new(i18n::t("引擎可执行文件", "Engine executable"))
                        .size(11.5)
                        .color(theme::p().muted),
                );
                ui.horizontal(|ui| {
                    let field_width = (ui.available_width() - 82.0).max(120.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut form.path)
                            .hint_text(r"例如 D:\my-engines\my-uci.exe")
                            .desired_width(field_width),
                    );
                    if ui.add(secondary_button("浏览…", 76.0)).clicked() {
                        if let Some(path) = pick_engine_executable() {
                            form.path = path.to_string_lossy().into_owned();
                            if form.name.trim().is_empty() {
                                if let Some(stem) = path.file_stem() {
                                    form.name = stem.to_string_lossy().into_owned();
                                }
                            }
                            form.error = None;
                        }
                    }
                });
                ui.add_space(5.0);
                ui.label(
                    RichText::new(i18n::t(
                        "启动参数（可选，空格分隔，支持双引号）",
                        "Arguments (optional; space separated, quotes supported)",
                    ))
                        .size(11.5)
                        .color(theme::p().muted),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut form.args)
                        .hint_text(i18n::t(
                            "通常留空；也可填 --arg。NNUE 权重一般放在引擎同目录。",
                            "Usually leave empty. Put NNUE weights next to the engine executable.",
                        ))
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(5.0);
                ui.label(
                    RichText::new(i18n::t("协议", "Protocol"))
                        .size(11.5)
                        .color(theme::p().muted),
                );
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut form.protocol, "uci".into(), "UCI");
                    ui.selectable_value(&mut form.protocol, "ucci".into(), "UCCI");
                    ui.label(
                        RichText::new(i18n::t(
                            "UCCI 使用 ucci/ucciok 握手与 go time/opptime；不支持后台思考",
                            "UCCI uses ucci/ucciok and go time/opptime; pondering is unavailable",
                        ))
                        .size(10.5)
                        .color(theme::p().faint),
                    );
                });
                if let Some(error) = &form.error {
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(error).size(11.5).color(theme::p().red_soft),
                        )
                        .wrap(),
                    );
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(primary_button(
                            i18n::t("添加并探测", "Add & probe"),
                            126.0,
                        ))
                        .clicked()
                    {
                        confirm = true;
                    }
                    if ui.add(secondary_button("取消", 76.0)).clicked() {
                        cancel = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(i18n::t(
                                "每个引擎配置会启动独立的 UCI 子进程",
                                "Each engine profile launches its own UCI process",
                            ))
                                .size(10.5)
                                .color(theme::p().faint),
                        );
                    });
                });
            });
        if confirm {
            // 保留用户填写内容，交给确认函数校验；失败时会重新打开并带错误信息。
            form.open = true;
            self.confirm_add_engine(form);
        } else {
            if cancel {
                form.open = false;
            } else {
                form.open = open;
            }
            self.add_form = form;
        }
    }
}

impl eframe::App for GuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_workers(ctx);
        self.poll_child(ctx);
        // 落子滑行动画驱动：约 60fps 重绘，结束后自动清空。
        if self
            .board_move_animation
            .as_ref()
            .is_some_and(|animation| !animation.finished())
        {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            self.board_move_animation = None;
        }
        // 运行中节流写入任务存档（最多每 0.6 秒一次；关键节点在 apply_event 中立即保存）。
        if self.session_dirty
            && self
                .last_session_save
                .map_or(true, |at| at.elapsed() >= Duration::from_millis(600))
        {
            self.save_session_now();
        }
        // 棋谱预览的自动播放。
        if let Some(preview) = &mut self.preview {
            if preview.auto_play {
                let due = preview
                    .last_tick
                    .map_or(true, |tick| tick.elapsed() >= Duration::from_millis(650));
                if due {
                    if preview.step < preview.step_count() {
                        preview.step += 1;
                        preview.last_tick = Some(Instant::now());
                    } else {
                        preview.auto_play = false;
                    }
                }
                ctx.request_repaint_after(Duration::from_millis(120));
            }
        }
        // 拖放棋谱/局面文件到窗口即可批量导入。
        let dropped: Vec<PathBuf> = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.import_paths(&dropped);
        }

        egui::TopBottomPanel::top("enginepk_menu_bar")
            .exact_height(48.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::p().header_bg)
                    .inner_margin(egui::Margin::symmetric(14, 7))
                    .stroke(Stroke::new(1.0_f32, theme::p().border)),
            )
            .show(ctx, |ui| {
                self.menu_bar(ui);
            });
        if self.open_menu.is_some() {
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(theme::p().bg)
                        .inner_margin(egui::Margin::symmetric(16, 12)),
                )
                .show(ctx, |ui| {
                    self.draw_settings_page(ui);
                });
        } else {
            let has_left = self
                .config
                .ui
                .modules
                .iter()
                .any(|pref| pref.enabled && pref.zone == ModuleZone::Left);
            let has_right = self
                .config
                .ui
                .modules
                .iter()
                .any(|pref| pref.enabled && pref.zone == ModuleZone::Right);
            if has_left {
                egui::SidePanel::left("enginepk_left_modules")
                    .resizable(true)
                    .default_width(380.0)
                    .frame(
                        egui::Frame::new()
                            .fill(theme::p().sidebar_bg)
                            .inner_margin(egui::Margin::symmetric(14, 12)),
                    )
                    .show(ctx, |ui| {
                        self.render_side_zone(ui, ModuleZone::Left);
                    });
            }
            if has_right {
                egui::SidePanel::right("enginepk_right_modules")
                    .resizable(true)
                    .default_width(350.0)
                    .frame(
                        egui::Frame::new()
                            .fill(theme::p().sidebar_bg)
                            .inner_margin(egui::Margin::symmetric(14, 12)),
                    )
                    .show(ctx, |ui| {
                        self.render_side_zone(ui, ModuleZone::Right);
                    });
            }
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(theme::p().bg)
                        .inner_margin(egui::Margin::symmetric(16, 12)),
                )
                .show(ctx, |ui| {
                    self.main_zone(ui);
                });
        }
        self.add_engine_window(ctx);
        self.record_preview_window(ctx);
        self.stop_confirm_window(ctx);
        if self.dirty && !self.is_locked() {
            self.save_config();
        }
        if self.running.is_some()
            || self.cloud_running
            || matches!(
                self.phase,
                Phase::Initializing
                    | Phase::Running
                    | Phase::Pausing
                    | Phase::Paused
                    | Phase::Stopping
            )
        {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_config();
        // 关闭窗口前保存对局任务存档：下次打开可继续未下完的任务。
        self.save_session_now();
        if let Some(mut run) = self.running.take() {
            if let Some(stdin) = run.stdin.as_mut() {
                let _ = writeln!(stdin, "stop");
                let _ = stdin.flush();
            }
            let deadline = Instant::now() + Duration::from_millis(700);
            loop {
                match run.child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(25));
                    }
                    _ => {
                        let _ = run.child.kill();
                        let _ = run.child.wait();
                        break;
                    }
                }
            }
            let _ = fs::remove_file(&run.snapshot);
            if let Some(path) = &run.resume_file {
                let _ = fs::remove_file(path);
            }
        }
    }
}

fn render_custom_option(
    ui: &mut Ui,
    engine: &mut EngineConfig,
    option: &EngineOption,
    locked: bool,
) -> bool {
    let mut changed = false;
    let current = engine
        .custom_options
        .get(&option.name)
        .cloned()
        .unwrap_or_else(|| option.default_value.clone());
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(138.0, 24.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(truncate_chars(&option.name, 20))
                            .size(11.5)
                            .color(theme::p().text_soft),
                    )
                    .truncate(),
                )
                .on_hover_text(format!(
                    "{} · {} 类型 · 默认 {}",
                    option.name,
                    option.kind.label_zh(),
                    option.default_value
                ));
            },
        );
        let mut apply: Option<Option<String>> = None;
        ui.add_enabled_ui(!locked, |ui| match option.kind {
            OptionType::Check => {
                let mut checked = current == "true";
                let check_label = if checked { "开" } else { "关" };
                if ui.checkbox(&mut checked, check_label).changed() {
                    apply = Some(Some(checked.to_string()));
                }
            }
            OptionType::Spin => {
                let min = option.min.unwrap_or(0).min(i64::MAX as u64) as i64;
                let max = option
                    .max
                    .unwrap_or(min.max(999_999) as u64)
                    .min(i64::MAX as u64) as i64;
                let mut value = current
                    .parse::<i64>()
                    .unwrap_or_else(|_| option.default_value.parse::<i64>().unwrap_or(min));
                if ui
                    .add(egui::DragValue::new(&mut value).range(min..=max).speed(1.0))
                    .changed()
                {
                    apply = Some(Some(value.to_string()));
                }
            }
            OptionType::Combo => {
                let mut selected = current.clone();
                egui::ComboBox::from_id_salt(("custom_combo", &engine.id, &option.name))
                    .selected_text(truncate_chars(&selected, 18))
                    .width(168.0)
                    .show_ui(ui, |ui| {
                        for var in &option.vars {
                            ui.selectable_value(&mut selected, var.clone(), var);
                        }
                    });
                if selected != current {
                    apply = Some(Some(selected));
                }
            }
            OptionType::String => {
                let mut value = current.clone();
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut value)
                            .desired_width(190.0)
                            .hint_text(option.default_value.as_str()),
                    )
                    .changed()
                {
                    apply = Some(Some(value));
                }
            }
            OptionType::Button => {
                let armed = current == "__click__";
                if ui
                    .button(if armed {
                        "取消启动时执行"
                    } else {
                        "启动时触发"
                    })
                    .on_hover_text(
                        "UCI button 类型；勾选后在每盘启动时发送一次 setoption name <选项>",
                    )
                    .clicked()
                {
                    apply = Some(if armed {
                        None
                    } else {
                        Some("__click__".into())
                    });
                }
            }
        });
        if let Some(action) = apply {
            match action {
                Some(value) => {
                    engine.custom_options.insert(option.name.clone(), value);
                }
                None => {
                    engine.custom_options.remove(&option.name);
                }
            }
            changed = true;
        }
    });
    changed
}

pub fn run_gui() -> eframe::Result<()> {
    // 窗口/任务栏图标与界面品牌标志来自同一份真实 PNG 资产。
    let icon = super::icon::window_icon();
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("EnginePK · 机斗 · 中国象棋引擎对战")
            .with_inner_size([1320.0, 880.0])
            .with_min_inner_size([1060.0, 700.0])
            .with_icon(std::sync::Arc::new(icon)),
        ..Default::default()
    };
    eframe::run_native(
        "EnginePK · 机斗",
        native_options,
        Box::new(|cc| Ok(Box::new(GuiApp::new(cc)))),
    )
}
