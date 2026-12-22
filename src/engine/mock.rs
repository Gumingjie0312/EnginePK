//! 内置 UCI 模拟引擎：用于开箱演示、端到端测试与调试界面。
//!
//! 它不是棋力引擎，只走合法着并输出 UCI info/bestmove/ponder 流程。

use super::options::EngineOption;
use super::parser::{parse_option_line, BestMove};
use crate::variant::xiangqi::{PieceKind, XiangqiMove, XiangqiPosition};
use clap::Args;
use std::io::{self, BufRead, Write};
use std::str::FromStr;
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug, Args)]
pub struct MockArgs {
    /// 默认风格：solid / aggressive / first / last / random。
    #[arg(long, default_value = "solid")]
    pub style: String,
    /// 强制依次走出的 UCI 坐标（逗号分隔）；不合法时回退到普通策略。
    #[arg(long, value_delimiter = ',')]
    pub script: Vec<String>,
    /// 每次出着前的模拟思考时间（毫秒）。
    #[arg(long, default_value_t = 30)]
    pub delay_ms: u64,
    /// 第 N 次出着故意返回非法着（用于测试非法着判负）。
    #[arg(long, default_value_t = 0)]
    pub illegal_at: u32,
    /// 第 N 次搜索时异常退出（用于测试引擎崩溃判负）。
    #[arg(long, default_value_t = 0)]
    pub crash_at: u32,
    /// 第 N 次 `go ponder` 后立刻返回 bestmove（模拟 Pikafish 2026 等在
    /// 必杀/已判负局面后台思考提前结束），而不是等 ponderhit/stop。
    #[arg(long, default_value_t = 0)]
    pub early_ponder_at: u32,
}

struct MockState {
    args: MockArgs,
    position: XiangqiPosition,
    threads: u32,
    hash_mb: u64,
    ponder: bool,
    style: String,
    seed: u64,
    label: String,
    emitted: u32,
    searches: u32,
    ponder_starts: u32,
    forced_index: usize,
    ponder_move: Option<(BestMove, bool)>,
    /// `go ... searchmoves ...` 限定的可选着法（UCI 标准）；用于“若犯规则强行变招”回归。
    search_moves: Option<Vec<String>>,
    /// UCCI 模式：握手使用 `ucci`/`ucciok`，`go` 使用 `time/opptime`。
    ucci: bool,
}

fn out(line: &str) {
    let mut stdout = io::stdout().lock();
    let _ = stdout.write_all(line.as_bytes());
    let _ = stdout.write_all(b"\n");
    let _ = stdout.flush();
}

fn option_lines(style: &str) -> Vec<String> {
    vec![
        "option name Threads type spin default 1 min 1 max 256".into(),
        "option name Hash type spin default 16 min 1 max 1048576".into(),
        "option name Ponder type check default false".into(),
        "option name Style type combo default solid var solid var aggressive var first var last var random"
            .to_string(),
        "option name Seed type spin default 7 min 0 max 999999".into(),
        "option name Label type string default mock".into(),
        "option name Reset Counter type button".into(),
    ]
    .into_iter()
    .map(|line| {
        if line.starts_with("option name Style ") {
            line.replace("default solid", &format!("default {style}"))
        } else {
            line
        }
    })
    .collect()
}

fn piece_value(kind: PieceKind) -> i32 {
    match kind {
        PieceKind::General => 100_000,
        PieceKind::Rook => 900,
        PieceKind::Cannon => 450,
        PieceKind::Horse => 400,
        PieceKind::Advisor => 200,
        PieceKind::Elephant => 200,
        PieceKind::Pawn => 100,
    }
}

fn xorshift(mut x: u64) -> u64 {
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x
}

impl MockState {
    fn new(args: MockArgs) -> Self {
        let style = match args.style.as_str() {
            "aggressive" | "first" | "last" | "random" => args.style.clone(),
            _ => "solid".to_string(),
        };
        Self {
            args,
            position: XiangqiPosition::default(),
            threads: 1,
            hash_mb: 16,
            ponder: false,
            style,
            seed: 7,
            label: "mock".to_string(),
            emitted: 0,
            searches: 0,
            ponder_starts: 0,
            forced_index: 0,
            ponder_move: None,
            search_moves: None,
            ucci: false,
        }
    }

    fn legal(&self) -> Vec<XiangqiMove> {
        let mut moves = self.position.legal_moves_for(self.position.side_to_move());
        moves.sort_by_key(|mv| mv.to_string());
        moves
    }

    fn move_score(&self, mv: &XiangqiMove) -> i64 {
        let Ok(next) = self.position.apply_legal(*mv) else {
            return i64::MIN;
        };
        let mut score = 0i64;
        if let Some(captured) = self.position.piece_at(mv.to) {
            score += piece_value(captured.kind) as i64 * 4;
        }
        if next.is_in_check_for(next.side_to_move()) {
            score += 180;
        }
        let mv_number = self.position.fullmove as u64;
        let noise = (xorshift(
            self.seed ^ (mv.from as u64) << 8 ^ mv.to as u64 ^ mv_number.wrapping_mul(0x9e37),
        ) % 160) as i64;
        match self.style.as_str() {
            "first" => -(mv.to as i64) - (mv.from as i64),
            "last" => (mv.to as i64 + mv.from as i64) * 1000,
            "random" => noise,
            "aggressive" => score * 1000 + noise,
            _ => score * 250 + noise,
        }
    }

