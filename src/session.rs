//! 对局任务存档：窗口把当前对局任务的进度、历史与局面写入 `match_session.json`，
//! 关闭软件后再次打开时可以接着下完剩余盘次。
//!
//! 存档只包含可序列化的数据（不依赖窗口/引擎进程）：任务配置快照、已完成盘数、
//! 积分榜、每盘结果、当前盘着法与最后一个棋盘局面。窗口用 [`MatchSession::resume_state`]
//! 生成 `enginepk run --resume <FILE>` 所需的续赛状态。

use crate::config::{AppConfig, GameConfig};
use crate::events::{EngineBrief, EvaluationPoint, GameResult, ResumeMove, ScoreRow};
use crate::match_runner::{PartialGameResume, ResumeState};
use crate::stats::GameRecord;
use crate::variant::Color;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// 放在 `config.json` 同目录下的任务存档文件名。
pub const SESSION_FILE_NAME: &str = "match_session.json";
pub const SESSION_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    /// 对局任务尚未下完（包括窗口被关闭/进程异常退出后留下的任务）。
    #[default]
    Active,
    /// 全部盘次已完成。
    Completed,
    /// 用户主动选择不再继续该任务。
    Abandoned,
}

/// 存档中的一条着法（足够还原“对局记录”的着法列表与上一步高亮）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionMove {
    pub ply: u32,
    pub side: Color,
    pub uci: String,
    pub notation: String,
    pub check: bool,
}

impl Default for SessionMove {
    fn default() -> Self {
        Self {
            ply: 0,
            side: Color::Red,
            uci: String::new(),
            notation: String::new(),
            check: false,
        }
    }
}

/// 存档中的一盘已完成对局（与窗口“对局记录”表格对应）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionGameRow {
    pub game: u32,
    pub red: String,
    pub black: String,
    pub result: GameResult,
    pub reason_label: String,
    pub detail: String,
    pub plies: u32,
    pub record_paths: Vec<String>,
    pub record_dir: Option<String>,
}

impl Default for SessionGameRow {
    fn default() -> Self {
        Self {
            game: 0,
            red: String::new(),
            black: String::new(),
            result: GameResult::Draw,
            reason_label: String::new(),
            detail: String::new(),
            plies: 0,
            record_paths: Vec::new(),
            record_dir: None,
        }
    }
}

/// 上次对局任务中断/结束时的那一盘：用于重新打开窗口后恢复着法列表与棋盘。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SessionCurrentGame {
    pub game: u32,
    pub round: u32,
    pub total_games: u32,
    pub red: Option<EngineBrief>,
    pub black: Option<EngineBrief>,
    /// 这一盘的起始局面 FEN。
    pub initial_fen: String,
    /// 这一盘已经走出的着法（完整，不截断）。
    pub moves: Vec<SessionMove>,
    pub clocks_ms: [u64; 2],
    /// 最后一着之后的局面（用于恢复棋盘显示）。
    pub board_fen: String,
    /// 已经保存的评估曲线（续下时恢复局势图）。
    #[serde(default)]
    pub evaluations: Vec<EvaluationPoint>,
    /// 这一盘是否已经下完（有 GameEnd）。
    pub ended: bool,
}

/// 一次对局任务的完整存档。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct MatchSession {
    pub version: u32,
    pub status: SessionStatus,
    /// 任务启动时的配置快照：引擎为绝对路径、棋谱目录为绝对路径。
    pub config: AppConfig,
    pub total_games: u32,
    pub finished_games: u32,
    pub decided: u32,
    pub draws: u32,
    pub red_wins: u32,
    pub black_wins: u32,
    pub elapsed_ms: u64,
    pub records: Vec<String>,
    pub scoreboard: Vec<ScoreRow>,
    pub history: Vec<SessionGameRow>,
    pub current_game: Option<SessionCurrentGame>,
    /// 已完成盘次的逐盘结果（用于逐对统计与 SPRT）。
    #[serde(default)]
    pub results: Vec<GameRecord>,
    /// 最后一次保存时间（本地时间字符串，仅用于展示）。
    pub saved_at: String,
    /// 停止/异常退出时仍在进行的未完成棋谱（并行批次可同时有多盘）。
    #[serde(default)]
    pub partial_games: Vec<SessionCurrentGame>,
}

