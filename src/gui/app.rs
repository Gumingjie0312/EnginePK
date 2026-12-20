//! 窗口主体。所有对局逻辑在 `enginepk` CLI 中；这里只负责配置编辑、子进程管理与事件画布。

use super::platform::pick_engine_executable;
use super::theme;

#[path = "modules.rs"]
mod modules;
use crate::cloud::{self, CloudResult, CloudStatus};
use crate::config::{sync_rule_options, AppConfig, EngineConfig, ModuleZone};
use crate::engine::{EngineInfo, EngineOption, OptionType};
use crate::events::{EngineBrief, GameResult, MatchEvent, MatchState, ScoreRow};
use crate::i18n;
use crate::import::{self, ImportedPosition};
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
    Records,
    Board,
    Theme,
    Modules,
    System,
}

impl MenuKind {
    const ALL: [MenuKind; 7] = [
        MenuKind::Engines,
        MenuKind::Match,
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
}

#[derive(Default)]
struct ThoughtState {
    lines: Vec<ThoughtLine>,
    mode: EngineMode,
    last_depth: Option<u32>,
    last_score: Option<String>,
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
    notation: String,
    check: bool,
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
    error: Option<String>,
}

impl Default for AddForm {
    fn default() -> Self {
        Self {
            open: false,
            name: String::new(),
            path: String::new(),
            args: String::new(),
            error: None,
        }
    }
}

struct RunningRun {
    id: u64,
    child: Child,
    stdin: Option<ChildStdin>,
    snapshot: PathBuf,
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
            .size(13.5)
            .strong()
            .color(theme::p().on_accent),
    )
    .fill(theme::p().jade)
    .stroke(Stroke::NONE)
    .corner_radius(9.0)
    .min_size(Vec2::new(width, 36.0))
}

fn secondary_button(text: &str, width: f32) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.to_string())
            .size(13.0)
            .color(theme::p().text),
    )
    .fill(theme::p().card_alt)
    .stroke(Stroke::new(1.0_f32, theme::p().border_hi))
    .corner_radius(9.0)
    .min_size(Vec2::new(width, 34.0))
}

fn danger_button(text: &str, width: f32) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(text.to_string())
            .size(13.0)
            .color(theme::p().red_soft),
    )
    .fill(theme::p().red_dim)
    .stroke(Stroke::new(1.0_f32, theme::p().red_soft))
    .corner_radius(9.0)
    .min_size(Vec2::new(width, 34.0))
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