    /// 返回 `(着法, 是否来自脚本)`。这里不推进脚本游标：后台思考的结果
    /// 在 `stop` 时会被丢弃，只有真正采用的 bestmove 才消耗脚本。
    fn choose(&self, legal: &[XiangqiMove]) -> (Option<XiangqiMove>, bool) {
        if let Some(scripted) = self.args.script.get(self.forced_index) {
            if let Ok(mv) = XiangqiMove::from_str(scripted.trim()) {
                if legal.contains(&mv) {
                    return (Some(mv), true);
                }
            }
        }
        if legal.is_empty() {
            return (None, false);
        }
        let chosen = match self.style.as_str() {
            "first" => legal.first().copied(),
            "last" => legal.last().copied(),
            _ => legal
                .iter()
                .max_by_key(|mv| (self.move_score(mv), std::cmp::Reverse(mv.to_string())))
                .copied(),
        };
        (chosen, false)
    }

    fn predicted_reply(&self, mv: XiangqiMove) -> Option<String> {
        let next = self.position.apply_legal(mv).ok()?;
        let mut replies = next.legal_moves_for(next.side_to_move());
        replies.sort_by_key(|reply| reply.to_string());
        replies.first().map(|reply| reply.to_string())
    }

    fn prepare_bestmove(&self, legal: &[XiangqiMove]) -> (BestMove, bool) {
        let (chosen, from_script) = self.choose(legal);
        let mv = match chosen {
            Some(mv) => mv.to_string(),
            None => "(none)".to_string(),
        };
        let ponder = if self.ponder {
            chosen.and_then(|chosen_move| self.predicted_reply(chosen_move))
        } else {
            None
        };
        (
            BestMove {
                mv: (mv != "(none)").then_some(mv),
                ponder,
            },
            from_script,
        )
    }

    fn emit_info(&self, best: &BestMove) {
        let mine = self
            .position
            .legal_moves_for(self.position.side_to_move())
            .len();
        let pv = match &best.ponder {
            Some(reply) => format!("{} {reply}", best.mv.as_deref().unwrap_or("(none)")),
            None => best.mv.clone().unwrap_or_else(|| "(none)".into()),
        };
        let score = if self.position.side_to_move() == crate::variant::Color::Red {
            12 + (self.searches as i32 % 19)
        } else {
            -12 - (self.searches as i32 % 19)
        };
        if self.ucci {
            // UCCI 常见格式：没有 `cp` 关键字的分数，使用 `depth`/`time`/`pv`。
            out(&format!(
                "info depth 2 seldepth 4 time 1 nodes {} score {score} pv {pv}",
                mine * 51 + 33
            ));
        } else {
            out(&format!(
                "info depth 1 seldepth 2 multipv 1 score cp {score} nodes {} nps {} hashfull {} time 0 pv {pv}",
                mine * 13 + 7,
                (mine * 13 + 7) * 900,
                self.searches % 1000
            ));
            out(&format!(
                "info depth 2 seldepth 4 multipv 1 score cp {score} nodes {} nps {} hashfull {} time 1 pv {pv}",
                mine * 51 + 33,
                (mine * 51 + 33) * 1200,
                self.searches % 1000
            ));
        }
        out("info string EnginePKMock demo engine (not a strength engine)");
    }

    fn finish_bestmove(&mut self, best: BestMove, from_script: bool, commit_script: bool) {
        self.searches = self.searches.saturating_add(1);
        if self.args.crash_at > 0 && self.searches == self.args.crash_at {
            let _ = io::stdout().flush();
            std::process::exit(23);
        }
        self.emitted = self.emitted.saturating_add(1);
        if self.args.illegal_at > 0 && self.emitted == self.args.illegal_at {
            out("bestmove a9j9");
            return;
        }
        if from_script && commit_script {
            self.forced_index += 1;
        }
        let mut line = format!("bestmove {}", best.mv.as_deref().unwrap_or("(none)"));
        if let Some(ponder) = best.ponder {
            line.push_str(" ponder ");
            line.push_str(&ponder);
        }
        out(&line);
    }

    fn start_normal_search(&mut self, check_script: bool) {
        let mut legal = self.legal();
        if let Some(allowed) = &self.search_moves {
            let filtered: Vec<XiangqiMove> = legal
                .iter()
                .copied()
                .filter(|mv| allowed.iter().any(|text| text == &mv.to_string()))
                .collect();
            if !filtered.is_empty() {
                legal = filtered;
            }
        }
        let (best, from_script) = self.prepare_bestmove(&legal);
        self.emit_info(&best);
        if check_script && self.args.delay_ms > 0 {
            thread::sleep(Duration::from_millis(self.args.delay_ms));
        }
        self.finish_bestmove(best, from_script, true);
    }

