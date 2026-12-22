//! 通用对战调度器：计时、原生 UCI 后台思考、暂停/继续/停止、裁决、统计与棋谱导出。
//!
//! 这个模块只依赖 [`Variant`] trait，不含任何象棋棋盘逻辑。

use crate::config::{EngineConfig, ResolvedConfig};
use crate::engine::{
    parse_option_line, parse_search_info, BestMove, EngineInfo, EngineOption, EnginePacket,
    PacketKind, Protocol, UciEngine,
};
use crate::engine_log::EngineLog;
use crate::events::{
    EvaluationPoint, GameResult, MatchEvent, MatchState, ResumeMove, ScheduledSummary, ScoreRow,
    SearchInfo, TimeControlBrief,
};
use crate::schedule::ScheduledGame;
use crate::stats::{self, GameRecord, MatchStats};
use crate::variant::{
    ClockState, Color, EndReason, GameView, RecordMeta, RuleSet, Variant, Verdict,
};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant};

pub const SOFTWARE_NAME: &str = "EnginePK";
pub const SOFTWARE_VERSION: &str = env!("CARGO_PKG_VERSION");
/// 引擎计时与管道传输的固定宽限：`go` 到 `bestmove` 经过 JSON/管道与调度器，
/// 严格卡在 0ms 会把贴近时限返回的合法引擎误判为超时。只在“预算 + 200ms”
/// 之后仍无 bestmove 才判负；期间返回的着法照常扣除实际用时。
pub const IO_GRACE_MS: u64 = 200;
/// 窗口“推测步”最多展示主变的前 12 个半回合，避免一条思考流占满整行。
pub const MAX_PV_NOTATION: usize = 12;

fn format_grouped_u64(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn nps_for(info: &SearchInfo) -> Option<u64> {
    info.nps.or_else(|| {
        let time = info.time_ms.filter(|time| *time > 0)?;
        let nodes = info.nodes?;
        Some(nodes.saturating_mul(1000) / time)
    })
}

fn humanize_info_string(raw: &str) -> String {
    let text = raw.strip_prefix("info string ").unwrap_or(raw).trim();
    if let Some(rest) = text.strip_prefix("Available processors: ") {
        return format!("可用处理器：{rest}");
    }
    if let Some(rest) = text.strip_prefix("Using ") {
        if rest.contains("thread") {
            let n = rest
                .split_whitespace()
                .next()
                .unwrap_or(rest)
                .trim_end_matches(['.', ',']);
            return format!("搜索线程：{n}");
        }
    }
    if text.starts_with("NNUE evaluation using ") {
        return "NNUE 评估已加载".to_string();
    }
    if text.starts_with("Network replica") {
        return "NNUE 网络副本已加载".to_string();
    }
    if text.is_empty() {
        "引擎信息".to_string()
    } else {
        format!("引擎信息：{text}")
    }
}

/// 把一条 UCI info 转成界面/终端直接可读的摘要：NPS + 中文推测步（主变）。
fn build_thinking_summary(info: Option<&SearchInfo>, pv_notation: &[String], raw: &str) -> String {
    let Some(info) = info else {
        return humanize_info_string(raw);
    };
    let nps = nps_for(info)
        .map(format_grouped_u64)
        .unwrap_or_else(|| "—".to_string());
    if info.pv.is_empty() {
        return format!("NPS {nps} · 引擎正在计算…");
    }
    if pv_notation.is_empty() {
        return format!("NPS {nps} · 推测步：—（主变暂不可解析）");
    }
    let truncated = info.pv.len() > pv_notation.len();
    let steps = if truncated {
        format!("{} …", pv_notation.join(" "))
    } else {
        pv_notation.join(" ")
    };
    format!("NPS {nps} · 推测步：{steps}")
}

fn unique_record_path(directory: &Path, stem: &str, extension: &str) -> PathBuf {
    let mut path = directory.join(format!("{stem}.{extension}"));
    let mut suffix = 2u32;
    while path.exists() {
        path = directory.join(format!("{stem}__{suffix}.{extension}"));
        suffix += 1;
    }
    path
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Pause,
    Resume,
    Stop,
}

#[derive(Clone, Debug, Default)]
pub struct MatchSummary {
    pub total_games: u32,
    pub finished_games: u32,
    pub decided: u32,
    pub draws: u32,
    pub red_wins: u32,
    pub black_wins: u32,
    pub aborted: bool,
    pub records: Vec<String>,
    pub scoreboard: Vec<ScoreRow>,
    pub elapsed_ms: u64,
    pub stats: Option<MatchStats>,
    pub sprt_stopped: bool,
    pub sprt_decision: Option<crate::stats::SprtDecision>,
    pub sprt_llr: Option<f64>,
}

/// 续赛状态：上一次对局任务已经完成的成绩。
///
/// 窗口把它写进一个 JSON 文件，再通过 `enginepk run --resume <FILE>` 交给命令行。
/// 续赛沿用原配置（同一份总盘数/引擎顺序/先后手交换规则），跳过前
/// `finished_games` 盘，只下剩余的盘次；盘号、积分榜、Progress 计数与总用时
/// 都接着上次的累计值继续，不会从零开始。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResumeState {
    /// 已经完成的盘数（下一盘是 finished_games + 1）。
    pub finished_games: u32,
    pub decided: u32,
    pub draws: u32,
    pub red_wins: u32,
    pub black_wins: u32,
    /// 已完成盘次导出的全部棋谱文件。
    pub records: Vec<String>,
    /// 已完成盘次的积分榜（按引擎 id 与本次参赛引擎对应）。
    pub scoreboard: Vec<ScoreRow>,
    /// 已完成盘次累计用时（毫秒）。
    pub elapsed_ms: u64,
    /// 已完成盘次的逐盘结果，用于续赛后的逐对统计与 SPRT。
    #[serde(default)]
    pub results: Vec<GameRecord>,
    /// 停止/异常退出时尚未完成的棋谱检查点（可能有多盘并行）；续赛从各自
    /// 当前盘面、剩余时间与已保存评估继续，不再从头重下。
    #[serde(default)]
    pub partial_games: Vec<PartialGameResume>,
}

/// 一盘未完成棋谱的续下检查点。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PartialGameResume {
    pub game: u32,
    /// 这一盘原始起始局面（开局库/随机开局后的 FEN）。
    pub initial_fen: String,
    pub moves: Vec<ResumeMove>,
    pub clocks_ms: [u64; 2],
    #[serde(default)]
    pub evaluations: Vec<EvaluationPoint>,
}