impl Default for MatchSession {
    fn default() -> Self {
        Self {
            version: SESSION_SCHEMA_VERSION,
            status: SessionStatus::Active,
            config: AppConfig::default(),
            total_games: 0,
            finished_games: 0,
            decided: 0,
            draws: 0,
            red_wins: 0,
            black_wins: 0,
            elapsed_ms: 0,
            records: Vec::new(),
            scoreboard: Vec::new(),
            history: Vec::new(),
            current_game: None,
            results: Vec::new(),
            saved_at: String::new(),
            partial_games: Vec::new(),
        }
    }
}

impl MatchSession {
    /// 从 `path` 读取任务存档。文件不存在返回 `Ok(None)`；内容损坏返回 `Err`。
    pub fn load(path: &Path) -> Result<Option<Self>, String> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("无法读取 {}：{error}", path.display())),
        };
        let text = text.trim_start_matches('\u{feff}');
        if text.trim().is_empty() {
            return Ok(None);
        }
        let session: MatchSession = serde_json::from_str(text)
            .map_err(|error| format!("对局任务存档 {} 无法解析：{error}", path.display()))?;
        Ok(Some(session.sanitized()))
    }

    /// 写回存档：先写临时文件再替换，避免写到一半时窗口退出留下半个 JSON。
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("无法创建目录 {}：{error}", parent.display()))?;
            }
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|error| format!("无法序列化对局任务存档：{error}"))?;
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        fs::write(&tmp, text + "\n")
            .map_err(|error| format!("无法写入对局任务存档 {}：{error}", tmp.display()))?;
        fs::rename(&tmp, path).map_err(|error| {
            let _ = fs::remove_file(&tmp);
            format!("无法保存对局任务存档 {}：{error}", path.display())
        })
    }

    pub fn delete(path: &Path) -> Result<(), String> {
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("无法删除 {}：{error}", path.display())),
        }
    }

    /// 兼容旧存档/异常数据：修正明显不一致的计数，避免界面显示自相矛盾。
    pub fn sanitized(mut self) -> Self {
        if self.version == 0 {
            self.version = SESSION_SCHEMA_VERSION;
        }
        if self.total_games == 0 {
            self.total_games = self.config.game.total_games.max(self.finished_games.max(1));
        }
        self.finished_games = self.finished_games.min(self.total_games);
        self.decided = self.decided.min(self.finished_games);
        self.draws = self
            .draws
            .min(self.finished_games.saturating_sub(self.decided));
        let _ = self.red_wins;
        let _ = self.black_wins;
        self
    }

    /// 未下完、仍可续赛的任务。
    pub fn can_resume(&self) -> bool {
        self.status == SessionStatus::Active && self.finished_games < self.total_games
    }

    /// 还剩多少盘没有完成。
    pub fn remaining_games(&self) -> u32 {
        self.total_games.saturating_sub(self.finished_games)
    }

    /// 下一盘（续赛从这一盘开始）的编号。
    pub fn next_game_number(&self) -> u32 {
        self.finished_games.saturating_add(1)
    }

    /// 把存档里已完成的成绩转换为 CLI 续赛状态。
    pub fn resume_state(&self) -> ResumeState {
        let mut partial_games: Vec<PartialGameResume> = self
            .partial_games
            .iter()
            .filter(|game| {
                !game.ended
                    && game.game > self.finished_games
                    && game.game <= self.total_games
                    && !game.moves.is_empty()
            })
            .map(Self::partial_from_current)
            .collect();
        // 兼容旧存档：旧版没有 partial_games 字段，但 current_game 中已有当前
        // 盘的着法/局面/计时；若它尚未结束，就当作未完成棋谱从当前盘面续下。
        if let Some(current) = &self.current_game {
            if !current.ended
                && current.game > self.finished_games
                && current.game <= self.total_games
                && !current.moves.is_empty()
                && !partial_games.iter().any(|g| g.game == current.game)
            {
                partial_games.push(Self::partial_from_current(current));
            }
        }
        partial_games.sort_by_key(|game| game.game);
        ResumeState {
            finished_games: self.finished_games,
            decided: self.decided,
            draws: self.draws,
            red_wins: self.red_wins,
            black_wins: self.black_wins,
            records: self.records.clone(),
            scoreboard: self.scoreboard.clone(),
            elapsed_ms: self.elapsed_ms,
            results: self.results.clone(),
            partial_games,
        }
    }

    fn partial_from_current(current: &SessionCurrentGame) -> PartialGameResume {
        PartialGameResume {
            game: current.game,
            initial_fen: if current.initial_fen.trim().is_empty() {
                crate::variant::xiangqi::INITIAL_FEN.to_string()
            } else {
                current.initial_fen.clone()
            },
            moves: current
                .moves
                .iter()
                .map(|mv| ResumeMove {
                    ply: mv.ply,
                    side: mv.side,
                    uci: mv.uci.clone(),
                    notation: mv.notation.clone(),
                    check: mv.check,
                })
                .collect(),
            clocks_ms: current.clocks_ms,
            evaluations: current.evaluations.clone(),
        }
    }
}