pub struct GuiApp {
    ctx: egui::Context,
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
    board_mode: BoardMode,
    edit_piece: Option<Piece>,
    edit_erase: bool,
    board_message: Option<String>,
    cloud_results: Vec<CloudResult>,
    cloud_status: String,
    cloud_running: bool,
    cloud_query_id: u64,
    sleep_guard: super::sleep::SleepGuard,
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
        let config_path = if exe_config.is_file() {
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
        let mut app = Self {
            ctx: cc.egui_ctx.clone(),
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
            board_mode: BoardMode::Play,
            edit_piece: Some(Piece::new(Color::Red, PieceKind::Horse)),
            edit_erase: false,
            board_message: None,
            cloud_results: Vec::new(),
            cloud_status: "尚未查询云库".into(),
            cloud_running: false,
            cloud_query_id: 0,
            sleep_guard: super::sleep::SleepGuard::default(),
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
                    .arg("15");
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
                    if self.auto_name_ids.remove(&engine_id) {
                        engine.name = info.name.clone();
                    }
                    self.dirty = true;
                    let mut notice_text = format!(
                        "已识别引擎「{}」：{} 项 UCI 选项。展开引擎参数即可调整。",
                        info.name,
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
        let name = if form.name.trim().is_empty() {
            stem.clone()
        } else {
            form.name.trim().to_string()
        };
        let id = unique_engine_id(&stem, &self.config.engines);
        let args = split_args(&form.args);
        self.config.engines.push(EngineConfig {
            id: id.clone(),
            name,
            path: path.to_string_lossy().into_owned(),
            args,
            protocol: "uci".into(),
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
        self.auto_name_ids.insert(id.clone());
        self.add_form = AddForm::default();
        self.dirty = true;
        self.set_notice("已添加引擎，正在调用命令行探测 UCI 选项…", false);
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

    fn apply_event(&mut self, event: MatchEvent) {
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
                    self.thoughts[0].mode = EngineMode::Idle;
                    self.thoughts[1].mode = EngineMode::Idle;
                }
                if matches!(next, Phase::Stopping | Phase::Finished) {
                    self.pause_requested_ui = false;
                    for thought in &mut self.thoughts {
                        thought.mode = EngineMode::Idle;
                    }
                }
                self.phase = next;
                self.status_message = message;
                if let Some(game) = game {
                    self.current_game = Some(game);
                }
                self.finished_games = finished_games;
                self.total_games = total_games;
            }
            MatchEvent::MatchStart {
                total_games,
                rule,
                time_control,
                ..
            } => {
                self.total_games = total_games;
                self.finished_games = 0;
                self.decided = 0;
                self.draws = 0;
                self.red_wins = 0;
                self.black_wins = 0;
                self.history.clear();
                self.records.clear();
                self.scoreboard.clear();
                self.current_game = None;
                self.thoughts = [ThoughtState::default(), ThoughtState::default()];
                self.last_moves.clear();
                self.clocks = [time_control.game_time_ms; 2];
                self.clock_anchor = None;
                self.config.game.rule = rule;
            }
            MatchEvent::GameStart {
                game,
                total_games,
                round,
                red,
                black,
                initial_fen,
                time_control,
                ..
            } => {
                self.current_game = Some(game);
                self.total_games = total_games;
                self.round = round;
                self.current_red = Some(red);
                self.current_black = Some(black);
                self.thoughts = [ThoughtState::default(), ThoughtState::default()];
                self.last_moves.clear();
                self.clocks = [time_control.game_time_ms; 2];
                self.clock_anchor = None;
                self.sync_board_from_fen(&initial_fen, None, true);
            }
            MatchEvent::EngineReady { .. } => {}
            MatchEvent::TurnStart {
                side, remaining_ms, ..
            } => {
                self.thoughts[side.index()].mode = EngineMode::Searching;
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
                ..
            } => {
                let thought = &mut self.thoughts[side.index()];
                thought.mode = if pondering {
                    EngineMode::Pondering
                } else {
                    EngineMode::Searching
                };
                if let Some(info) = info {
                    if let Some(depth) = info.depth {
                        thought.last_depth = Some(depth);
                    }
                    if let Some(score) = info.score {
                        thought.last_score = Some(friendly_score(&score));
                    }
                }
                if thought.lines.len() >= THOUGHT_LIMIT {
                    thought.lines.remove(0);
                }
                let text = if summary.trim().is_empty() {
                    raw
                } else {
                    summary
                };
                thought.lines.push(ThoughtLine { text, pondering });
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
                self.thoughts[side.index()].mode = EngineMode::Idle;
                self.clocks[side.index()] = remaining_ms;
                self.clock_anchor = None;
                self.last_moves.push(MoveChip {
                    ply,
                    side,
                    notation,
                    check,
                });
                if self.last_moves.len() > 120 {
                    self.last_moves.remove(0);
                }
                self.sync_board_from_fen(&fen, Some(&uci), false);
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
                self.thoughts[0].mode = EngineMode::Idle;
                self.thoughts[1].mode = EngineMode::Idle;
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
                self.history.push(HistoryRow {
                    game,
                    red,
                    black,
                    result,
                    reason_label: label,
                    detail,
                    plies,
                    record_paths,
                    record_dir,
                });
            }
            MatchEvent::Progress {
                finished_games,
                total_games,
                decided,
                draws,
                red_wins,
                black_wins,
                scoreboard,
            } => {
                self.finished_games = finished_games;
                self.total_games = total_games;
                self.decided = decided;
                self.draws = draws;
                self.red_wins = red_wins;
                self.black_wins = black_wins;
                self.scoreboard = scoreboard;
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
                self.pause_requested_ui = false;
                self.clock_anchor = None;
                self.thoughts[0].mode = EngineMode::Idle;
                self.thoughts[1].mode = EngineMode::Idle;
                if aborted {
                    self.phase = Phase::Idle;
                    self.set_notice("对战已停止；已经完成的对局棋谱仍保存在棋谱目录。", false);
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
            }
            MatchEvent::Error { message, fatal } => {
                self.set_notice(
                    format!("{}{}", if fatal { "致命错误：" } else { "" }, message),
                    true,
                );
            }
        }
    }

    fn poll_workers(&mut self, ctx: &egui::Context) {
        while let Ok(message) = self.worker_rx.try_recv() {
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
            }
        }
        // 每帧给引擎输出线程一个重绘机会；UI 不阻塞等对局。
        if self.running.is_some() || self.cloud_running {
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
        let success = status.success();
        if !self.saw_match_end || !success {
            self.phase = Phase::Idle;
            self.pause_requested_ui = false;
            self.clock_anchor = None;
            self.thoughts[0].mode = EngineMode::Idle;
            self.thoughts[1].mode = EngineMode::Idle;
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
        let run_id = self.run_id_counter + 1;
        self.run_id_counter = run_id;
        let run_dir = std::env::temp_dir().join("enginepk").join("runs");
        if let Err(error) = fs::create_dir_all(&run_dir) {
            self.set_notice(format!("无法创建运行目录：{error}"), true);
            return;
        }
        let snapshot = run_dir.join(format!("run-{}-{run_id}.json", std::process::id()));
        let snapshot_json = match serde_json::to_string_pretty(&snapshot_config) {
            Ok(json) => json,
            Err(error) => {
                self.set_notice(format!("无法生成运行快照：{error}"), true);
                return;
            }
        };
        if let Err(error) = fs::write(&snapshot, snapshot_json) {
            self.set_notice(format!("无法写入运行快照：{error}"), true);
            return;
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
        hide_console(&mut command);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                let _ = fs::remove_file(&snapshot);
                self.set_notice(format!("无法启动命令行对战进程：{error}"), true);
                return;
            }
        };
        let stdin = child.stdin.take();
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = fs::remove_file(&snapshot);
            self.set_notice("无法取得命令行 stdout", true);
            return;
        };
        let stderr = child.stderr.take();

        self.saw_match_end = false;
        self.pause_requested_ui = false;
        self.last_diag.clear();
        self.notice = None;
        self.phase = Phase::Initializing;
        self.status_message = "正在启动命令行与双方引擎…".into();
        self.finished_games = 0;
        self.decided = 0;
        self.draws = 0;
        self.red_wins = 0;
        self.black_wins = 0;
        self.history.clear();
        self.records.clear();
        self.scoreboard.clear();
        self.current_game = None;
        self.current_red = None;
        self.current_black = None;
        self.last_moves.clear();
        self.thoughts = [ThoughtState::default(), ThoughtState::default()];
        self.clocks = [
            self.config.game.game_time_ms(),
            self.config.game.game_time_ms(),
        ];
        self.clock_anchor = None;
        self.total_games = self.config.game.total_games;
        self.running = Some(RunningRun {
            id: run_id,
            child,
            stdin,
            snapshot,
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

    // ───────────────────────── 棋盘：实况同步、自由走子、摆棋编辑 ─────────────────────────

    fn board_valid(&self) -> Option<XiangqiPosition> {
        XiangqiPosition::from_fen(&self.board_position.to_fen()).ok()
    }

    fn clear_board_selection(&mut self) {
        self.board_selected = None;
        self.board_legal_targets.clear();
    }

    fn sync_board_from_fen(&mut self, fen: &str, last_move: Option<&str>, clear_history: bool) {
        let Ok(position) = XiangqiPosition::from_fen(fen) else {
            return;
        };
        if clear_history {
            self.board_history.clear();
        } else if self.board_history.len() < 400 {
            self.board_history.push(self.board_position.clone());
        }
        self.board_position = position;
        self.clear_board_selection();
        self.board_mode = BoardMode::Play;
        self.board_last_move = last_move
            .and_then(|text| XiangqiMove::from_str(text).ok())
            .map(|mv| (mv.from, mv.to));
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

    fn draw_board_canvas(&self, ui: &mut Ui) -> (Option<u8>, Option<u8>) {
        let palette = theme::p();
        let size = (ui.available_width() / 10.2).clamp(27.0, 42.0).floor();
        let total = Vec2::new(size * 10.0, size * 11.0);
        let (rect, response) = ui.allocate_exact_size(total, Sense::click());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, egui::CornerRadius::same(14), palette.board_bg);
        painter.rect_stroke(
            rect.shrink(3.0),
            egui::CornerRadius::same(12),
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
        if let Some((from, to)) = self.board_last_move {
            for sq in [from, to] {
                let center = point(file_of(sq), rank_of(sq));
                let highlight = Color32::from_rgba_unmultiplied(
                    palette.board_highlight.r(),
                    palette.board_highlight.g(),
                    palette.board_highlight.b(),
                    70,
                );
                painter.circle_filled(center, size * 0.46, highlight);
            }
        }
        // 选中棋子与合法目标
        if let Some(from) = self.board_selected {
            let center = point(file_of(from), rank_of(from));
            painter.circle_stroke(
                center,
                size * 0.46,
                Stroke::new(2.8_f32, palette.board_highlight),
            );
        }
        for &target in &self.board_legal_targets {
            let center = point(file_of(target), rank_of(target));
            if self.board_position.piece_at(target).is_some() {
                painter.circle_stroke(
                    center,
                    size * 0.43,
                    Stroke::new(2.6_f32, palette.board_highlight),
                );
            } else {
                painter.circle_filled(center, size * 0.12, palette.board_highlight);
            }
        }
        // 棋子
        for sq in 0..90u8 {
            let Some(piece) = self.board_position.piece_at(sq) else {
                continue;
            };
            let center = point(file_of(sq), rank_of(sq));
            let color = if piece.color == Color::Red {
                palette.board_red
            } else {
                palette.board_black
            };
            painter.circle_filled(center, size * 0.415, palette.board_piece_bg);
            painter.circle_stroke(center, size * 0.415, Stroke::new(1.8_f32, color));
            painter.circle_stroke(
                center,
                size * 0.34,
                Stroke::new(0.8_f32, color.gamma_multiply(0.55)),
            );
            painter.text(
                center + Vec2::new(0.0, -0.5),
                Align2::CENTER_CENTER,
                piece_short_name(piece),
                FontId::new((size * 0.53).max(16.0), FontFamily::Proportional),
                color,
            );
        }
        // 当前行棋方被将军：给将/帅加醒目光环（仅对合法局面）
        if let Some(valid) = self.board_valid() {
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
        let square_at = |position: egui::Pos2| -> Option<u8> {
            let file = ((position.x - origin.x) / size).round() as i32;
            let rank = 9 - ((position.y - origin.y) / size).round() as i32;
            if !(0..=8).contains(&file) || !(0..=9).contains(&rank) {
                return None;
            }
            let target = point(file as i8, rank as i8);
            (target.distance(position) <= size * 0.52).then(|| square(file as i8, rank as i8))
        };
        let clicked = response
            .clicked()
            .then(|| response.interact_pointer_pos().and_then(square_at))
            .flatten();
        let secondary = response
            .secondary_clicked()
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

    fn empty_engines(&self, ui: &mut Ui) {
        egui::Frame::new()
            .fill(theme::p().panel_alt)
            .stroke(Stroke::new(1.0_f32, theme::p().border))
            .corner_radius(12.0)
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
            .corner_radius(12.0)
            .inner_margin(egui::Margin::same(11))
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
                        ui.add_space(1.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(&name)
                                    .size(14.5)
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
                                    .size(10.5)
                                    .color(theme::p().muted),
                            );
                            if option_count > 0 {
                                ui.label(
                                    RichText::new(i18n::pick(
                                        format!("· {option_count} 项"),
                                        format!("· {option_count} options"),
                                    ))
                                    .size(10.5)
                                    .color(theme::p().faint),
                                );
                            }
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
                ui.add_space(4.0);
                let file = truncate_chars(&file_label(&path), 38);
                ui.label(
                    RichText::new(file)
                        .font(FontId::monospace(10.5))
                        .color(theme::p().muted),
                )
                .on_hover_text(if actual_name.is_empty() {
                    path.clone()
                } else {
                    format!("{path}\n引擎自报：{actual_name}")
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
                if selected {
                    ui.add_space(5.0);
                    ui.separator();
                    ui.add_space(2.0);
                    // 参数不再是独立卡片或独立模块：直接展开在所选引擎卡片内部。
                    self.engine_settings(ui, index);
                }
            });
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
            .inner_margin(egui::Margin::symmetric(0, 4))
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
            .corner_radius(14.0)
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                let _ = width;
                ui.set_width(ui.available_width());
                ui.set_min_height((height - 34.0).max(172.0));
                ui.horizontal(|ui| {
                    egui::Frame::new()
                        .fill(badge_bg)
                        .corner_radius(8.0)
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
                            .corner_radius(10.0)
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
                                    "开始对战后，这里显示「NPS · 推测步：炮二平五 …」",
                                    "Start a match to see “NPS · PV: …” thinking here",
                                )
                            })
                            .size(11.5)
                            .color(theme::p().muted),
                        );
                    });
                } else {
                    ScrollArea::vertical()
                        .id_salt(("thought_scroll", side.index()))
                        .stick_to_bottom(true)
                        .auto_shrink([false, false])
                        .max_height((height - 104.0).max(104.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let total = thought.lines.len();
                            for (i, line) in thought.lines.iter().enumerate() {
                                let latest = i + 1 == total;
                                let color = if latest {
                                    if line.pondering {
                                        theme::p().amber
                                    } else {
                                        theme::p().text
                                    }
                                } else if line.pondering {
                                    theme::p().thought_pondering
                                } else {
                                    theme::p().thought_other
                                };
                                if latest {
                                    egui::Frame::new()
                                        .fill(theme::p().panel_alt)
                                        .corner_radius(5.0)
                                        .inner_margin(egui::Margin::symmetric(5, 3))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&line.text)
                                                        .font(FontId::monospace(10.8))
                                                        .color(color),
                                                )
                                                .wrap(),
                                            );
                                        });
                                } else {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&line.text)
                                                .font(FontId::monospace(10.8))
                                                .color(color),
                                        )
                                        .wrap(),
                                    );
                                }
                            }
                        });
                }
            });
    }

    fn history_card(&self, ui: &mut Ui) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(i18n::t("对局记录", "Match history"))
                        .size(15.0)
                        .strong()
                        .color(theme::p().text),
                );
                if !self.records.is_empty() {
                    ui.label(
                        RichText::new(i18n::pick(
                            format!("已导出 {} 份棋谱", self.records.len()),
                            format!("{} record files exported", self.records.len()),
                        ))
                            .size(11.0)
                            .color(theme::p().jade),
                    );
                }
            });
            if !self.scoreboard.is_empty() {
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for row in &self.scoreboard {
                        egui::Frame::new()
                            .fill(theme::p().panel_alt)
                            .corner_radius(8.0)
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{}  {:.1} 分  ·  {}胜 {}和 {}负",
                                        row.name, row.points, row.wins, row.draws, row.losses
                                    ))
                                    .size(11.0)
                                    .color(theme::p().text_soft),
                                );
                            });
                    }
                });
            }
            ui.add_space(3.0);
            if self.last_moves.is_empty() {
                ui.label(
                    RichText::new(i18n::t("尚无着法。", "No moves yet."))
                        .size(11.0)
                        .color(theme::p().faint),
                );
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let start = self.last_moves.len().saturating_sub(28);
                    for chip in &self.last_moves[start..] {
                        let text = if chip.side == Color::Red {
                            format!("{}. {}", (chip.ply + 1) / 2, chip.notation)
                        } else {
                            chip.notation.clone()
                        };
                        ui.label(RichText::new(text).size(11.0).color(if chip.check {
                            theme::p().amber
                        } else {
                            theme::p().muted
                        }));
                    }
                });
            }
            ui.add_space(5.0);
            if self.history.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new(i18n::t(
                            "完成的对局会列在这里，点击或悬停可查看终止原因与棋谱路径",
                            "Finished games will appear here; hover to see the termination reason and record paths",
                        ))
                            .size(11.5)
                            .color(theme::p().muted),
                    );
                    ui.add_space(12.0);
                });
            } else {
                ScrollArea::vertical()
                    .id_salt("history_scroll")
                    .auto_shrink([false, false])
                    .max_height(150.0)
                    .show(ui, |ui| {
                        egui::Grid::new("history_grid")
                            .num_columns(6)
                            .striped(true)
                            .spacing([14.0, 6.0])
                            .show(ui, |ui| {
                                for heading in [
                                    i18n::t("盘", "Game"),
                                    i18n::t("红方", "Red"),
                                    i18n::t("黑方", "Black"),
                                    i18n::t("结果", "Result"),
                                    i18n::t("终止原因", "Termination"),
                                    i18n::t("步数 / 棋谱", "Plies / Records"),
                                ] {
                                    ui.label(
                                        RichText::new(heading).size(10.5).color(theme::p().muted),
                                    );
                                }
                                ui.end_row();
                                for row in self.history.iter().rev() {
                                    ui.label(
                                        RichText::new(format!("#{}", row.game))
                                            .size(11.5)
                                            .monospace()
                                            .color(theme::p().muted),
                                    );
                                    ui.label(
                                        RichText::new(truncate_chars(&row.red, 20))
                                            .size(11.5)
                                            .color(theme::p().text_soft),
                                    )
                                    .on_hover_text(&row.red);
                                    ui.label(
                                        RichText::new(truncate_chars(&row.black, 20))
                                            .size(11.5)
                                            .color(theme::p().text_soft),
                                    )
                                    .on_hover_text(&row.black);
                                    let result_color = match row.result {
                                        GameResult::RedWin => theme::p().red_soft,
                                        GameResult::BlackWin => theme::p().jade,
                                        GameResult::Draw => theme::p().muted,
                                    };
                                    ui.label(
                                        RichText::new(row.result.label_zh())
                                            .size(11.5)
                                            .strong()
                                            .color(result_color),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(truncate_chars(&row.reason_label, 28))
                                                .size(11.0)
                                                .color(theme::p().text_soft),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(format!("{}\n{}", row.reason_label, row.detail));
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(i18n::pick(
                                                format!("{} 步", row.plies),
                                                format!("{} plies", row.plies),
                                            ))
                                                .size(11.0)
                                                .color(theme::p().muted),
                                        );
                                        if row.record_paths.is_empty() {
                                            ui.label(
                                                RichText::new(i18n::t("未保存", "Not saved"))
                                                    .size(10.5)
                                                    .color(theme::p().faint),
                                            );
                                        } else {
                                            let mut hover = String::new();
                                            if let Some(directory) = &row.record_dir {
                                                hover.push_str(&format!("目录：{directory}\n"));
                                            }
                                            hover.push_str(&row.record_paths.join("\n"));
                                            ui.label(
                                                RichText::new(format!(
                                                    "已导出 {} 份",
                                                    row.record_paths.len()
                                                ))
                                                .size(10.5)
                                                .color(theme::p().jade),
                                            )
                                            .on_hover_text(hover);
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                    });
            }
        });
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
                    RichText::new(i18n::t("显示名称（可选）", "Display name (optional)"))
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
        self.draw_menu_popup(ctx);
        self.add_engine_window(ctx);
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
    let icon = make_icon();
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

fn make_icon() -> egui::IconData {
    // 极简图标：一块圆角玉色底，只保留一个象牙色棋子圆环和中心金点。
    // 背景/圆环/金点三层（透明圆角外区域），没有文字或渐变噪点。
    const SIZE: usize = 128;
    fn rounded_square_distance(px: f32, py: f32) -> f32 {
        let half = 57.0_f32;
        let radius = 28.0_f32;
        let qx = (px - 64.0).abs() - (half - radius);
        let qy = (py - 64.0).abs() - (half - radius);
        let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
        outside + qx.max(qy).min(0.0) - radius
    }
    fn shade(px: f32, py: f32) -> [u8; 4] {
        if rounded_square_distance(px, py) > 0.0 {
            return [0, 0, 0, 0];
        }
        let center_dist = ((px - 64.0).powi(2) + (py - 64.0).powi(2)).sqrt();
        if center_dist <= 7.0 {
            return [246, 200, 95, 255]; // 金点：唯一焦点
        }
        if (25.5..=35.5).contains(&center_dist) {
            return [246, 241, 227, 255]; // 象牙色棋子圆环
        }
        // 玉色底（上下轻微深浅，仍只有一个色相）
        let t = (py / SIZE as f32).clamp(0.0, 1.0);
        [
            (30.0 + (18.0 - 30.0) * t) as u8,
            (184.0 + (148.0 - 184.0) * t) as u8,
            (148.0 + (116.0 - 148.0) * t) as u8,
            255,
        ]
    }
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let mut sum = [0u32; 4];
            for sy in 0..4 {
                for sx in 0..4 {
                    let sample = shade(
                        x as f32 + (sx as f32 + 0.5) / 4.0,
                        y as f32 + (sy as f32 + 0.5) / 4.0,
                    );
                    for c in 0..4 {
                        sum[c] += sample[c] as u32;
                    }
                }
            }
            let i = (y * SIZE + x) * 4;
            for c in 0..4 {
                // 透明像素的 RGB 保持 0；着色按覆盖样本平均。
                rgba[i + c] = (sum[c] / 16) as u8;
            }
        }
    }
    egui::IconData {
        rgba,
        width: SIZE as u32,
        height: SIZE as u32,
    }
}