impl ResumeState {
    /// 与本次运行的总盘数对照，拒绝明显不一致的续赛状态。
    pub fn validate(&self, total_games: u32) -> Result<(), String> {
        if self.finished_games > total_games {
            return Err(format!(
                "续赛状态有 {} 盘已完成，但本次总盘数只有 {} 盘",
                self.finished_games, total_games
            ));
        }
        if self.decided + self.draws != self.finished_games {
            return Err(format!(
                "续赛状态不一致：分胜负 {} + 和棋 {} 不等于已完成 {} 盘",
                self.decided, self.draws, self.finished_games
            ));
        }
        if self.red_wins + self.black_wins != self.decided {
            return Err(format!(
                "续赛状态不一致：红胜 {} + 黑胜 {} 不等于分胜负 {} 盘",
                self.red_wins, self.black_wins, self.decided
            ));
        }
        let mut partial_numbers = std::collections::HashSet::new();
        for partial in &self.partial_games {
            if partial.game <= self.finished_games || partial.game > total_games {
                return Err(format!(
                    "续赛状态含无效的未完成盘号 {}（已完成 {} 盘，总盘数 {}）",
                    partial.game, self.finished_games, total_games
                ));
            }
            if !partial_numbers.insert(partial.game) {
                return Err(format!("续赛状态含重复的未完成盘号 {}", partial.game));
            }
            if partial.initial_fen.trim().is_empty() {
                return Err(format!("续赛状态的第 {} 盘缺少起始局面", partial.game));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
struct GameOutcome {
    result: Option<GameResult>,
    record_paths: Vec<String>,
    aborted: bool,
}

impl GameOutcome {
    fn aborted() -> Self {
        Self {
            result: None,
            record_paths: Vec::new(),
            aborted: true,
        }
    }
}

struct ScoreBook {
    rows: Vec<ScoreRow>,
    index: HashMap<String, usize>,
}

impl ScoreBook {
    fn new(engines: &[&EngineConfig]) -> Self {
        let mut rows = Vec::with_capacity(engines.len());
        let mut index = HashMap::new();
        for (i, engine) in engines.iter().enumerate() {
            index.insert(engine.id.clone(), i);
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
        Self { rows, index }
    }

    fn record(&mut self, game: &ScheduledGame, result: GameResult) {
        let (Some(&red), Some(&black)) =
            (self.index.get(&game.red_id), self.index.get(&game.black_id))
        else {
            return;
        };
        if red == black {
            return;
        }
        for &slot in &[red, black] {
            self.rows[slot].games += 1;
        }
        self.rows[red].red_games += 1;
        self.rows[black].black_games += 1;
        match result {
            GameResult::RedWin => {
                self.rows[red].wins += 1;
                self.rows[red].points += 1.0;
                self.rows[black].losses += 1;
            }
            GameResult::BlackWin => {
                self.rows[black].wins += 1;
                self.rows[black].points += 1.0;
                self.rows[red].losses += 1;
            }
            GameResult::Draw => {
                self.rows[red].draws += 1;
                self.rows[black].draws += 1;
                self.rows[red].points += 0.5;
                self.rows[black].points += 0.5;
            }
        }
    }

    /// 续赛：把已完成盘次的积分榜按引擎 id 写回新建的记分册。
    /// 不属于本次参赛引擎的行会被忽略；缺失的引擎保持 0 分。
    fn restore(&mut self, rows: &[ScoreRow]) {
        for saved in rows {
            let Some(&slot) = self.index.get(&saved.engine_id) else {
                continue;
            };
            let row = &mut self.rows[slot];
            row.games = saved.games;
            row.wins = saved.wins;
            row.losses = saved.losses;
            row.draws = saved.draws;
            row.points = saved.points;
            row.red_games = saved.red_games;
            row.black_games = saved.black_games;
        }
    }
}

struct EventBus {
    rx: Receiver<EnginePacket>,
    stash: [std::collections::VecDeque<EnginePacket>; 2],
}

impl EventBus {
    fn new(rx: Receiver<EnginePacket>) -> Self {
        Self {
            rx,
            stash: [
                std::collections::VecDeque::new(),
                std::collections::VecDeque::new(),
            ],
        }
    }

    /// 读取任意引擎的下一包（先取缓存）。
    fn next_any(&mut self, timeout: Duration) -> Result<EnginePacket, RecvTimeoutError> {
        for side in [Color::Red, Color::Black] {
            if let Some(packet) = self.stash[side.index()].pop_front() {
                return Ok(packet);
            }
        }
        self.rx.recv_timeout(timeout)
    }

    /// 只等待指定颜色的包；途中收到的另一引擎包暂存，稍后处理。
    fn recv_for(
        &mut self,
        side: Color,
        timeout: Duration,
    ) -> Result<EnginePacket, RecvTimeoutError> {
        if let Some(packet) = self.stash[side.index()].pop_front() {
            return Ok(packet);
        }
        let deadline = Instant::now() + timeout;
        loop {
            let now = Instant::now();
            if now >= deadline {
                return Err(RecvTimeoutError::Timeout);
            }
            match self.rx.recv_timeout(deadline - now) {
                Ok(packet) if packet.side == side => return Ok(packet),
                Ok(packet) => self.stash[packet.side.index()].push_back(packet),
                Err(error) => return Err(error),
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SearchMode {
    Idle,
    Ponder,
    Active,
}

#[derive(Debug)]
enum WaitError {
    Timeout,
    Stopped,
    Closed(Color),
}

#[derive(Debug)]
enum InitFailure {
    Stopped,
    Failed { side: Color, detail: String },
}

enum ActiveResult {
    Best(BestMove),
    Timeout,
    Stopped,
    EngineFailed { side: Color, detail: String },
}

struct EngineSlot {
    proc: UciEngine,
    info: EngineInfo,
    ponder_capable: bool,
    ponder_enabled: bool,
    last_info: Option<SearchInfo>,
    protocol: Protocol,
    log: Option<EngineLog>,
    /// 最近一次前台搜索的评估（红方视角），按 ply 保存用于评估曲线与复盘。
    last_evaluation: Option<EvaluationPoint>,
}

struct GameSession<'a, V: Variant> {
    variant: &'a V,
    config: &'a ResolvedConfig,
    game: &'a ScheduledGame,
    event_tx: &'a Sender<MatchEvent>,
    control_rx: &'a Receiver<Control>,
    bus: EventBus,
    engines: [Option<EngineSlot>; 2],
    profiles: [EngineConfig; 2],
    serials: [u64; 2],
    clocks: [u64; 2],
    initial_position: V::Position,
    initial_fen: String,
    positions: Vec<V::Position>,
    moves: Vec<V::Move>,
    move_texts: Vec<String>,
    search_modes: [SearchMode; 2],
    pending_ponder_prediction: [Option<String>; 2],
    /// 引擎在 `go ponder` 后可能立即返回 bestmove（如局面已有必杀/已判负），
    /// 此时它仍在 Ponder 模式、行棋方还是对手。必须暂存，等轮到自己时再判断
    /// 预测是否命中或预测错误直接丢弃，不能当作“非行棋方 bestmove”忽略。
    early_ponder_best: [Option<BestMove>; 2],
    pause_requested: bool,
    paused: bool,
    stop_announced: bool,
    /// “若犯规则强行变招”：本次行棋方已被拒绝的循环违例着法（move_text），
    /// 重新搜索时用 `go ... searchmoves` 把可选着法限制为其余合法着。
    force_change_banned: [Vec<String>; 2],
    /// 本局每步的评估（红方视角），写入棋谱 JSON 用于复盘。
    evaluations: BTreeMap<u32, EvaluationPoint>,
    /// 本局引擎日志与崩溃诊断信息。
    diagnostics: Vec<MatchEvent>,
    /// 已发送给诊断/日志事件的槽位，避免重复输出。
    diagnostic_sent: [bool; 2],
    /// 本盘状态事件中报告的“已完成盘数”：并行批次内统一使用批次开始前的值，
    /// 直到协调器按赛程顺序提交成绩并发送 Progress。
    status_finished_games: u32,
}

fn find_option<'a>(options: &'a [EngineOption], name: &str) -> Option<&'a EngineOption> {
    options
        .iter()
        .find(|option| option.name.eq_ignore_ascii_case(name))
}

fn sanitize_component(text: &str) -> String {
    let mut cleaned: String = text
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        cleaned.push_str("engine");
    }
    cleaned.chars().take(64).collect()
}

impl<'a, V: Variant> GameSession<'a, V> {
    fn new(
        variant: &'a V,
        config: &'a ResolvedConfig,
        game: &'a ScheduledGame,
        event_tx: &'a Sender<MatchEvent>,
        control_rx: &'a Receiver<Control>,
        packet_rx: Receiver<EnginePacket>,
        profiles: [EngineConfig; 2],
        initial_position: V::Position,
        initial_fen: String,
        serials: [u64; 2],
        status_finished_games: u32,
        resume: Option<&PartialGameResume>,
    ) -> Result<Self, String> {
        let mut positions = vec![initial_position.clone()];
        let mut moves = Vec::new();
        let mut move_texts = Vec::new();
        let mut clocks = [config.game.game_time_ms(), config.game.game_time_ms()];
        let mut evaluations = BTreeMap::new();
        if let Some(resume) = resume {
            let mut current = initial_position.clone();
            for prior in &resume.moves {
                let mv = variant.parse_move(&current, &prior.uci).map_err(|error| {
                    format!(
                        "续下第 {} 盘的第 {} 步 '{}' 无法解析：{error}",
                        game.number, prior.ply, prior.uci
                    )
                })?;
                let normalized = variant.move_text(&current, &mv);
                let applied = variant.apply_move(&current, &mv).map_err(|error| {
                    format!(
                        "续下第 {} 盘的第 {} 步 '{}' 无法应用：{error}",
                        game.number, prior.ply, prior.uci
                    )
                })?;
                current = applied.position;
                positions.push(current.clone());
                moves.push(mv);
                move_texts.push(normalized);
            }
            clocks = resume.clocks_ms;
            for point in &resume.evaluations {
                evaluations.insert(point.ply, point.clone());
            }
        }
        Ok(Self {
            variant,
            config,
            game,
            event_tx,
            control_rx,
            bus: EventBus::new(packet_rx),
            engines: [None, None],
            profiles,
            serials,
            clocks,
            positions,
            initial_position,
            initial_fen,
            moves,
            move_texts,
            search_modes: [SearchMode::Idle, SearchMode::Idle],
            pending_ponder_prediction: [None, None],
            early_ponder_best: [None, None],
            force_change_banned: [Vec::new(), Vec::new()],
            pause_requested: false,
            paused: false,
            stop_announced: false,
            evaluations,
            diagnostics: Vec::new(),
            diagnostic_sent: [false; 2],
            status_finished_games,
        })
    }

    fn emit(&self, event: MatchEvent) {
        let _ = self.event_tx.send(event);
    }

    fn log(&self, level: &str, message: impl Into<String>) {
        self.emit(MatchEvent::Log {
            level: level.to_string(),
            message: message.into(),
        });
    }

    fn profile_name(&self, side: Color) -> String {
        self.profiles[side.index()].name.clone()
    }

    fn serial_for(&self, side: Color) -> u64 {
        self.serials[side.index()]
    }

    fn emit_status(&self, state: MatchState, message: impl Into<String>) {
        self.emit(MatchEvent::Status {
            state,
            game: Some(self.game.number),
            finished_games: self.status_finished_games,
            total_games: self.config.game.total_games,
            message: message.into(),
        });
    }

    fn notify_stop(&mut self) {
        if !self.stop_announced {
            self.stop_announced = true;
            self.emit_status(MatchState::Stopping, "收到停止请求，正在结束后台引擎…");
        }
    }

    /// 立刻给所有仍在思考（前台或后台）的引擎发 stop；不等当前盘走完或
    /// 等到 shutdown 的 quit。停止后清空 search 状态，避免继续产生 bestmove。
    fn stop_all_engine_search(&mut self) {
        for side in [Color::Red, Color::Black] {
            if self.search_modes[side.index()] != SearchMode::Idle {
                let _ = self.send_line(side, "stop");
                self.search_modes[side.index()] = SearchMode::Idle;
                self.pending_ponder_prediction[side.index()] = None;
                self.early_ponder_best[side.index()] = None;
            }
        }
    }

    fn abort_outcome(&mut self) -> GameOutcome {
        self.notify_stop();
        self.stop_all_engine_search();
        GameOutcome::aborted()
    }

    fn send_line(&mut self, side: Color, line: &str) -> Result<(), String> {
        match self.engines[side.index()].as_mut() {
            Some(slot) => {
                if let Some(log) = slot.log.as_mut() {
                    log.record(">", line);
                }
                slot.proc.send(line)
            }
            None => Err(format!("{}引擎尚未启动", side.label_zh())),
        }
    }

    /// 记录引擎原始输出到日志，并在异常退出/超时时写崩溃诊断。
    fn log_engine(&mut self, side: Color, tag: &str, text: &str) {
        if let Some(slot) = self.engines[side.index()].as_mut() {
            if let Some(log) = slot.log.as_mut() {
                log.record(tag, text);
            }
        }
    }

    /// 生成崩溃诊断文件与事件；`detail` 为判负/退出原因。
    fn diagnose_crash(&mut self, side: Color, detail: &str) {
        if self.diagnostic_sent[side.index()] {
            return;
        }
        self.diagnostic_sent[side.index()] = true;
        let Some(slot) = self.engines[side.index()].as_mut() else {
            return;
        };
        let log_path = match slot.log.as_ref().map(|log| log.path().to_path_buf()) {
            Some(path) => path,
            None => return,
        };
        let tail = slot.log.as_ref().map(|log| log.tail()).unwrap_or_default();
        let exit = slot.proc.exit_status_text();
        let profile = &self.profiles[side.index()];
        let crash = crate::engine_log::write_crash_report(
            &self.config.output_dir,
            self.game.number,
            side.as_str(),
            &profile.id,
            &profile.name,
            detail,
            exit.as_deref(),
            &log_path,
            &tail,
        )
        .ok();
        self.diagnostics.push(MatchEvent::EngineDiagnostic {
            game: self.game.number,
            side,
            name: profile.name.clone(),
            log_path: log_path.to_string_lossy().into_owned(),
            crash_path: crash.map(|path| path.to_string_lossy().into_owned()),
            summary: detail.to_string(),
            tail,
        });
    }

    /// 非阻塞处理控制输入。Pause 只设置请求，等当前搜索结束后生效。
    fn poll_controls(&mut self) -> Option<Control> {
        let mut stopped = false;
        loop {
            match self.control_rx.try_recv() {
                Ok(Control::Pause) => {
                    if !self.pause_requested && !self.paused {
                        self.pause_requested = true;
                        self.emit_status(
                            MatchState::Pausing,
                            "收到暂停请求，将在当前一步结束后暂停",
                        );
                    }
                }
                Ok(Control::Resume) => {
                    if self.pause_requested && !self.paused {
                        self.pause_requested = false;
                        self.emit_status(MatchState::Running, "已取消暂停，继续对局");
                    }
                }
                Ok(Control::Stop) => {
                    self.notify_stop();
                    stopped = true;
                }
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }
        stopped.then_some(Control::Stop)
    }

    /// 真正进入暂停（不启动新搜索、后台思考），直到 Resume 或 Stop。
    fn enter_pause_if_requested(&mut self) -> Result<(), WaitError> {
        if !self.pause_requested {
            return Ok(());
        }
        self.pause_requested = false;
        // 暂停期间不保留任何正在消耗 CPU 的后台思考。先停止并消费旧搜索的
        // bestmove；恢复后行棋方会从当前局面重新正常搜索。
        for side in [Color::Red, Color::Black] {
            if self.search_modes[side.index()] == SearchMode::Ponder {
                // 引擎可能已经提前返回（Ponder 模式下的终局/必杀局面）的
                // bestmove；若已暂存则无需再发 stop，也不会再收到第二条。
                if self.early_ponder_best[side.index()].take().is_none() {
                    if self.send_line(side, "stop").is_err() {
                        return Err(WaitError::Closed(side));
                    }
                    match self.wait_stale_bestmove(side) {
                        Ok(()) => {}
                        Err(error) => return Err(error),
                    }
                }
                self.search_modes[side.index()] = SearchMode::Idle;
                self.pending_ponder_prediction[side.index()] = None;
            }
        }
        self.pause_requested = false;
        self.paused = true;
        self.emit_status(MatchState::Paused, "对局已暂停；点“继续”恢复");
        loop {
            loop {
                match self.control_rx.try_recv() {
                    Ok(Control::Resume) => {
                        self.paused = false;
                        self.emit_status(MatchState::Running, "继续对局");
                        return Ok(());
                    }
                    Ok(Control::Stop) => {
                        self.paused = false;
                        self.notify_stop();
                        return Err(WaitError::Stopped);
                    }
                    Ok(Control::Pause) => {}
                    Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
                }
            }
            match self.bus.next_any(Duration::from_millis(25)) {
                Ok(packet) => match packet.kind {
                    PacketKind::Closed => return Err(WaitError::Closed(packet.side)),
                    _ => {}
                },
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(WaitError::Closed(Color::Red)),
            }
        }
    }

    fn wait_uciok(
        &mut self,
        side: Color,
        serial: u64,
        deadline: Instant,
        info: &mut EngineInfo,
    ) -> Result<(), WaitError> {
        loop {
            if self.poll_controls().is_some() {
                return Err(WaitError::Stopped);
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(WaitError::Timeout);
            }
            let slice = (deadline - now).min(Duration::from_millis(20));
            match self.bus.recv_for(side, slice) {
                Ok(packet) if packet.serial == serial => match packet.kind {
                    PacketKind::Line(line) => {
                        self.log_engine(side, "<", &line);
                        if let Some(name) = line.strip_prefix("id name ") {
                            info.name = name.trim().to_string();
                        } else if let Some(author) = line.strip_prefix("id author ") {
                            info.author = author.trim().to_string();
                        } else if let Some(option) = parse_option_line(&line) {
                            info.options.push(option);
                        } else if line.trim() == "uciok" || line.trim() == "ucciok" {
                            return Ok(());
                        }
                    }
                    PacketKind::Closed => return Err(WaitError::Closed(side)),
                    _ => {}
                },
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(WaitError::Closed(side)),
            }
        }
    }

    fn wait_readyok(
        &mut self,
        side: Color,
        serial: u64,
        deadline: Instant,
    ) -> Result<(), WaitError> {
        loop {
            if self.poll_controls().is_some() {
                return Err(WaitError::Stopped);
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(WaitError::Timeout);
            }
            let slice = (deadline - now).min(Duration::from_millis(20));
            match self.bus.recv_for(side, slice) {
                Ok(packet) if packet.serial == serial => match packet.kind {
                    PacketKind::Line(line) => {
                        self.log_engine(side, "<", &line);
                        if line.trim() == "readyok" {
                            return Ok(());
                        }
                    }
                    PacketKind::Stderr(text) => {
                        if !text.trim().is_empty() {
                            self.log_engine(side, "!", &text);
                            self.log(
                                "debug",
                                format!("[{} stderr] {}", self.profile_name(side), text.trim()),
                            );
                        }
                    }
                    PacketKind::Closed => return Err(WaitError::Closed(side)),
                    PacketKind::BestMove(_) => {}
                },
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(WaitError::Closed(side)),
            }
        }
    }

    fn init_error(&self, side: Color, error: WaitError) -> InitFailure {
        let name = self.profile_name(side);
        match error {
            WaitError::Stopped => InitFailure::Stopped,
            WaitError::Timeout => InitFailure::Failed {
                side,
                detail: format!(
                    "{}引擎初始化/握手超时（{} 秒）",
                    name, self.config.game.startup_timeout_sec
                ),
            },
            WaitError::Closed(closed_side) => InitFailure::Failed {
                side: closed_side,
                detail: format!(
                    "{}引擎在初始化时退出",
                    self.profile_name(closed_side).to_string()
                ),
            },
        }
    }

    fn initialize_side(
        &mut self,
        side: Color,
        serial: u64,
        packet_tx: &Sender<EnginePacket>,
    ) -> Result<(), InitFailure> {
        let idx = side.index();
        let profile = self.profiles[idx].clone();
        let path = PathBuf::from(&profile.path);
        let protocol = Protocol::parse(&profile.protocol);
        let mut proc = UciEngine::spawn(side, serial, &path, &profile.args, packet_tx.clone())
            .map_err(|detail| InitFailure::Failed { side, detail })?;
        proc.name = profile.name.clone();
        // “记录引擎日志”开关只在日志创建处判断；关闭后本局所有日志/诊断写入
        // 都自然短路（slot.log 为 None），也不会创建 logs/ 目录。
        let log = if self.config.game.engine_logs {
            EngineLog::open(
                &self.config.output_dir,
                self.game.number,
                side.as_str(),
                &profile.id,
            )
            .ok()
        } else {
            None
        };
        self.engines[idx] = Some(EngineSlot {
            proc,
            info: EngineInfo::default(),
            ponder_capable: false,
            ponder_enabled: false,
            last_info: None,
            protocol,
            log,
            last_evaluation: None,
        });
        let deadline = Instant::now() + Duration::from_secs(self.config.game.startup_timeout_sec);
        self.send_line(side, protocol.handshake())
            .map_err(|detail| InitFailure::Failed { side, detail })?;
        let mut info = EngineInfo::default();
        if let Err(error) = self.wait_uciok(side, serial, deadline, &mut info) {
            return Err(self.init_error(side, error));
        }
        if info.name.is_empty() {
            info.name = profile.name.clone();
        }
        if let Some(slot) = self.engines[idx].as_mut() {
            slot.proc.name = info.name.clone();
            slot.info = info.clone();
        }
        let options = info.options.clone();
        let mut commands: Vec<(String, Option<String>)> = Vec::new();
        let mut ponder_capable = false;

        match find_option(&options, "Threads") {
            Some(option) => {
                let value = profile.threads.to_string();
                option
                    .validate(&value)
                    .map_err(|detail| InitFailure::Failed { side, detail })?;
                commands.push((option.name.clone(), Some(value)));
            }
            None => self.log(
                "warn",
                format!("{} 未声明 Threads 选项，线程数设置不会发送", profile.name),
            ),
        }
        match find_option(&options, "Hash") {
            Some(option) => {
                let value = profile.hash_mb.to_string();
                option
                    .validate(&value)
                    .map_err(|detail| InitFailure::Failed { side, detail })?;
                commands.push((option.name.clone(), Some(value)));
            }
            None => self.log(
                "warn",
                format!("{} 未声明 Hash 选项，Hash 设置不会发送", profile.name),
            ),
        }
        if let Some(option) = find_option(&options, "Ponder") {
            ponder_capable = true;
            commands.push((
                option.name.clone(),
                Some(
                    if self.config.game.ponder {
                        "true"
                    } else {
                        "false"
                    }
                    .into(),
                ),
            ));
        } else if self.config.game.ponder {
            self.log(
                "warn",
                format!("{} 未声明 Ponder 选项，后台思考对它不可用", profile.name),
            );
        }

        for (name, value) in &profile.custom_options {
            if name.eq_ignore_ascii_case("Threads")
                || name.eq_ignore_ascii_case("Hash")
                || name.eq_ignore_ascii_case("Ponder")
            {
                continue;
            }
            let Some(option) = find_option(&options, name) else {
                self.log(
                    "warn",
                    format!("{} 没有名为 '{}' 的选项，已跳过", profile.name, name),
                );
                continue;
            };
            if option.kind == crate::engine::OptionType::Button {
                commands.push((option.name.clone(), None));
            } else if let Err(error) = option.validate(value) {
                self.log(
                    "warn",
                    format!("{}：{}，已跳过该自带选项", profile.name, error),
                );
            } else {
                commands.push((option.name.clone(), Some(value.clone())));
            }
        }

        for (name, value) in commands {
            let command = match value {
                Some(value) => format!("setoption name {name} value {value}"),
                None => format!("setoption name {name}"),
            };
            self.send_line(side, &command)
                .map_err(|detail| InitFailure::Failed { side, detail })?;
        }
        self.send_line(side, "isready")
            .map_err(|detail| InitFailure::Failed { side, detail })?;
        if let Err(error) = self.wait_readyok(side, serial, deadline) {
            return Err(self.init_error(side, error));
        }
        if let Some(new_game) = protocol.new_game() {
            self.send_line(side, new_game)
                .map_err(|detail| InitFailure::Failed { side, detail })?;
        }
        self.send_line(side, "isready")
            .map_err(|detail| InitFailure::Failed { side, detail })?;
        if let Err(error) = self.wait_readyok(side, serial, deadline) {
            return Err(self.init_error(side, error));
        }

        let ponder_enabled = self.config.game.ponder && ponder_capable;
        if let Some(slot) = self.engines[idx].as_mut() {
            slot.ponder_capable = ponder_capable;
            slot.ponder_enabled = ponder_enabled;
            slot.info = info.clone();
        }
        self.emit(MatchEvent::EngineReady {
            game: self.game.number,
            side,
            name: profile.name.clone(),
            author: info.author.clone(),
            option_count: info.options.len(),
            threads: profile.threads,
            hash_mb: profile.hash_mb,
            ponder_supported: ponder_capable,
            ponder_enabled,
        });
        if let Some(log) = self.engines[idx]
            .as_ref()
            .and_then(|slot| slot.log.as_ref())
        {
            let log_path = log.path().to_string_lossy().into_owned();
            self.emit(MatchEvent::EngineDiagnostic {
                game: self.game.number,
                side,
                name: profile.name.clone(),
                log_path,
                crash_path: None,
                summary: format!("{} 已就绪（{}）", side.label_zh(), protocol.label()),
                tail: Vec::new(),
            });
        }
        self.log(
            "info",
            format!(
                "{}已就绪：{}（{} 个 {} 选项，Threads={}，Hash={} MB，后台思考{}）",
                side.label_zh(),
                profile.name,
                info.options.len(),
                protocol.label(),
                profile.threads,
                profile.hash_mb,
                if ponder_enabled { "开启" } else { "关闭" }
            ),
        );
        Ok(())
    }

    fn initialize_engines(&mut self, packet_tx: &Sender<EnginePacket>) -> Result<(), InitFailure> {
        for side in [Color::Red, Color::Black] {
            self.initialize_side(side, self.serial_for(side), packet_tx)?;
            if self.poll_controls().is_some() {
                return Err(InitFailure::Stopped);
            }
        }
        Ok(())
    }

    fn shutdown_engines(&mut self) {
        for slot in &mut self.engines {
            if let Some(slot) = slot.as_mut() {
                // 即使引擎在初始化/等待阶段，也先显式 stop 再 quit；有些引擎
                // 在搜索中收到 quit 不会立刻结束思考。错误（进程已退出）忽略。
                let _ = slot.proc.send("stop");
                slot.proc.shutdown();
            }
        }
    }

    fn engine_position_command(&self, extra: &[String]) -> String {
        let mut moves = self.move_texts.clone();
        moves.extend(extra.iter().cloned());
        self.variant
            .engine_position_command(Some(self.initial_fen.as_str()), &moves)
    }

    fn go_command(&self, side: Color, ponder: bool) -> String {
        let protocol = self.engines[side.index()]
            .as_ref()
            .map(|slot| slot.protocol)
            .unwrap_or_default();
        match protocol {
            Protocol::Uci => ClockState {
                remaining_ms: self.clocks,
                increment_ms: self.config.game.increment_ms(),
                move_time_ms: self.config.game.move_time_ms(),
            }
            .go_command(ponder),
            Protocol::Ucci => protocol.go_command(
                side,
                self.clocks,
                self.config.game.increment_ms(),
                self.config.game.move_time_ms(),
                ponder,
            ),
        }
    }

    /// 本次搜索的 go 命令；“若犯规则强行变招”禁用若干循环违例着法后，追加
    /// UCI 标准 `searchmoves` 限制为其余合法着（部分 UCCI 引擎不支持该参数，
    /// 会忽略它；若仍返回被禁着法，则回退为按规则判负）。
    fn go_command_for_side(&self, side: Color, ponder: bool) -> String {
        let mut go = self.go_command(side, ponder);
        if !self.config.game.force_change_move || ponder {
            return go;
        }
        let banned = &self.force_change_banned[side.index()];
        if banned.is_empty() {
            return go;
        }
        let Some(current) = self.positions.last() else {
            return go;
        };
        let allowed: Vec<String> = self
            .variant
            .legal_moves(current)
            .iter()
            .map(|mv| self.variant.move_text(current, mv))
            .filter(|text| !banned.contains(text))
            .collect();
        if !allowed.is_empty() {
            go.push_str(" searchmoves ");
            go.push_str(&allowed.join(" "));
        }
        go
    }

    fn start_search(
        &mut self,
        side: Color,
        serial: u64,
        ponder: bool,
        extra: &[String],
    ) -> Result<(), String> {
        let _ = serial;
        let position = self.engine_position_command(extra);
        let go = self.go_command_for_side(side, ponder);
        self.early_ponder_best[side.index()] = None;
        self.search_modes[side.index()] = if ponder {
            SearchMode::Ponder
        } else {
            SearchMode::Active
        };
        if let Err(error) = self
            .send_line(side, &position)
            .and_then(|_| self.send_line(side, &go))
        {
            self.search_modes[side.index()] = SearchMode::Idle;
            return Err(error);
        }
        Ok(())
    }

    /// 处理一行 UCI 输出。info 行同时更新结构化摘要并发出 Thinking 事件。
    fn handle_engine_line(&mut self, side: Color, serial: u64, line: String) {
        if serial != self.serial_for(side) {
            return;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return;
        }
        if trimmed.starts_with("info") {
            let idx = side.index();
            let protocol = self.engines[idx]
                .as_ref()
                .map(|slot| slot.protocol)
                .unwrap_or_default();
            let info = match protocol {
                Protocol::Uci => parse_search_info(trimmed),
                Protocol::Ucci => crate::engine::parser::parse_search_info_for(trimmed, protocol),
            };
            let pv_notation = match info.as_ref() {
                Some(parsed) if !parsed.pv.is_empty() => {
                    // 前台搜索从当前局面演示主变；后台思考的输入局面是“当前局面
                    // + 已发送给引擎的预测应着”，需要先走这步预测再翻译主变。
                    let search_position = if self.search_modes[idx] == SearchMode::Ponder {
                        let hypothetical =
                            self.pending_ponder_prediction[idx]
                                .as_deref()
                                .and_then(|predicted| {
                                    let current = self.positions.last()?;
                                    let mv = self.variant.parse_move(current, predicted).ok()?;
                                    self.variant.apply_move(current, &mv).ok()
                                });
                        hypothetical
                            .map(|applied| applied.position)
                            .unwrap_or_else(|| {
                                self.positions.last().expect("至少存在初始局面").clone()
                            })
                    } else {
                        self.positions.last().expect("至少存在初始局面").clone()
                    };
                    let mut notation = self.variant.pv_notation(&search_position, &parsed.pv);
                    notation.truncate(MAX_PV_NOTATION);
                    notation
                }
                _ => Vec::new(),
            };
            let summary = build_thinking_summary(info.as_ref(), &pv_notation, trimmed);
            if let Some(parsed) = info.as_ref() {
                if let Some(slot) = self.engines[idx].as_mut() {
                    slot.last_info = Some(parsed.clone());
                }
            }
            // 评估曲线：只记录前台搜索首选着（multipv 缺省或为 1）的评分，
            // 统一转为红方视角；同一 ply 后到的更深/更晚评估覆盖先前的。
            if self.search_modes[idx] == SearchMode::Active {
                let ply = self.moves.len() as u32 + 1;
                let current_side = self
                    .positions
                    .last()
                    .map(|position| self.variant.side_to_move(position));
                if current_side == Some(side) {
                    if let Some(parsed) = info.as_ref() {
                        if parsed.multipv.unwrap_or(1) == 1 {
                            if let Some(score) = parsed.score.as_deref() {
                                if let Some(mut point) =
                                    EvaluationPoint::from_score(score, side, ply, parsed.depth)
                                {
                                    if let Some(best) = parsed.pv.first() {
                                        point.best_move = Some(best.clone());
                                        point.best_notation = pv_notation.first().cloned();
                                    }
                                    self.evaluations.insert(ply, point.clone());
                                    if let Some(slot) = self.engines[idx].as_mut() {
                                        slot.last_evaluation = Some(point);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            let pondering = self.search_modes[idx] != SearchMode::Active;
            self.emit(MatchEvent::Thinking {
                game: self.game.number,
                side,
                name: self.profile_name(side),
                ply: self.moves.len() as u32 + 1,
                pondering,
                final_info: false,
                raw: line,
                summary,
                pv_notation,
                info,
            });
        } else if trimmed != "readyok" && trimmed != "uciok" && trimmed != "ucciok" {
            self.log(
                "debug",
                format!("[{}] {}", self.profile_name(side), trimmed),
            );
        }
    }

    fn handle_packet_in_active(&mut self, packet: EnginePacket) -> Option<ActiveResult> {
        let idx = packet.side.index();
        if packet.serial != self.serials[idx] {
            return None;
        }
        match packet.kind {
            PacketKind::Line(line) => {
                self.handle_engine_line(packet.side, packet.serial, line);
                None
            }
            PacketKind::Stderr(text) => {
                if !text.trim().is_empty() {
                    self.log_engine(packet.side, "!", &text);
                    self.log(
                        "debug",
                        format!(
                            "[{} stderr] {}",
                            self.profile_name(packet.side),
                            text.trim()
                        ),
                    );
                }
                None
            }
            PacketKind::BestMove(best) => Some(ActiveResult::Best(best)),
            PacketKind::Closed => Some(ActiveResult::EngineFailed {
                side: packet.side,
                detail: format!("{}引擎进程意外退出", self.profile_name(packet.side)),
            }),
        }
    }

    /// 等待当前行棋方的 `bestmove`；期间转发双方思考流并处理 Pause/Stop。
    fn wait_active(
        &mut self,
        active_side: Color,
        turn_start: Instant,
        budget_ms: u64,
    ) -> ActiveResult {
        let deadline = turn_start + Duration::from_millis(budget_ms.saturating_add(IO_GRACE_MS));
        loop {
            if self.poll_controls().is_some() {
                return ActiveResult::Stopped;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            let slice = remaining.min(Duration::from_millis(15));
            match self.bus.next_any(slice) {
                Ok(packet) => {
                    if packet.side != active_side && packet.kind_is_bestmove() {
                        let idx = packet.side.index();
                        let current_serial = packet.serial == self.serials[idx];
                        if let PacketKind::BestMove(best) = packet.kind {
                            if current_serial && self.search_modes[idx] == SearchMode::Ponder {
                                // Pikafish 2026 等新引擎在 `go ponder` 后的必杀/
                                // 已判负局面可能立刻返回 bestmove；若直接忽略，
                                // 之后预测不中发 stop 时会永远等不到第二条 bestmove。
                                self.early_ponder_best[idx] = Some(best);
                                self.log(
                                    "debug",
                                    format!(
                                        "暂存 {} 在后台思考中提前返回的 bestmove",
                                        self.profile_name(packet.side)
                                    ),
                                );
                            } else {
                                self.log(
                                    "debug",
                                    format!(
                                        "忽略 {} 在非行棋时返回的过期 bestmove",
                                        self.profile_name(packet.side)
                                    ),
                                );
                            }
                        }
                        continue;
                    }
                    if let Some(result) = self.handle_packet_in_active(packet) {
                        return result;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    if Instant::now() >= deadline {
                        return ActiveResult::Timeout;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return ActiveResult::EngineFailed {
                        side: active_side,
                        detail: "引擎输出通道已关闭".into(),
                    };
                }
            }
        }
    }

    /// 后台思考预测错误时发送 stop，并等待旧搜索的 bestmove 被消费掉。
    fn wait_stale_bestmove(&mut self, side: Color) -> Result<(), WaitError> {
        let serial = self.serial_for(side);
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if self.poll_controls().is_some() {
                return Err(WaitError::Stopped);
            }
            let now = Instant::now();
            if now >= deadline {
                return Err(WaitError::Timeout);
            }
            let slice = (deadline - now).min(Duration::from_millis(15));
            match self.bus.recv_for(side, slice) {
                Ok(packet) => {
                    if packet.serial != serial {
                        continue;
                    }
                    match packet.kind {
                        PacketKind::Line(line) => self.handle_engine_line(side, serial, line),
                        PacketKind::BestMove(_) => {
                            self.search_modes[side.index()] = SearchMode::Idle;
                            return Ok(());
                        }
                        PacketKind::Closed => return Err(WaitError::Closed(side)),
                        PacketKind::Stderr(text) => {
                            if !text.trim().is_empty() {
                                self.log_engine(side, "!", &text);
                                self.log(
                                    "debug",
                                    format!("[{} stderr] {}", self.profile_name(side), text.trim()),
                                );
                            }
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(WaitError::Closed(side)),
            }
        }
    }

    fn maybe_start_ponder(&mut self, side: Color, predicted: &Option<String>) {
        if !self.config.game.ponder {
            return;
        }
        let enabled = self.engines[side.index()]
            .as_ref()
            .map(|slot| slot.ponder_enabled)
            .unwrap_or(false);
        if !enabled {
            return;
        }
        let Some(prediction) = predicted.as_deref() else {
            self.log(
                "debug",
                format!(
                    "{}的 bestmove 未附带 ponder，本步不后台思考",
                    self.profile_name(side)
                ),
            );
            return;
        };
        let current = self.positions.last().expect("至少存在初始局面");
        match self.variant.parse_move(current, prediction) {
            Ok(parsed) => {
                let normalized = self.variant.move_text(current, &parsed);
                self.pending_ponder_prediction[side.index()] = Some(normalized.clone());
                if let Err(error) =
                    self.start_search(side, self.serial_for(side), true, &[normalized])
                {
                    self.log(
                        "warn",
                        format!("{}无法启动后台思考：{error}", self.profile_name(side)),
                    );
                }
            }
            Err(error) => {
                self.log(
                    "debug",
                    format!(
                        "{}预测的对手着法 '{}' 不合法，跳过后台思考：{}",
                        self.profile_name(side),
                        prediction,
                        error.lines().next().unwrap_or("")
                    ),
                );
            }
        }
    }

    fn time_forfeit_detail(
        &self,
        remaining_before: u64,
        budget: u64,
        move_limit: Option<u64>,
    ) -> String {
        if let Some(limit) = move_limit {
            if budget == limit && limit <= remaining_before {
                return format!(
                    "步时超时：本步上限 {} ms（已含 {} ms 通信宽限）",
                    limit, IO_GRACE_MS
                );
            }
        }
        format!(
            "局时超时：出手前剩余 {} ms（已含 {} ms 通信宽限）",
            remaining_before, IO_GRACE_MS
        )
    }

    fn finish_complete(
        &mut self,
        result: GameResult,
        reason: EndReason,
        detail: String,
    ) -> GameOutcome {
        if matches!(
            reason,
            EndReason::TimeForfeit | EndReason::EngineError | EndReason::IllegalMove
        ) {
            // 超时/异常/非法着时，为责任方写出日志与崩溃诊断。
            let loser = match result {
                GameResult::RedWin => Color::Black,
                GameResult::BlackWin => Color::Red,
                GameResult::Draw => Color::Red,
            };
            self.diagnose_crash(loser, &detail);
        }
        let (record_paths, record_dir) =
            if result == GameResult::Draw && !self.config.game.record_draws {
                (Vec::new(), None)
            } else {
                self.write_records(result, reason, &detail)
            };
        self.emit(MatchEvent::GameEnd {
            game: self.game.number,
            result,
            winner: result.winner(),
            reason,
            reason_label: reason.label_zh().to_string(),
            detail: detail.clone(),
            plies: self.moves.len() as u32,
            record_paths: record_paths.clone(),
            record_dir,
            remaining_ms: self.clocks,
        });
        for diagnostic in std::mem::take(&mut self.diagnostics) {
            self.emit(diagnostic);
        }
        GameOutcome {
            result: Some(result),
            record_paths,
            aborted: false,
        }
    }

    fn finish_forfeit(&mut self, loser: Color, reason: EndReason, detail: String) -> GameOutcome {
        let winner = loser.opposite();
        let result = if winner == Color::Red {
            GameResult::RedWin
        } else {
            GameResult::BlackWin
        };
        let full_detail = format!("{}判负：{}", self.profile_name(loser), detail);
        self.finish_complete(result, reason, full_detail)
    }

    fn finish_verdict(&mut self, verdict: Verdict) -> GameOutcome {
        let winner = verdict.winner();
        let result = match winner {
            Some(Color::Red) => GameResult::RedWin,
            Some(Color::Black) => GameResult::BlackWin,
            None => GameResult::Draw,
        };
        let reason = verdict.reason();
        let rule = self.config.game.rule;
        let detail = match reason {
            EndReason::Checkmate => format!(
                "{}将死{}",
                winner.map(Color::label_zh).unwrap_or(""),
                winner.map(|w| w.opposite().label_zh()).unwrap_or("")
            ),
            EndReason::Stalemate => format!(
                "{}无合法着法，困毙",
                self.variant
                    .side_to_move(self.positions.last().expect("残局存在"))
                    .label_zh()
            ),
            EndReason::PerpetualCheck => format!(
                "{}长将，按{}判负",
                winner.map(|w| w.opposite().label_zh()).unwrap_or(""),
                rule.label_zh()
            ),
            EndReason::PerpetualChase => format!(
                "{}长捉，按{}判负",
                winner.map(|w| w.opposite().label_zh()).unwrap_or(""),
                rule.label_zh()
            ),
            EndReason::ThreefoldRepetition => {
                format!("同一局面第三次出现，循环裁决为和（{}）", rule.label_zh())
            }
            EndReason::FivefoldRepetition => {
                "同一非将非捉局面第五次出现，按天天象棋规则判和".into()
            }
            EndReason::RepetitionDraw => "双方均达到天天象棋规则的循环上限或责任相当，判和".into(),
            EndReason::SixtyMoveRule => {
                "连续 60 回合无吃子（每方超过 10 次的将军及对应应将不计）".into()
            }
            EndReason::TianTianMoveLimit => {
                "总步数达到 400 步（200 回合），按天天象棋规则判和".into()
            }
            EndReason::InsufficientMaterial => "双方均无车、马、炮、兵，无法将死对手".into(),
            EndReason::MoveLimit => format!("达到安全步数上限 {}", self.config.game.max_plies),
            _ => reason.label_zh().to_string(),
        };
        self.finish_complete(result, reason, detail)
    }

    fn finish_special_draw(&mut self, reason: EndReason, detail: String) -> GameOutcome {
        self.finish_complete(GameResult::Draw, reason, detail)
    }

    /// 按配置写出全部选定格式，返回实际写出的文件列表与所在目录。
    /// 红胜、黑胜、和棋分别写入用户配置的独立文件夹。
    fn write_records(
        &self,
        result: GameResult,
        reason: EndReason,
        detail: &str,
    ) -> (Vec<String>, Option<String>) {
        let directory = match result {
            GameResult::RedWin => self.config.record_dirs.red_win.clone(),
            GameResult::BlackWin => self.config.record_dirs.black_win.clone(),
            GameResult::Draw => self.config.record_dirs.draw.clone(),
        };
        if let Err(error) = fs::create_dir_all(&directory) {
            self.log(
                "error",
                format!("无法创建棋谱目录 {}：{error}", directory.display()),
            );
            return (Vec::new(), None);
        }
        let now = Local::now();
        let result_part = result.pgn().replace('/', "-");
        let stem = format!(
            "{}_{}_g{:03}_{}_vs_{}_{}",
            now.format("%Y%m%d-%H%M%S"),
            sanitize_component(&self.config.variant),
            self.game.number,
            sanitize_component(&self.game.red_id),
            sanitize_component(&self.game.black_id),
            result_part
        );
        let move_limit = self.config.game.move_time_sec;
        let time_control = format!(
            "{}s+{}s/move; move_time={}; ponder={}",
            self.config.game.game_time_sec,
            self.config.game.increment_sec,
            if move_limit == 0 {
                "unlimited".to_string()
            } else {
                format!("{move_limit}s")
            },
            if self.config.game.ponder { "on" } else { "off" }
        );
        let meta = RecordMeta {
            event: "机斗引擎对战".into(),
            site: "本地 · 机斗".into(),
            date: now.format("%Y.%m.%d").to_string(),
            round: self.game.round,
            game_number: self.game.number,
            red: self.profiles[Color::Red.index()].name.clone(),
            black: self.profiles[Color::Black.index()].name.clone(),
            result: result.pgn().to_string(),
            termination: reason.label_zh().to_string(),
            termination_code: reason.code().to_string(),
            detail: detail.to_string(),
            rule: format!(
                "{} ({})",
                self.config.game.rule.label_zh(),
                self.config.game.rule.code()
            ),
            initial_fen: self.initial_fen.clone(),
            time_control,
            red_time_ms: self.clocks[0],
            black_time_ms: self.clocks[1],
            event_software: format!("{SOFTWARE_NAME} {SOFTWARE_VERSION} · enginepk"),
            evaluations: self.evaluations.values().cloned().collect(),
        };
        let mut written = Vec::new();
        for format in &self.config.game.record_formats {
            let path = unique_record_path(&directory, &stem, format.extension());
            let view = GameView {
                initial: &self.initial_position,
                positions: &self.positions,
                moves: &self.moves,
            };
            let text = self.variant.render_record(*format, &meta, view);
            match fs::write(&path, text) {
                Ok(()) => written.push(path.to_string_lossy().into_owned()),
                Err(error) => {
                    self.log("error", format!("棋谱写入失败 {}：{error}", path.display()));
                }
            }
        }
        let record_dir = written
            .first()
            .and_then(|path| Path::new(path).parent())
            .map(|path| path.to_string_lossy().into_owned());
        (written, record_dir)
    }

    fn game_outcome_from_wait_error(&mut self, side: Color, error: WaitError) -> GameOutcome {
        match error {
            WaitError::Stopped => self.abort_outcome(),
            WaitError::Closed(closed_side) => self.finish_forfeit(
                closed_side,
                EndReason::EngineError,
                format!("{}引擎进程意外退出", self.profile_name(closed_side)),
            ),
            WaitError::Timeout => self.finish_forfeit(
                side,
                EndReason::EngineError,
                format!("{}停止后台思考超时", self.profile_name(side)),
            ),
        }
    }

    fn play(&mut self) -> GameOutcome {
        self.emit_status(MatchState::Running, "双方引擎已就绪，开始对局");
        loop {
            if self.poll_controls().is_some() {
                return self.abort_outcome();
            }
            if let Err(error) = self.enter_pause_if_requested() {
                return match error {
                    WaitError::Timeout => self.finish_forfeit(
                        Color::Red,
                        EndReason::EngineError,
                        "暂停等待异常".into(),
                    ),
                    other => self.game_outcome_from_wait_error(Color::Red, other),
                };
            }
            if self.poll_controls().is_some() {
                return self.abort_outcome();
            }

            // 自定义起始局面若已经终局（残局/将死测试），不必再让引擎搜索。
            let opening_view = GameView {
                initial: &self.initial_position,
                positions: &self.positions,
                moves: &self.moves,
            };
            if let Some(verdict) = self.variant.judge(opening_view, self.config.game.rule) {
                return self.finish_verdict(verdict);
            }

            let side = self
                .variant
                .side_to_move(self.positions.last().expect("存在局面"));
            let idx = side.index();
            let serial = self.serial_for(side);
            let last_move_text = self.move_texts.last().cloned();
            let mut by_ponderhit = false;
            let mut early_best: Option<BestMove> = None;
            let mut turn_start = Instant::now();

            if self.search_modes[idx] == SearchMode::Ponder {
                let prediction = self.pending_ponder_prediction[idx].take();
                let early = self.early_ponder_best[idx].take();
                if prediction.as_deref() == last_move_text.as_deref() {
                    if let Some(best) = early {
                        // 引擎在后台思考时已提前算出 bestmove 并变为空闲，
                        // 不能再发 ponderhit（它没有搜索可继续）；预测命中
                        // 就直接采用该结果，轮到己方时几乎不耗时钟。
                        self.search_modes[idx] = SearchMode::Active;
                        early_best = Some(best);
                        self.log(
                            "debug",
                            format!(
                                "采用 {} 在 pondering 中提前返回的 bestmove",
                                self.profile_name(side)
                            ),
                        );
                    } else {
                        let time_before_send = Instant::now();
                        if let Err(error) = self.send_line(side, "ponderhit") {
                            return self.finish_forfeit(
                                side,
                                EndReason::EngineError,
                                format!("发送 ponderhit 失败：{error}"),
                            );
                        }
                        self.search_modes[idx] = SearchMode::Active;
                        by_ponderhit = true;
                        turn_start = time_before_send;
                    }
                } else {
                    // 预测错误：如果引擎已经提前返回并空闲，就没有旧搜索
                    // 需要停止，也没有第二条 bestmove 可等。
                    if early.is_none() {
                        if let Err(error) = self.send_line(side, "stop") {
                            return self.finish_forfeit(
                                side,
                                EndReason::EngineError,
                                format!("停止错误预测的后台思考失败：{error}"),
                            );
                        }
                        match self.wait_stale_bestmove(side) {
                            Ok(()) => {}
                            Err(error) => return self.game_outcome_from_wait_error(side, error),
                        }
                    }
                    self.search_modes[idx] = SearchMode::Idle;
                    if let Err(error) = self.enter_pause_if_requested() {
                        return match error {
                            WaitError::Timeout => self.finish_forfeit(
                                side,
                                EndReason::EngineError,
                                "暂停等待异常".into(),
                            ),
                            other => self.game_outcome_from_wait_error(side, other),
                        };
                    }
                }
            }

            if !by_ponderhit && early_best.is_none() {
                turn_start = Instant::now();
                if let Err(error) = self.start_search(side, serial, false, &[]) {
                    return self.finish_forfeit(
                        side,
                        EndReason::EngineError,
                        format!("发送 go 失败：{error}"),
                    );
                }
            }

            let remaining_before = self.clocks[idx];
            let move_limit = self.config.game.move_time_ms();
            let budget = match move_limit {
                Some(limit) => remaining_before.min(limit),
                None => remaining_before,
            };
            let ply = self.moves.len() as u32 + 1;
            let move_number = ply.div_ceil(2);
            self.emit(MatchEvent::TurnStart {
                game: self.game.number,
                ply,
                move_number,
                side,
                remaining_ms: remaining_before,
                move_time_ms: move_limit,
                budget_ms: budget,
                ponderhit: by_ponderhit,
            });
            if budget == 0 {
                let _ = self.send_line(side, "stop");
                let detail = format!("{}局时已用尽", self.profile_name(side));
                return self.finish_forfeit(side, EndReason::TimeForfeit, detail);
            }

            let active_result = if let Some(best) = early_best {
                ActiveResult::Best(best)
            } else {
                self.wait_active(side, turn_start, budget)
            };
            match active_result {
                ActiveResult::Stopped => return self.abort_outcome(),
                ActiveResult::EngineFailed {
                    side: failed,
                    detail,
                } => {
                    return self.finish_forfeit(failed, EndReason::EngineError, detail);
                }
                ActiveResult::Timeout => {
                    let _ = self.send_line(side, "stop");
                    let detail = self.time_forfeit_detail(remaining_before, budget, move_limit);
                    return self.finish_forfeit(side, EndReason::TimeForfeit, detail);
                }
                ActiveResult::Best(best) => {
                    let elapsed_ms = turn_start.elapsed().as_millis().min(u64::MAX as u128) as u64;
                    if elapsed_ms > budget.saturating_add(IO_GRACE_MS) {
                        let _ = self.send_line(side, "stop");
                        let detail = self.time_forfeit_detail(remaining_before, budget, move_limit);
                        return self.finish_forfeit(side, EndReason::TimeForfeit, detail);
                    }
                    let raw_move = best.mv.clone().unwrap_or_default();
                    let current = self.positions.last().expect("局面存在");
                    let parsed = match self.variant.parse_move(current, &raw_move) {
                        Ok(mv) => mv,
                        Err(error) => {
                            let name = self.profile_name(side);
                            return self.finish_forfeit(
                                side,
                                EndReason::IllegalMove,
                                format!(
                                    "{}返回非法着法 '{}'（{}）",
                                    name,
                                    raw_move,
                                    error.lines().next().unwrap_or("无法解析")
                                ),
                            );
                        }
                    };
                    let applied = match self.variant.apply_move(current, &parsed) {
                        Ok(applied) => applied,
                        Err(error) => {
                            return self.finish_forfeit(
                                side,
                                EndReason::IllegalMove,
                                format!("应用着法失败：{error}"),
                            );
                        }
                    };
                    let move_text = self.variant.move_text(current, &parsed);
                    // “若犯规则强行变招”：先在未提交的临时轨迹上裁决；若这一着
                    // 会构成循环违例判负（长将 / 长捉 / 循环违例），则拒绝该着、
                    // 把它加入禁用列表，并让同一方通过 searchmoves 另选合法着法。
                    if self.config.game.force_change_move {
                        let mut trial_positions = self.positions.clone();
                        trial_positions.push(applied.position.clone());
                        let mut trial_moves = self.moves.clone();
                        trial_moves.push(parsed.clone());
                        let trial_verdict = {
                            let view = GameView {
                                initial: &self.initial_position,
                                positions: &trial_positions,
                                moves: &trial_moves,
                            };
                            self.variant.judge(view, self.config.game.rule)
                        };
                        let violation_reason = match trial_verdict {
                            Some(Verdict::Win { reason, .. })
                                if matches!(
                                    reason,
                                    EndReason::PerpetualCheck
                                        | EndReason::PerpetualChase
                                        | EndReason::CycleViolation
                                ) =>
                            {
                                Some(reason)
                            }
                            _ => None,
                        };
                        if let Some(reason) = violation_reason {
                            if !self.force_change_banned[idx].contains(&move_text) {
                                self.force_change_banned[idx].push(move_text.clone());
                                let has_alternative =
                                    self.variant.legal_moves(current).iter().any(|mv| {
                                        !self.force_change_banned[idx]
                                            .contains(&self.variant.move_text(current, mv))
                                    });
                                if has_alternative {
                                    // 被拒绝的搜索也消耗时间（但不加秒，也不算一步）。
                                    let charged = elapsed_ms.min(remaining_before);
                                    self.clocks[idx] = remaining_before.saturating_sub(charged);
                                    self.log(
                                        "warn",
                                        format!(
                                            "{}循环违例（{}），按“若犯规则强行变招”拒绝着法 {}，要求另选合法着法",
                                            self.profile_name(side),
                                            reason.label_zh(),
                                            move_text
                                        ),
                                    );
                                    self.search_modes[idx] = SearchMode::Idle;
                                    continue;
                                }
                            }
                        }
                    }
                    // 只在“预算 + 通信宽限”内接收；实际用时照常扣除，但不扣成负数。
                    let charged_ms = elapsed_ms.min(remaining_before);
                    let new_remaining = remaining_before
                        .saturating_sub(charged_ms)
                        .saturating_add(self.config.game.increment_ms());
                    self.clocks[idx] = new_remaining;
                    self.positions.push(applied.position);
                    self.moves.push(parsed);
                    self.move_texts.push(move_text.clone());
                    self.search_modes[idx] = SearchMode::Idle;
                    let new_fen = self
                        .variant
                        .position_fen(self.positions.last().expect("新局存在"));
                    self.emit(MatchEvent::MovePlayed {
                        game: self.game.number,
                        ply,
                        move_number,
                        side,
                        uci: move_text,
                        notation: applied.notation.clone(),
                        fen: new_fen,
                        remaining_ms: new_remaining,
                        elapsed_ms,
                        captured: applied.captured,
                        check: applied.gives_check,
                        by_ponderhit,
                    });

                    let view = GameView {
                        initial: &self.initial_position,
                        positions: &self.positions,
                        moves: &self.moves,
                    };
                    if let Some(verdict) = self.variant.judge(view, self.config.game.rule) {
                        // “若犯规则强行变招”另一种情况：循环判负的是下一着要走的一方
                        // （例如一方连续长将、对方应将后形成第三次重复）。此时不判负，
                        // 而是禁止犯例方刚才走过的着法，让它在这一回合改走别的合法着。
                        if self.config.game.force_change_move {
                            if let Some(winner) = verdict.winner() {
                                let loser = winner.opposite();
                                let violation = matches!(
                                    verdict.reason(),
                                    EndReason::PerpetualCheck
                                        | EndReason::PerpetualChase
                                        | EndReason::CycleViolation
                                );
                                if violation && loser == side.opposite() {
                                    if let Some(last_text) = self
                                        .move_texts
                                        .len()
                                        .checked_sub(2)
                                        .map(|i| self.move_texts[i].clone())
                                    {
                                        if !self.force_change_banned[loser.index()]
                                            .contains(&last_text)
                                        {
                                            self.force_change_banned[loser.index()]
                                                .push(last_text.clone());
                                            let has_alternative = self
                                                .variant
                                                .legal_moves(
                                                    self.positions.last().expect("局面存在"),
                                                )
                                                .iter()
                                                .any(|mv| {
                                                    let current =
                                                        self.positions.last().expect("局面存在");
                                                    !self.force_change_banned[loser.index()]
                                                        .contains(
                                                            &self.variant.move_text(current, mv),
                                                        )
                                                });
                                            if has_alternative {
                                                self.log(
                                                    "warn",
                                                    format!(
                                                        "{}循环违例（{}），按“若犯规则强行变招”禁止其刚才的着法 {}，要求另选合法着法",
                                                        self.profile_name(loser),
                                                        verdict.reason().label_zh(),
                                                        last_text
                                                    ),
                                                );
                                                continue;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        return self.finish_verdict(verdict);
                    }
                    if self.config.game.force_change_move {
                        self.force_change_banned = [Vec::new(), Vec::new()];
                    }
                    if self.moves.len() as u32 >= self.config.game.max_plies {
                        return self.finish_special_draw(
                            EndReason::MoveLimit,
                            format!("达到安全步数上限 {}", self.config.game.max_plies),
                        );
                    }

                    if self.poll_controls().is_some() {
                        return self.abort_outcome();
                    }
                    if let Err(error) = self.enter_pause_if_requested() {
                        return match error {
                            WaitError::Timeout => self.finish_forfeit(
                                side,
                                EndReason::EngineError,
                                "暂停等待异常".into(),
                            ),
                            other => self.game_outcome_from_wait_error(side, other),
                        };
                    }
                    if self.poll_controls().is_some() {
                        return self.abort_outcome();
                    }
                    self.maybe_start_ponder(side, &best.ponder);
                }
            }
        }
    }
}

impl EnginePacket {
    fn kind_is_bestmove(&self) -> bool {
        matches!(self.kind, PacketKind::BestMove(_))
    }
}

/// 校验续下快照中的既有着法都能从该盘原始起始局面合法重放。
fn validate_partial_moves<V: Variant>(
    variant: &V,
    initial: &V::Position,
    moves: &[ResumeMove],
    game_number: u32,
) -> Result<(), String> {
    let mut current = initial.clone();
    for prior in moves {
        let mv = variant.parse_move(&current, &prior.uci).map_err(|error| {
            format!(
                "续下第 {} 盘的第 {} 步 '{}' 无法解析：{error}",
                game_number, prior.ply, prior.uci
            )
        })?;
        current = variant
            .apply_move(&current, &mv)
            .map_err(|error| {
                format!(
                    "续下第 {} 盘的第 {} 步 '{}' 无法应用：{error}",
                    game_number, prior.ply, prior.uci
                )
            })?
            .position;
    }
    Ok(())
}

fn play_one_game<V: Variant>(
    variant: &V,
    config: &ResolvedConfig,
    game: &ScheduledGame,
    event_tx: &Sender<MatchEvent>,
    control_rx: &Receiver<Control>,
    initial_position: V::Position,
    initial_fen: String,
    resume: Option<&PartialGameResume>,
    finished_before: u32,
) -> GameOutcome {
    let Some(red_profile) = config.engine(&game.red_id).cloned() else {
        return GameOutcome {
            result: None,
            record_paths: Vec::new(),
            aborted: false,
        };
    };
    let Some(black_profile) = config.engine(&game.black_id).cloned() else {
        return GameOutcome {
            result: None,
            record_paths: Vec::new(),
            aborted: false,
        };
    };
    let (packet_tx, packet_rx) = mpsc::channel();
    let base_serial = (game.number as u64 + 1) << 8;
    let serials = [base_serial | 1, base_serial | 2];
    let mut session = match GameSession::new(
        variant,
        config,
        game,
        event_tx,
        control_rx,
        packet_rx,
        [red_profile, black_profile],
        initial_position,
        initial_fen,
        serials,
        finished_before,
        resume,
    ) {
        Ok(session) => session,
        Err(error) => {
            let _ = event_tx.send(MatchEvent::Error {
                message: format!("无法恢复第 {} 盘的未完成棋谱：{error}", game.number),
                fatal: true,
            });
            return GameOutcome::aborted();
        }
    };
    if let Err(failure) = session.initialize_engines(&packet_tx) {
        drop(packet_tx);
        let outcome = match failure {
            InitFailure::Stopped => session.abort_outcome(),
            InitFailure::Failed { side, detail } => {
                session.log("error", detail.clone());
                session.finish_forfeit(side, EndReason::EngineError, detail)
            }
        };
        session.shutdown_engines();
        return outcome;
    }
    drop(packet_tx);
    let outcome = session.play();
    session.shutdown_engines();
    outcome
}

/// 一批已经准备好开局局面的比赛。批次内按顺序保留槽位，供并发执行后按
/// 赛程顺序提交成绩。
struct PreparedGame<V: Variant> {
    game: ScheduledGame,
    position: V::Position,
    game_fen: String,
    resume: Option<PartialGameResume>,
}

/// 执行一个批次：单盘时走原有顺序路径；多盘时每盘独立线程、独立引擎进程
/// 与独立控制通道，协调器把 Pause/Resume/Stop 广播给所有仍在运行的对局。
/// 返回值的下标与 `batch` 一一对应，调用方只按该顺序记分，避免完成顺序造成错乱。
fn play_game_batch<V: Variant>(
    variant: &V,
    config: &ResolvedConfig,
    batch: &[PreparedGame<V>],
    event_tx: &Sender<MatchEvent>,
    control_rx: &Receiver<Control>,
    finished_before: u32,
) -> Vec<GameOutcome> {
    if batch.len() <= 1 {
        return batch
            .iter()
            .map(|item| {
                play_one_game(
                    variant,
                    config,
                    &item.game,
                    event_tx,
                    control_rx,
                    item.position.clone(),
                    item.game_fen.clone(),
                    item.resume.as_ref(),
                    finished_before,
                )
            })
            .collect();
    }
    let (result_tx, result_rx) = mpsc::channel::<(usize, GameOutcome)>();
    let mut outcomes: Vec<Option<GameOutcome>> = (0..batch.len()).map(|_| None).collect();
    std::thread::scope(|scope| {
        let mut controls: Vec<Option<Sender<Control>>> = Vec::with_capacity(batch.len());
        for (index, item) in batch.iter().enumerate() {
            let (control_tx, worker_control_rx) = mpsc::channel::<Control>();
            controls.push(Some(control_tx));
            let result_tx = result_tx.clone();
            let worker_event_tx = event_tx.clone();
            let game = item.game.clone();
            let position = item.position.clone();
            let game_fen = item.game_fen.clone();
            let resume = item.resume.clone();
            scope.spawn(move || {
                let outcome = play_one_game(
                    variant,
                    config,
                    &game,
                    &worker_event_tx,
                    &worker_control_rx,
                    position,
                    game_fen,
                    resume.as_ref(),
                    finished_before,
                );
                let _ = result_tx.send((index, outcome));
            });
        }
        drop(result_tx);
        let mut finished_slots = 0usize;
        while finished_slots < batch.len() {
            // 暂停/继续/停止广播给本批所有仍在运行的对局；各盘独立处理自己的
            // 引擎状态，不会共用局面、走子或计时。
            loop {
                match control_rx.try_recv() {
                    Ok(control) => {
                        for sender in controls.iter().flatten() {
                            let _ = sender.send(control);
                        }
                    }
                    Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
                }
            }
            match result_rx.recv_timeout(Duration::from_millis(20)) {
                Ok((index, outcome)) => {
                    if let Some(slot) = outcomes.get_mut(index) {
                        *slot = Some(outcome);
                    }
                    if let Some(sender) = controls.get_mut(index) {
                        sender.take();
                    }
                    finished_slots += 1;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    outcomes
        .into_iter()
        .map(|outcome| {
            outcome.unwrap_or_else(|| GameOutcome {
                result: None,
                record_paths: Vec::new(),
                aborted: true,
            })
        })
        .collect()
}

fn emit_between_games_status(
    event_tx: &Sender<MatchEvent>,
    state: MatchState,
    game: Option<u32>,
    finished_games: u32,
    total_games: u32,
    message: &str,
) {
    let _ = event_tx.send(MatchEvent::Status {
        state,
        game,
        finished_games,
        total_games,
        message: message.to_string(),
    });
}

/// 在下一盘开始前消费控制消息；Pause 会停在这里直到 Resume/Stop。
fn gate_between_games(
    event_tx: &Sender<MatchEvent>,
    control_rx: &Receiver<Control>,
    next_game: u32,
    finished_games: u32,
    total_games: u32,
) -> bool {
    let mut paused = false;
    loop {
        loop {
            match control_rx.try_recv() {
                Ok(Control::Pause) => {
                    if !paused {
                        paused = true;
                        emit_between_games_status(
                            event_tx,
                            MatchState::Paused,
                            Some(next_game),
                            finished_games,
                            total_games,
                            "对局已暂停；点“继续”开始下一盘",
                        );
                    }
                }
                Ok(Control::Resume) => {
                    if paused {
                        paused = false;
                        emit_between_games_status(
                            event_tx,
                            MatchState::Running,
                            Some(next_game),
                            finished_games,
                            total_games,
                            "继续对局",
                        );
                    }
                }
                Ok(Control::Stop) => return true,
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }
        if !paused {
            return false;
        }
        match control_rx.recv() {
            Ok(Control::Resume) => {
                paused = false;
                emit_between_games_status(
                    event_tx,
                    MatchState::Running,
                    Some(next_game),
                    finished_games,
                    total_games,
                    "继续对局",
                );
            }
            Ok(Control::Stop) => return true,
            Ok(Control::Pause) => {}
            Err(_) => return false,
        }
    }
}

/// 运行一场（总盘数为 N 的）对战。`event_tx` 输出稳定 JSONL 事件，`control_rx` 接收暂停/继续/停止。
pub fn run_match<V: Variant>(
    variant: &V,
    config: &ResolvedConfig,
    event_tx: Sender<MatchEvent>,
    control_rx: Receiver<Control>,
) -> Result<MatchSummary, String> {
    run_match_with_resume(variant, config, event_tx, control_rx, None)
}

/// 与 [`run_match`] 相同，但可以从上次中断的地方继续：`resume` 给出已完成盘次的
/// 累计成绩，调度器跳过这些盘次，只下剩余的盘，并把累计值带入后续事件与总结。
pub fn run_match_with_resume<V: Variant>(
    variant: &V,
    config: &ResolvedConfig,
    event_tx: Sender<MatchEvent>,
    control_rx: Receiver<Control>,
    resume: Option<&ResumeState>,
) -> Result<MatchSummary, String> {
    if config.variant != variant.id() {
        return Err(format!(
            "配置棋种 '{}' 与运行器棋种 '{}' 不一致",
            config.variant,
            variant.id()
        ));
    }
    let schedule = config.schedule()?;
    let selected_engines = config.selected_engines();
    if selected_engines.len() < 2 {
        return Err("至少选择两个引擎才能开始对战".into());
    }
    let total_games = config.game.total_games;
    let skip_games = resume.map(|state| state.finished_games).unwrap_or(0);
    if let Some(state) = resume {
        state.validate(total_games)?;
        if state.finished_games >= total_games {
            return Err(format!(
                "没有剩余对局可继续：已完成 {} / {} 盘",
                state.finished_games, total_games
            ));
        }
    }
    // 开局库/随机开局的路径与配置必须在真正开始前检查，避免下到一半才失败。
    config.game.opening.validate()?;
    let base_position = match config.game.initial_fen.as_deref() {
        Some(fen) => variant.parse_fen(fen)?,
        None => variant.initial_position(),
    };
    let base_fen = variant.position_fen(&base_position);
    if config.game.opening.mode == crate::opening::OpeningMode::Book {
        if let Some(raw) = config.game.opening.book_path.as_deref() {
            let path = Path::new(raw.trim());
            let resolved = if path.is_absolute() {
                path.to_path_buf()
            } else {
                config.base_dir.join(path)
            };
            crate::opening::load_book(&resolved, &base_fen)?;
        }
    }
    let started = Instant::now();
    let schedule_summary: Vec<ScheduledSummary> = schedule
        .iter()
        .map(|game| ScheduledSummary {
            game: game.number,
            round: game.round,
            red: config
                .engine(&game.red_id)
                .map(|e| e.name.clone())
                .unwrap_or_default(),
            black: config
                .engine(&game.black_id)
                .map(|e| e.name.clone())
                .unwrap_or_default(),
        })
        .collect();
    let time_control = TimeControlBrief {
        game_time_ms: config.game.game_time_ms(),
        increment_ms: config.game.increment_ms(),
        move_time_ms: config.game.move_time_ms(),
        ponder: config.game.ponder,
    };
    let _ = event_tx.send(MatchEvent::MatchStart {
        software: SOFTWARE_NAME.to_string(),
        version: SOFTWARE_VERSION.to_string(),
        variant: variant.id().to_string(),
        rule: config.game.rule,
        total_games,
        time_control: time_control.clone(),
        engines: selected_engines.iter().map(|e| e.brief()).collect(),
        schedule: schedule_summary,
    });
    emit_between_games_status(
        &event_tx,
        MatchState::Initializing,
        Some(skip_games.saturating_add(1)),
        skip_games,
        total_games,
        "正在准备引擎…",
    );

    let mut scorebook = ScoreBook::new(&selected_engines);
    let mut game_results: Vec<GameRecord> = Vec::new();
    let mut summary = MatchSummary {
        total_games,
        ..Default::default()
    };
    let mut finished_games = 0u32;
    if let Some(state) = resume {
        // 续赛：把已完成盘次的累计成绩接上。
        finished_games = state.finished_games;
        summary.finished_games = state.finished_games;
        summary.decided = state.decided;
        summary.draws = state.draws;
        summary.red_wins = state.red_wins;
        summary.black_wins = state.black_wins;
        summary.records = state.records.clone();
        summary.elapsed_ms = state.elapsed_ms;
        scorebook.restore(&state.scoreboard);
        game_results = state.results.clone();
    }
    let base_elapsed_ms = summary.elapsed_ms;
    let mut aborted = false;
    let mut stop_reason = "stop";
    let confidence = config.game.confidence;
    let sprt_config = config.game.sprt.clone();

    // 并行盘数：按完整批次同时运行（1 = 传统顺序单盘）。批次里每盘有独立
    // 引擎进程、控制通道与序列号；协调器等整批结束后才按赛程顺序提交成绩。
    let parallel_games = config.game.parallel_games.clamp(1, 8) as usize;
    let pending_games: Vec<&ScheduledGame> = schedule
        .iter()
        .filter(|game| game.number > skip_games)
        .collect();
    let partial_by_game: HashMap<u32, PartialGameResume> = resume
        .map(|state| {
            state
                .partial_games
                .iter()
                .cloned()
                .map(|partial| (partial.game, partial))
                .collect()
        })
        .unwrap_or_default();
    let mut cursor = 0usize;
    while cursor < pending_games.len() {
        let batch_end = (cursor + parallel_games).min(pending_games.len());
        if gate_between_games(
            &event_tx,
            &control_rx,
            pending_games[cursor].number,
            finished_games,
            total_games,
        ) {
            aborted = true;
            break;
        }
        // 先为整批准备好开局与开局标签，任何一个失败都不会留下半启动的盘。
        let mut prepared: Vec<PreparedGame<V>> = Vec::new();
        let mut opening_labels: Vec<Option<String>> = Vec::new();
        let mut prepare_failed = false;
        // 同一并行批次的所有对局共用批首盘号来抽取开局：开局库选中同一个
        // 起始局面，随机开局使用同一随机种子生成完全相同的开局。
        let batch_seed_game = pending_games[cursor].number;
        for game in &pending_games[cursor..batch_end] {
            let resume_partial = partial_by_game.get(&game.number).cloned();
            let (game_fen, opening_label, game_position, resume) = if let Some(partial) =
                resume_partial
            {
                // 续下：使用保存的原始起始局面和已有着法，从当前盘面、剩余
                // 时间与评估继续；不再重新抽开局或从头重下。
                let initial_fen = partial.initial_fen.trim().to_string();
                let start_position = match variant.parse_fen(&initial_fen) {
                    Ok(position) => position,
                    Err(error) => {
                        aborted = true;
                        stop_reason = "opening";
                        let _ = event_tx.send(MatchEvent::Error {
                            message: format!(
                                "无法恢复第 {} 盘未完成棋谱的起始局面：{error}",
                                game.number
                            ),
                            fatal: true,
                        });
                        prepare_failed = true;
                        break;
                    }
                };
                if let Err(error) =
                    validate_partial_moves(variant, &start_position, &partial.moves, game.number)
                {
                    aborted = true;
                    stop_reason = "opening";
                    let _ = event_tx.send(MatchEvent::Error {
                        message: error,
                        fatal: true,
                    });
                    prepare_failed = true;
                    break;
                }
                (initial_fen, None, start_position, Some(partial))
            } else {
                let (game_fen, opening_label) = match crate::opening::prepare_opening_with_seed_game(
                    &config.game.opening,
                    &config.base_dir,
                    &base_fen,
                    game.number,
                    batch_seed_game,
                ) {
                    Ok(value) => value,
                    Err(error) => {
                        aborted = true;
                        stop_reason = "opening";
                        let _ = event_tx.send(MatchEvent::Error {
                            message: format!("无法准备第 {} 盘开局：{error}", game.number),
                            fatal: true,
                        });
                        prepare_failed = true;
                        break;
                    }
                };
                let game_position = match variant.parse_fen(&game_fen) {
                    Ok(position) => position,
                    Err(error) => {
                        aborted = true;
                        stop_reason = "opening";
                        let _ = event_tx.send(MatchEvent::Error {
                            message: format!("第 {} 盘开局局面无效：{error}", game.number),
                            fatal: true,
                        });
                        prepare_failed = true;
                        break;
                    }
                };
                (game_fen, opening_label, game_position, None)
            };
            prepared.push(PreparedGame {
                game: (*game).clone(),
                position: game_position,
                game_fen,
                resume,
            });
            opening_labels.push(opening_label);
        }
        if prepare_failed || prepared.is_empty() {
            break;
        }
        for (item, opening_label) in prepared.iter().zip(opening_labels.into_iter()) {
            let red = config.engine(&item.game.red_id).expect("schedule 已校验");
            let black = config.engine(&item.game.black_id).expect("schedule 已校验");
            let _ = event_tx.send(MatchEvent::GameStart {
                game: item.game.number,
                total_games,
                round: item.game.round,
                red: red.brief(),
                black: black.brief(),
                rule: config.game.rule,
                initial_fen: item.game_fen.clone(),
                opening: opening_label,
                time_control,
                resume_moves: item
                    .resume
                    .as_ref()
                    .map(|resume| resume.moves.clone())
                    .unwrap_or_default(),
                resume_evaluations: item
                    .resume
                    .as_ref()
                    .map(|resume| resume.evaluations.clone())
                    .unwrap_or_default(),
                resume_clocks_ms: item.resume.as_ref().map(|resume| resume.clocks_ms),
            });
        }
        let outcomes = play_game_batch(
            variant,
            config,
            &prepared,
            &event_tx,
            &control_rx,
            finished_games,
        );
        let mut sprt_decision = None;
        let mut sprt_llr = None;
        for (item, outcome) in prepared.iter().zip(outcomes.into_iter()) {
            if outcome.aborted || outcome.result.is_none() {
                aborted = true;
                break;
            }
            let Some(result) = outcome.result else {
                aborted = true;
                break;
            };
            let game = &item.game;
            finished_games += 1;
            summary.decided += u32::from(result != GameResult::Draw);
            summary.draws += u32::from(result == GameResult::Draw);
            summary.red_wins += u32::from(result == GameResult::RedWin);
            summary.black_wins += u32::from(result == GameResult::BlackWin);
            scorebook.record(game, result);
            game_results.push(GameRecord {
                red_id: game.red_id.clone(),
                black_id: game.black_id.clone(),
                result,
            });
            summary.records.extend(outcome.record_paths);
            let stats =
                stats::compute_stats(&scorebook.rows, &game_results, confidence, &sprt_config);
            let _ = event_tx.send(MatchEvent::Progress {
                finished_games,
                total_games,
                decided: summary.decided,
                draws: summary.draws,
                red_wins: summary.red_wins,
                black_wins: summary.black_wins,
                scoreboard: scorebook.rows.clone(),
                stats: Some(stats.clone()),
            });
            // SPRT 只对恰好两个引擎生效。并行批次在整批成绩按顺序提交后判定，
            // 不做半批丢弃，避免棋盘上已经完赛的结果却不计入积分/续赛状态。
            if let Some(sprt) = stats.sprt.as_ref() {
                if sprt.enabled && sprt.decision != crate::stats::SprtDecision::Continue {
                    sprt_decision = Some(sprt.decision);
                    sprt_llr = Some(sprt.llr);
                }
            }
        }
        if aborted {
            break;
        }
        cursor = batch_end;
        if let Some(decision) = sprt_decision {
            summary.sprt_decision = Some(decision);
            summary.sprt_llr = sprt_llr;
            stop_reason = "sprt";
            break;
        }
    }

    summary.finished_games = finished_games;
    summary.aborted = aborted;
    summary.sprt_stopped = stop_reason == "sprt";
    summary.scoreboard = scorebook.rows;
    summary.stats = Some(stats::compute_stats(
        &summary.scoreboard,
        &game_results,
        confidence,
        &sprt_config,
    ));
    summary.elapsed_ms =
        base_elapsed_ms.saturating_add(started.elapsed().as_millis().min(u64::MAX as u128) as u64);
    if stop_reason == "sprt" {
        let _ = event_tx.send(MatchEvent::Status {
            state: MatchState::Finished,
            game: None,
            finished_games,
            total_games,
            message: format!(
                "SPRT 已得出结论（{}），在第 {} 盘提前结束",
                summary
                    .sprt_decision
                    .map(|d| d.label_zh())
                    .unwrap_or("停止"),
                finished_games
            ),
        });
    } else if aborted {
        let _ = event_tx.send(MatchEvent::Status {
            state: MatchState::Stopping,
            game: None,
            finished_games,
            total_games,
            message: "对战已停止".into(),
        });
    } else {
        let _ = event_tx.send(MatchEvent::Status {
            state: MatchState::Finished,
            game: None,
            finished_games,
            total_games,
            message: format!(
                "全部 {} 盘结束：{} 盘分胜负，{} 盘和棋",
                finished_games, summary.decided, summary.draws
            ),
        });
    }
    let _ = event_tx.send(MatchEvent::MatchEnd {
        total_games,
        finished_games,
        decided: summary.decided,
        draws: summary.draws,
        red_wins: summary.red_wins,
        black_wins: summary.black_wins,
        aborted,
        records: summary.records.clone(),
        scoreboard: summary.scoreboard.clone(),
        elapsed_ms: summary.elapsed_ms,
        stats: summary.stats.clone(),
    });
    Ok(summary)
}

/// 把规则层 `Verdict` 的 reason 当作平局原因时的辅助判断。
#[allow(dead_code)]
pub fn rule_reason_is_draw(reason: EndReason) -> bool {
    reason.is_draw()
}

#[allow(dead_code)]
fn _assert_rule_copy(_: RuleSet) {}