/// 把相对棋谱目录解析成绝对路径（以 `base_dir` 为基准）。
pub fn resolve_record_dir(base_dir: &Path, raw: &str) -> PathBuf {
    let path = Path::new(raw);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base_dir.join(path)
    }
}

/// 旧版窗口把运行快照写在 `%TEMP%/enginepk/runs/`，其中的相对棋谱目录也被解析到了
/// 这个临时目录，导致对局结束后棋谱没有出现在用户配置的目录里。
/// 这里把临时目录中遗留的棋谱复制回当前配置指定的三个目录（目标已存在则跳过）。
///
/// 返回成功复制的文件数。
pub fn recover_legacy_temp_records(base_dir: &Path, game: &GameConfig) -> usize {
    let legacy_root = std::env::temp_dir()
        .join("enginepk")
        .join("runs")
        .join("records");
    recover_records_from(&legacy_root, base_dir, game)
}

/// [`recover_legacy_temp_records`] 的实现：从指定的旧版临时棋谱根目录
/// （其下为 `red_win/black_win/draw` 子目录）复制回配置的棋谱目录。
pub fn recover_records_from(legacy_root: &Path, base_dir: &Path, game: &GameConfig) -> usize {
    if !legacy_root.is_dir() {
        return 0;
    }
    let pairs = [
        ("red_win", game.record_dirs.red_win.as_str()),
        ("black_win", game.record_dirs.black_win.as_str()),
        ("draw", game.record_dirs.draw.as_str()),
    ];
    let mut copied = 0usize;
    for (subdir, raw_target) in pairs {
        let source_dir = legacy_root.join(subdir);
        if !source_dir.is_dir() {
            continue;
        }
        let target_dir = resolve_record_dir(base_dir, raw_target);
        let Ok(entries) = fs::read_dir(&source_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let source = entry.path();
            if !source.is_file() {
                continue;
            }
            let extension = source
                .extension()
                .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(extension.as_str(), "pgn" | "txt" | "json") {
                continue;
            }
            let Some(name) = source.file_name() else {
                continue;
            };
            let target = target_dir.join(name);
            if target.exists() {
                continue;
            }
            if fs::create_dir_all(&target_dir).is_err() {
                continue;
            }
            if fs::copy(&source, &target).is_ok() {
                copied += 1;
            }
        }
    }
    copied
}