    fn handle_position(&mut self, rest: &str) {
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        let moves_at = tokens.iter().position(|token| *token == "moves");
        let head = &tokens[..moves_at.unwrap_or(tokens.len())];
        let mut parsed = if head.first() == Some(&"fen") {
            XiangqiPosition::from_fen(&head[1..].join(" "))
                .unwrap_or_else(|_| XiangqiPosition::default())
        } else {
            XiangqiPosition::default()
        };
        if let Some(index) = moves_at {
            for text in &tokens[index + 1..] {
                if let Ok(mv) = XiangqiMove::from_str(text) {
                    if let Ok(next) = parsed.apply_legal(mv) {
                        parsed = next;
                    }
                }
            }
        }
        self.position = parsed;
    }

    fn handle_setoption(&mut self, rest: &str) -> Option<(EngineOption, String)> {
        let (name, value) = match rest.find(" value ") {
            Some(pos) => (&rest[..pos], &rest[pos + " value ".len()..]),
            None => (rest, ""),
        };
        let name_lower = name.to_ascii_lowercase();
        match name_lower.as_str() {
            "threads" => self.threads = value.parse().unwrap_or(self.threads),
            "hash" => self.hash_mb = value.parse().unwrap_or(self.hash_mb),
            "ponder" => self.ponder = value == "true",
            "style" => {
                if ["solid", "aggressive", "first", "last", "random"].contains(&value) {
                    self.style = value.to_string();
                }
            }
            "seed" => self.seed = value.parse().unwrap_or(self.seed),
            "label" => self.label = value.to_string(),
            "reset counter" => {
                self.forced_index = 0;
                self.emitted = 0;
                self.searches = 0;
            }
            _ => {}
        }
        let schema = option_lines("solid")
            .iter()
            .filter_map(|line| parse_option_line(line))
            .find(|option| option.name.eq_ignore_ascii_case(name.trim()));
        schema.map(|option| (option, value.to_string()))
    }

    fn handle_go(&mut self, rest: &str) {
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        let pondering = tokens.iter().any(|token| *token == "ponder");
        self.search_moves = tokens
            .iter()
            .position(|token| *token == "searchmoves")
            .map(|index| tokens[index + 1..].iter().map(|s| s.to_string()).collect());
        // UCCI 的 `go time X opptime Y` 没有 `ponder` 时按常规搜索；若请求了
        // `go ponder` 但未给时间，同样直接走一步，保证模拟器不会卡住。
        if pondering {
            self.ponder_starts = self.ponder_starts.saturating_add(1);
            let legal = self.legal();
            let (best, from_script) = self.prepare_bestmove(&legal);
            self.emit_info(&best);
            if self.args.early_ponder_at > 0 && self.ponder_starts == self.args.early_ponder_at {
                self.finish_bestmove(best, from_script, false);
                return;
            }
            self.ponder_move = Some((best, from_script));
            return;
        }
        self.start_normal_search(true);
    }

    fn run(&mut self) {
        let stdin = io::stdin();
        let mut lines = stdin.lock().lines();
        while let Some(Ok(raw)) = lines.next() {
            let line = raw.trim_end_matches('\r').trim();
            if line.is_empty() {
                continue;
            }
            match line {
                "uci" => {
                    out("id name EnginePKMock 0.1");
                    out("id author EnginePK demo");
                    for option in option_lines(&self.style) {
                        out(&option);
                    }
                    out("uciok");
                }
                "ucci" => {
                    self.ucci = true;
                    out("id name EnginePKMock UCCI 0.1");
                    out("id author EnginePK demo");
                    for option in option_lines(&self.style) {
                        out(&option);
                    }
                    out("ucciok");
                }
                "isready" => out("readyok"),
                "ucinewgame" => {
                    self.position = XiangqiPosition::default();
                    self.forced_index = 0;
                    self.ponder_move = None;
                    self.ponder_starts = 0;
                }
                "ponderhit" => {
                    if let Some((best, from_script)) = self.ponder_move.take() {
                        if self.args.delay_ms > 0 {
                            thread::sleep(Duration::from_millis(self.args.delay_ms));
                        }
                        self.finish_bestmove(best, from_script, true);
                    }
                }
                "stop" => {
                    if let Some((best, from_script)) = self.ponder_move.take() {
                        self.finish_bestmove(best, from_script, false);
                    }
                }
                "quit" => break,
                _ if line.starts_with("setoption ") => {
                    let rest = &line["setoption ".len()..];
                    if let Some(rest) = rest.strip_prefix("name ") {
                        if let Some((option, value)) = self.handle_setoption(rest) {
                            let _ = &option;
                            let _ = value;
                        }
                    }
                }
                _ if line.starts_with("position ") => {
                    self.handle_position(&line["position ".len()..]);
                }
                _ if line.starts_with("go") => self.handle_go(&line["go".len()..]),
                _ => {}
            }
        }
    }
}

pub fn run_mock_engine(args: MockArgs) {
    let mut state = MockState::new(args);
    state.run();
}
