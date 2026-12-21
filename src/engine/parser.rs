//! UCI 行解析，不启动进程，便于单元测试。

use super::options::{EngineOption, OptionType};
use crate::events::SearchInfo;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BestMove {
    pub mv: Option<String>,
    pub ponder: Option<String>,
}

fn next_value<'a>(tokens: &[&'a str], index: &mut usize) -> Option<&'a str> {
    *index += 1;
    tokens.get(*index).copied()
}

pub fn parse_option_line(line: &str) -> Option<EngineOption> {
    let rest = line.strip_prefix("option name ")?.trim();
    let marker = " type ";
    let pos = rest.find(marker)?;
    let name = rest[..pos].trim().to_string();
    if name.is_empty() {
        return None;
    }
    let tail = &rest[pos + marker.len()..];
    let (kind_text, attrs) = match tail.split_once(char::is_whitespace) {
        Some((kind, rest)) => (kind, rest.trim()),
        None => (tail.trim(), ""),
    };
    let kind = match kind_text.to_ascii_lowercase().as_str() {
        "check" => OptionType::Check,
        "spin" => OptionType::Spin,
        "combo" => OptionType::Combo,
        "string" => OptionType::String,
        "button" => OptionType::Button,
        _ => return None,
    };
    let mut option = EngineOption {
        name,
        kind: kind.clone(),
        default_value: String::new(),
        min: None,
        max: None,
        vars: Vec::new(),
    };
    if kind == OptionType::String {
        // 字符串默认值可以包含空格，因此取其后的整段内容。
        if let Some(value) = attrs.strip_prefix("default ") {
            let value = value.trim();
            option.default_value = if value == "<empty>" { "" } else { value }.to_string();
        }
        return Some(option);
    }
    let tokens: Vec<&str> = attrs.split_whitespace().collect();
    let mut i = 0usize;
    while i < tokens.len() {
        match tokens[i] {
            "default" => {
                if let Some(value) = next_value(&tokens, &mut i) {
                    option.default_value = if value == "<empty>" { "" } else { value }.to_string();
                }
            }
            "min" => {
                option.min = next_value(&tokens, &mut i).and_then(|v| v.parse().ok());
            }
            "max" => {
                option.max = next_value(&tokens, &mut i).and_then(|v| v.parse().ok());
            }
            "var" => {
                if let Some(value) = next_value(&tokens, &mut i) {
                    option.vars.push(value.to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    Some(option)
}

/// 解析 `bestmove <move> ponder <reply>`；`(none)` 映射为 None。
pub fn parse_bestmove(line: &str) -> Option<BestMove> {
    let rest = line.strip_prefix("bestmove")?;
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    let mv = tokens
        .first()
        .copied()
        .filter(|token| *token != "(none)" && *token != "none")
        .map(str::to_string);
    let ponder = tokens
        .windows(2)
        .find(|pair| pair[0].eq_ignore_ascii_case("ponder"))
        .map(|pair| pair[1].to_string())
        .filter(|token| token != "(none)");
    Some(BestMove { mv, ponder })
}

/// 解析 UCI / UCCI `info` 的常用字段。`info string ...` 返回 None；原始终保留在事件里。
pub fn parse_search_info(line: &str) -> Option<SearchInfo> {
    parse_search_info_for(line, crate::engine::Protocol::Uci)
}

/// 按指定协议解析 `info`。UCCI 的分数行常写成 `score -15`（行棋方视角、
/// 单位为分，等价于 `cp -15`），本函数把它规范化为 `cp -15`。
pub fn parse_search_info_for(line: &str, protocol: crate::engine::Protocol) -> Option<SearchInfo> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.first().copied() != Some("info") || tokens.len() < 2 {
        return None;
    }
    if tokens[1] == "string" {
        return None;
    }
    let mut info = SearchInfo::default();
    let mut i = 1usize;
    while i < tokens.len() {
        match tokens[i] {
            "depth" => info.depth = next_value(&tokens, &mut i).and_then(|v| v.parse().ok()),
            "seldepth" => info.seldepth = next_value(&tokens, &mut i).and_then(|v| v.parse().ok()),
            "multipv" => info.multipv = next_value(&tokens, &mut i).and_then(|v| v.parse().ok()),
            "score" => {
                let kind = next_value(&tokens, &mut i);
                if kind == Some("cp") || kind == Some("mate") {
                    let value = next_value(&tokens, &mut i);
                    if let Some(value) = value {
                        info.score = Some(format!("{} {value}", kind.unwrap_or("cp")));
                    }
                } else if protocol == crate::engine::Protocol::Ucci {
                    // UCCI: `score -15`，单位分，无 `cp` 关键字。
                    if let Some(value) = kind {
                        if value.parse::<i32>().is_ok() {
                            info.score = Some(format!("cp {value}"));
                        }
                    }
                }
            }
            "nodes" => info.nodes = next_value(&tokens, &mut i).and_then(|v| v.parse().ok()),
            "nps" => info.nps = next_value(&tokens, &mut i).and_then(|v| v.parse().ok()),
            "hashfull" => info.hashfull = next_value(&tokens, &mut i).and_then(|v| v.parse().ok()),
            "time" => info.time_ms = next_value(&tokens, &mut i).and_then(|v| v.parse().ok()),
            // UCCI 的 `pv` 与 UCI 相同；`banmoves` 等其余字段忽略。
            "pv" => {
                info.pv = tokens[i + 1..].iter().map(|s| s.to_string()).collect();
                break;
            }
            _ => {}
        }
        i += 1;
    }
    Some(info)
}
