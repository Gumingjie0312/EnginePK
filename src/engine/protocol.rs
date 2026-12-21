//! 引擎协议差异：UCI 与 UCCI（中国象棋通用接口）。
//!
//! 两者共享 `id` / `option` / `isready` / `bestmove` / `info` 等大部分格式，
//! 主要差异是握手词 `uci`/`ucci`、`go` 的时限字段（UCI 用 wtime/btime，
//! UCCI 用 time/opptime）以及 UCCI 的分数行常省略 `cp` 关键字。

use crate::variant::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Protocol {
    #[default]
    Uci,
    Ucci,
}

impl Protocol {
    pub fn parse(text: &str) -> Self {
        if text.eq_ignore_ascii_case("ucci") {
            Protocol::Ucci
        } else {
            Protocol::Uci
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Protocol::Uci => "uci",
            Protocol::Ucci => "ucci",
        }
    }

    pub fn handshake(self) -> &'static str {
        match self {
            Protocol::Uci => "uci",
            Protocol::Ucci => "ucci",
        }
    }

    pub fn handshake_ok(self) -> &'static str {
        match self {
            Protocol::Uci => "uciok",
            Protocol::Ucci => "ucciok",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Protocol::Uci => "UCI",
            Protocol::Ucci => "UCCI",
        }
    }

    /// 新对局通知。UCCI 引擎通常不识别 `ucinewgame`，用 `isready` 同步即可。
    pub fn new_game(self) -> Option<&'static str> {
        match self {
            Protocol::Uci => Some("ucinewgame"),
            Protocol::Ucci => None,
        }
    }

    /// 搜索命令。`remaining_ms[0]` 为红方、`[1]` 为黑方，`side` 为当前行棋方。
    pub fn go_command(
        self,
        side: Color,
        remaining_ms: [u64; 2],
        increment_ms: u64,
        move_time_ms: Option<u64>,
        ponder: bool,
    ) -> String {
        let mine = remaining_ms[side.index()];
        let theirs = remaining_ms[side.opposite().index()];
        let budget = move_time_ms.map_or(mine, |limit| mine.min(limit));
        match self {
            Protocol::Uci => {
                let mut cmd = String::from("go");
                if ponder {
                    cmd.push_str(" ponder");
                }
                cmd.push_str(&format!(
                    " wtime {} btime {} winc {} binc {}",
                    remaining_ms[0], remaining_ms[1], increment_ms, increment_ms
                ));
                if let Some(ms) = move_time_ms {
                    cmd.push_str(&format!(" movetime {ms}"));
                }
                cmd
            }
            Protocol::Ucci => {
                let mut cmd = String::from("go");
                if ponder {
                    cmd.push_str(" ponder");
                }
                // UCCI：time 为行棋方剩余时间，opptime 为对手剩余时间（毫秒）。
                cmd.push_str(&format!(
                    " time {} opptime {} increment {}",
                    budget, theirs, increment_ms
                ));
                cmd
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_commands_match_uci_and_ucci_rules() {
        let uci = Protocol::parse("UCI");
        assert_eq!(uci, Protocol::Uci);
        assert_eq!(uci.handshake(), "uci");
        assert_eq!(uci.handshake_ok(), "uciok");
        assert_eq!(uci.new_game(), Some("ucinewgame"));
        let go = uci.go_command(Color::Red, [10_000, 20_000], 1_000, None, false);
        assert_eq!(go, "go wtime 10000 btime 20000 winc 1000 binc 1000");
        let go = uci.go_command(Color::Black, [10_000, 20_000], 1_000, Some(500), true);
        assert!(
            go.starts_with("go ponder wtime 10000 btime 20000 winc 1000 binc 1000 movetime 500")
        );

        let ucci = Protocol::parse("ucci");
        assert_eq!(ucci, Protocol::Ucci);
        assert_eq!(ucci.handshake(), "ucci");
        assert_eq!(ucci.handshake_ok(), "ucciok");
        assert_eq!(ucci.new_game(), None);
        let go = ucci.go_command(Color::Black, [10_000, 20_000], 1_000, None, false);
        assert_eq!(go, "go time 20000 opptime 10000 increment 1000");
        let go = ucci.go_command(Color::Red, [10_000, 20_000], 0, Some(800), false);
        assert_eq!(go, "go time 800 opptime 20000 increment 0");
    }
}
