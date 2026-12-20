//! 中国象棋云库查询（chessdb.cn）。通过用户给定的“红方视角分差”阈值筛选不平衡局面。
//!
//! 云库接口：`GET <endpoint>?action=queryall&learn=1&showall=1&json=1&board=<FEN>`。
//! 响应 `moves[]` 的 `score` 为行棋方视角分数；本模块同时换算成红方视角分数
//! `score_red = side_to_move == Red ? score : -score`，`advantage = |score_red|`。
//! 默认用 HTTP 端点（官方当前对弈云库 HTTPS 证书可能过期）；可用环境变量
//! `ENGINEPK_CLOUD_ENDPOINT` 覆盖，便于自建代理或测试。

use crate::variant::xiangqi::{Xiangqi, XiangqiPosition};
use crate::variant::{Color, Variant};
use serde_json::Value;
use std::time::Duration;

pub const DEFAULT_ENDPOINT: &str = "http://www.chessdb.cn/chessdb.php";
pub const MAX_CLOUD_BATCH: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudStatus {
    Found,
    Unknown,
    Invalid,
    Error,
}

impl CloudStatus {
    pub fn label_zh(self) -> &'static str {
        match self {
            CloudStatus::Found => "已找到",
            CloudStatus::Unknown => "云库暂无记录",
            CloudStatus::Invalid => "局面不合法",
            CloudStatus::Error => "查询失败",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CloudResult {
    pub source: String,
    pub fen: String,
    pub side_to_move: Color,
    pub status: CloudStatus,
    /// 云库返回的最佳着法分数（行棋方视角）。
    pub score_side: Option<i64>,
    /// 换算为红方视角的分数（正数红优、负数黑优）。
    pub score_red: Option<i64>,
    /// 不平衡程度 = |score_red|。
    pub advantage: i64,
    pub best_move_uci: Option<String>,
    pub best_move_chinese: Option<String>,
    pub detail: String,
}

impl CloudResult {
    pub fn passes_threshold(&self, threshold: i64) -> bool {
        self.status == CloudStatus::Found && self.advantage >= threshold
    }

    pub fn advantage_text(&self) -> String {
        match self.score_red {
            Some(score) => format!("{score:+}"),
            None => "—".into(),
        }
    }
}

pub fn endpoint() -> String {
    std::env::var("ENGINEPK_CLOUD_ENDPOINT").unwrap_or_else(|_| DEFAULT_ENDPOINT.to_string())
}

fn error_result(source: &str, fen: &str, detail: impl Into<String>) -> CloudResult {
    let side_to_move = XiangqiPosition::from_fen(fen)
        .map(|position| position.side_to_move())
        .unwrap_or(Color::Red);
    CloudResult {
        source: source.to_string(),
        fen: fen.to_string(),
        side_to_move,
        status: CloudStatus::Error,
        score_side: None,
        score_red: None,
        advantage: 0,
        best_move_uci: None,
        best_move_chinese: None,
        detail: detail.into(),
    }
}

/// 纯函数解析云库 JSON 响应，便于离线测试。
pub fn parse_cloud_response(source: &str, fen: &str, body: &str) -> CloudResult {
    let Ok(position) = XiangqiPosition::from_fen(fen) else {
        return CloudResult {
            source: source.to_string(),
            fen: fen.to_string(),
            side_to_move: Color::Red,
            status: CloudStatus::Invalid,
            score_side: None,
            score_red: None,
            advantage: 0,
            best_move_uci: None,
            best_move_chinese: None,
            detail: "本地 FEN 校验失败".into(),
        };
    };
    let side = position.side_to_move();
    let Ok(value) = serde_json::from_str::<Value>(body.trim()) else {
        return CloudResult {
            source: source.to_string(),
            fen: fen.to_string(),
            side_to_move: side,
            status: CloudStatus::Error,
            score_side: None,
            score_red: None,
            advantage: 0,
            best_move_uci: None,
            best_move_chinese: None,
            detail: format!(
                "云库响应不是有效 JSON：{}",
                body.chars().take(120).collect::<String>()
            ),
        };
    };
    let status_text = value
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    if status_text != "ok" {
        let invalid = status_text.contains("invalid") || status_text.contains("illegal");
        return CloudResult {
            source: source.to_string(),
            fen: fen.to_string(),
            side_to_move: side,
            status: if invalid {
                CloudStatus::Invalid
            } else {
                CloudStatus::Unknown
            },
            score_side: None,
            score_red: None,
            advantage: 0,
            best_move_uci: None,
            best_move_chinese: None,
            detail: if status_text.is_empty() {
                "云库未返回状态".into()
            } else {
                format!("云库状态：{status_text}")
            },
        };
    }
    let moves = value
        .get("moves")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if moves.is_empty() {
        return CloudResult {
            source: source.to_string(),
            fen: fen.to_string(),
            side_to_move: side,
            status: CloudStatus::Unknown,
            score_side: None,
            score_red: None,
            advantage: 0,
            best_move_uci: None,
            best_move_chinese: None,
            detail: "云库返回 ok 但没有着法".into(),
        };
    }
    // 云库已按排序给出优先着法；选择分数最高者（并列取最靠前者）。
    let mut best: Option<(String, i64, String)> = None;
    for mv in &moves {
        let Some(uci) = mv.get("uci").and_then(Value::as_str) else {
            continue;
        };
        let Some(score) = mv.get("score").and_then(Value::as_i64) else {
            continue;
        };
        let note = mv
            .get("note")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let replace = best
            .as_ref()
            .map_or(true, |(_, best_score, _)| score > *best_score);
        if replace {
            best = Some((uci.to_string(), score, note));
        }
    }
    let Some((best_uci, score_side, note)) = best else {
        return CloudResult {
            source: source.to_string(),
            fen: fen.to_string(),
            side_to_move: side,
            status: CloudStatus::Unknown,
            score_side: None,
            score_red: None,
            advantage: 0,
            best_move_uci: None,
            best_move_chinese: None,
            detail: "云库响应缺少 uci/score 字段".into(),
        };
    };
    let score_red = if side == Color::Red {
        score_side
    } else {
        -score_side
    };
    let best_move_chinese = Xiangqi
        .pv_notation(&position, std::slice::from_ref(&best_uci))
        .into_iter()
        .next();
    CloudResult {
        source: source.to_string(),
        fen: fen.to_string(),
        side_to_move: side,
        status: CloudStatus::Found,
        score_side: Some(score_side),
        score_red: Some(score_red),
        advantage: score_red.abs(),
        detail: format!("云库最佳着法 {}，记录 {note}", best_uci),
        best_move_uci: Some(best_uci),
        best_move_chinese,
    }
}

fn query_one(agent: &ureq::Agent, base: &str, source: &str, fen: &str) -> CloudResult {
    match agent
        .get(base)
        .set(
            "User-Agent",
            concat!("enginepk/", env!("CARGO_PKG_VERSION")),
        )
        .query("action", "queryall")
        .query("learn", "1")
        .query("showall", "1")
        .query("json", "1")
        .query("board", fen)
        .call()
    {
        Ok(response) => match response.into_string() {
            Ok(body) => parse_cloud_response(source, fen, &body),
            Err(error) => error_result(source, fen, format!("读取云库响应失败：{error}")),
        },
        Err(error) => error_result(source, fen, format!("访问云库失败：{error}")),
    }
}

/// 批量查询若干 `(来源标签, FEN)`；顺序与输入一致，每个 FEN 一次 HTTP GET。
pub fn query_positions(items: &[(String, String)]) -> Vec<CloudResult> {
    let base = endpoint();
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(4))
        .timeout_read(Duration::from_secs(6))
        .timeout_write(Duration::from_secs(4))
        .user_agent(concat!("enginepk/", env!("CARGO_PKG_VERSION")))
        .build();
    items
        .iter()
        .take(MAX_CLOUD_BATCH)
        .map(|(source, fen)| query_one(&agent, &base, source, fen))
        .collect()
}
