//! 棋谱阅读：把导入的棋谱（PGN / TXT / JSON）变成可逐步回放的 [`RecordView`]，
//! 并扫描棋谱目录列出历史棋谱。这里不依赖窗口，可在 CLI 或测试中复用。

use crate::import::{self, result_label_from_code, ImportedPosition};
use crate::variant::xiangqi::notation::move_notation;
use crate::variant::xiangqi::{XiangqiMove, XiangqiPosition};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::SystemTime;

/// 一局可供预览/回放的棋谱：起始局面 + 全部局面 + 着法（ICCS 与中文记谱）。
#[derive(Clone, Debug)]
pub struct RecordView {
    /// 列表中的显示名（如“文件名 · #1”）。
    pub title: String,
    /// 来源文件路径。
    pub source: String,
    pub name: String,
    pub index: usize,
    pub red: String,
    pub black: String,
    /// PGN 结果代码（1-0 / 0-1 / 1/2-1/2）或其它原文；未知为空。
    pub result: String,
    /// 结果文字（红胜 / 黑胜 / 和棋）。
    pub result_label: String,
    pub termination: String,
    pub detail: String,
    pub date: String,
    pub event: String,
    pub rule: String,
    pub initial_fen: String,
    pub final_fen: String,
    /// 已成功重放的着法（ICCS）。
    pub moves: Vec<String>,
    /// 与 `moves` 一一对应的中文纵线记谱。
    pub notations: Vec<String>,
    /// `positions.len() == moves.len() + 1`，`positions[0]` 为起始局面。
    pub positions: Vec<XiangqiPosition>,
    /// 每步的前台评估（来自 JSON 棋谱；用于评估曲线与复盘）。
    pub evaluations: Vec<crate::events::EvaluationPoint>,
}

impl RecordView {
    /// 从导入结果构建预览；只重放合法的 ICCS 着法，遇到无法应用的着法即停止并保留此前局面。
    pub fn from_imported(imported: &ImportedPosition) -> Result<Self, String> {
        let start = XiangqiPosition::from_fen(&imported.start_fen)
            .map_err(|error| format!("起始局面 FEN 无效：{error}"))?;
        let mut board = start.clone();
        let mut positions = vec![start];
        let mut notations = Vec::new();
        let mut moves = Vec::new();
        for text in &imported.moves {
            let Ok(mv) = XiangqiMove::from_str(text.trim()) else {
                break;
            };
            let notation = move_notation(&board, mv);
            match board.apply_legal(mv) {
                Ok(next) => {
                    moves.push(text.trim().to_string());
                    notations.push(notation);
                    board = next;
                    positions.push(board.clone());
                }
                Err(_) => break,
            }
        }
        let info = &imported.info;
        let label = info
            .result_label
            .clone()
            .or_else(|| imported.result.as_deref().and_then(result_label_from_code))
            .unwrap_or_else(|| match imported.result.as_deref() {
                Some(other) if !other.is_empty() => other.to_string(),
                _ => "—".to_string(),
            });
        Ok(Self {
            title: imported.display_name(),
            source: imported.source.clone(),
            name: imported.name.clone(),
            index: imported.index,
            red: info
                .red
                .clone()
                .filter(|text| !text.trim().is_empty())
                .unwrap_or_else(|| "红方".into()),
            black: info
                .black
                .clone()
                .filter(|text| !text.trim().is_empty())
                .unwrap_or_else(|| "黑方".into()),
            result: imported.result.clone().unwrap_or_default(),
            result_label: label,
            termination: info.termination.clone().unwrap_or_default(),
            detail: info.detail.clone().unwrap_or_default(),
            date: info.date.clone().unwrap_or_default(),
            event: info.event.clone().unwrap_or_default(),
            rule: info.rule.clone().unwrap_or_default(),
            initial_fen: positions
                .first()
                .map(XiangqiPosition::to_fen)
                .unwrap_or_else(|| imported.start_fen.clone()),
            final_fen: positions
                .last()
                .map(XiangqiPosition::to_fen)
                .unwrap_or_else(|| imported.final_fen.clone()),
            moves,
            notations,
            positions,
            evaluations: info.evaluations.clone(),
        })
    }

    /// 读取棋谱文件（可含多局）并全部转成可预览的视图。
    pub fn from_file(path: &Path) -> Result<Vec<RecordView>, String> {
        let imported = import::import_file(path)?;
        let mut views = Vec::new();
        let mut last_error = None;
        for item in &imported {
            match RecordView::from_imported(item) {
                Ok(view) => views.push(view),
                Err(error) => last_error = Some(error),
            }
        }
        if views.is_empty() {
            return Err(last_error.unwrap_or_else(|| "棋谱中没有可预览的局面".into()));
        }
        Ok(views)
    }

    /// 总步数（不含起始局面）。
    pub fn step_count(&self) -> usize {
        self.moves.len()
    }

    pub fn position_at(&self, step: usize) -> &XiangqiPosition {
        self.positions
            .get(step.min(self.step_count()))
            .unwrap_or_else(|| self.positions.last().expect("positions 至少含起始局面"))
    }

    /// 第 `step` 步（走完之后）对应的上一步起止格，用于棋盘高亮。
    pub fn last_move_at(&self, step: usize) -> Option<(u8, u8)> {
        if step == 0 {
            return None;
        }
        let text = self.moves.get(step - 1)?;
        XiangqiMove::from_str(text).ok().map(|mv| (mv.from, mv.to))
    }
}

/// 棋谱目录里的一个历史棋谱文件。
#[derive(Clone, Debug)]
pub struct ArchivedRecord {
    pub path: PathBuf,
    pub file_name: String,
    /// 所属分类（红胜 / 黑胜 / 和棋；以调用方传入的标签为准）。
    pub category: String,
    pub modified: Option<SystemTime>,
    pub size: u64,
}

/// 扫描红胜/黑胜/和棋三个棋谱目录，列出所有 `.pgn` / `.txt` / `.json` 棋谱。
/// 同一个文件出现在多个目录（扁平目录模式）时只列一次；新的排在前面。
pub fn scan_record_dirs(dirs: &[(&str, &Path)]) -> Vec<ArchivedRecord> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut out = Vec::new();
    for (category, dir) in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if !metadata.is_file() {
                continue;
            }
            let extension = path
                .extension()
                .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(extension.as_str(), "pgn" | "txt" | "json") {
                continue;
            }
            if !seen.insert(path.clone()) {
                continue;
            }
            let file_name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            out.push(ArchivedRecord {
                path,
                file_name,
                category: (*category).to_string(),
                modified: metadata.modified().ok(),
                size: metadata.len(),
            });
        }
    }
    out.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.file_name.cmp(&b.file_name))
    });
    out
}
