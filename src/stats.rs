//! 批量测试统计：Elo 差、置信区间、胜率优势概率（LOS）与 SPRT。
//!
//! 约定：每盘得分 `胜=1、和=0.5、负=0`；Elo 采用标准逻辑曲线
//! `E = 1 / (1 + 10^(-elo/400))`。置信区间用每盘得分的方差做正态近似
//! （95% 默认），样本很少时区间会很宽，这是统计上应有的保守。
//! SPRT 使用三项分布近似：固定观测和棋率 `d`，按 Elo 假设把胜率/负率拆为
//! `w = E - d/2`、`l = 1 - E - d/2`；和棋项在两个假设下概率相同，对 LLR 贡献 0。

use crate::events::{GameResult, ScoreRow};
use serde::{Deserialize, Serialize};

/// SPRT 假设与错误概率。`elo0` 为原假设，`elo1` 为备择假设（例如 0 与 10 Elo）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SprtConfig {
    pub enabled: bool,
    pub elo0: f64,
    pub elo1: f64,
    pub alpha: f64,
    pub beta: f64,
}

impl Default for SprtConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            elo0: 0.0,
            elo1: 10.0,
            alpha: 0.05,
            beta: 0.05,
        }
    }
}

impl SprtConfig {
    pub fn validate(&self) -> Result<(), String> {
        if !self.elo0.is_finite() || !self.elo1.is_finite() {
            return Err("SPRT 的 elo0 / elo1 必须是有限数值".into());
        }
        if self.elo1 <= self.elo0 {
            return Err("SPRT 要求 elo1 > elo0（备择假设应高于原假设）".into());
        }
        if !(0.000_001..=0.2).contains(&self.alpha) || !(0.000_001..=0.2).contains(&self.beta) {
            return Err("SPRT 的 alpha / beta 必须在 0.000001 到 0.2 之间".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SprtDecision {
    Continue,
    AcceptH0,
    AcceptH1,
}

impl SprtDecision {
    pub fn label_zh(self) -> &'static str {
        match self {
            SprtDecision::Continue => "继续",
            SprtDecision::AcceptH0 => "接受 H0",
            SprtDecision::AcceptH1 => "接受 H1",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SprtStatus {
    pub enabled: bool,
    pub elo0: f64,
    pub elo1: f64,
    pub alpha: f64,
    pub beta: f64,
    /// 累计对数似然比。
    pub llr: f64,
    /// 接受 H0（eloh0）的下界与接受 H1 的上界。
    pub lower: f64,
    pub upper: f64,
    pub decision: SprtDecision,
    pub games: u32,
}

/// 单盘结果（红黑引擎 id），用于逐对统计与 SPRT。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameRecord {
    pub red_id: String,
    pub black_id: String,
    pub result: GameResult,
}

/// 单个引擎的总体表现（对所有对手合并）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EngineStats {
    pub engine_id: String,
    pub name: String,
    pub games: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    /// 平均每盘得分（0..=1）。
    pub score_rate: f64,
    /// 相对 50% 的 Elo（即表现分）。全胜/全负时无有限值。
    pub elo: Option<f64>,
    pub elo_low: Option<f64>,
    pub elo_high: Option<f64>,
    /// 置信区间半宽（上下界都为有限值时给出）。
    pub elo_error: Option<f64>,
    /// 真实得分率高于 50% 的概率（0..100）。
    pub los: f64,
}

/// 两个引擎之间的直接交手统计，`a` 为视角方。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PairStats {
    pub a_id: String,
    pub a_name: String,
    pub b_id: String,
    pub b_name: String,
    pub games: u32,
    pub a_wins: u32,
    pub draws: u32,
    pub b_wins: u32,
    pub a_score_rate: f64,
    pub elo: Option<f64>,
    pub elo_low: Option<f64>,
    pub elo_high: Option<f64>,
    pub elo_error: Option<f64>,
    pub los: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MatchStats {
    pub games: u32,
    #[serde(default)]
    pub confidence: f64,
    pub engines: Vec<EngineStats>,
    pub pairs: Vec<PairStats>,
    pub sprt: Option<SprtStatus>,
}

/// 标准 Elo 曲线：期望得分 → Elo 差。
pub fn elo_from_score(score_rate: f64) -> Option<f64> {
    if !(score_rate > 0.0 && score_rate < 1.0) {
        return None;
    }
    Some(-400.0 * (1.0 / score_rate - 1.0).log10())
}

/// 期望得分 → Elo 差。
pub fn expected_score(elo: f64) -> f64 {
    1.0 / (1.0 + 10f64.powf(-elo / 400.0))
}

/// 标准正态分布双尾临界值的常用近似（0.80..0.9999）。
fn z_for_confidence(confidence: f64) -> f64 {
    // 常用精确值；其余用 Abramowitz-Stegun 26.2.23 的分位近似。
    let c = confidence.clamp(0.5, 0.9999);
    let p = (1.0 + c) * 0.5;
    let t = (-2.0 * (1.0 - p).ln()).sqrt();
    let z = t
        - (2.515_517 + 0.802_853 * t + 0.010_328 * t * t)
            / (1.0 + 1.432_788 * t + 0.189_269 * t * t + 0.001_308 * t * t * t);
    z.max(0.0)
}

fn erf_approx(x: f64) -> f64 {
    // Abramowitz-Stegun 7.1.26，误差 < 1.5e-7。
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let y = 1.0
        - (((((1.061_405_429 * t - 1.453_152_027) * t) + 1.421_413_741) * t - 0.284_496_736) * t
            + 0.254_829_592)
            * t
            * (-x * x).exp();
    sign * y
}

fn normal_cdf(x: f64) -> f64 {
    0.5 * (1.0 + erf_approx(x / std::f64::consts::SQRT_2))
}

/// 由 W/D/L 计算平均得分、Elo 及置信区间。
pub fn rate_statistics(
    wins: u32,
    draws: u32,
    losses: u32,
    confidence: f64,
) -> (f64, Option<f64>, Option<f64>, Option<f64>, Option<f64>, f64) {
    let games = wins + draws + losses;
    if games == 0 {
        return (0.0, None, None, None, None, 0.0);
    }
    let n = games as f64;
    let w = wins as f64;
    let d = draws as f64;
    let p = (w + 0.5 * d) / n;
    let mean_sq = (w + 0.25 * d) / n;
    let variance = (mean_sq - p * p).max(0.0);
    let se = (variance / n).sqrt();
    let elo = elo_from_score(p);
    let z = z_for_confidence(confidence);
    let low_score = p - z * se;
    let high_score = p + z * se;
    let elo_low = (low_score > 0.0)
        .then(|| elo_from_score(low_score))
        .flatten();
    let elo_high = (high_score < 1.0)
        .then(|| elo_from_score(high_score))
        .flatten();
    let elo_error = match (elo_low, elo_high) {
        (Some(lo), Some(hi)) => Some(((hi - lo) * 0.5).abs()),
        _ => None,
    };
    let los = if se > 0.0 {
        normal_cdf((p - 0.5) / se) * 100.0
    } else if p > 0.5 {
        100.0
    } else if p < 0.5 {
        0.0
    } else {
        50.0
    };
    (p, elo, elo_low, elo_high, elo_error, los)
}

/// 计算 SPRT 的当前 LLR 与判定。
pub fn sprt_status(config: &SprtConfig, wins: u32, draws: u32, losses: u32) -> Option<SprtStatus> {
    if !config.enabled || config.validate().is_err() {
        return None;
    }
    let games = wins + draws + losses;
    let n = games.max(1) as f64;
    // 观测和棋率仅用于近似三项分布；上限 0.95 避免 w/l 为 0 时 log 无定义。
    let draw_rate = (draws as f64 / n).clamp(0.0, 0.95);
    let e0 = expected_score(config.elo0);
    let e1 = expected_score(config.elo1);
    let w0 = (e0 - draw_rate * 0.5).max(1e-9);
    let l0 = (1.0 - e0 - draw_rate * 0.5).max(1e-9);
    let w1 = (e1 - draw_rate * 0.5).max(1e-9);
    let l1 = (1.0 - e1 - draw_rate * 0.5).max(1e-9);
    let llr = wins as f64 * (w1 / w0).ln() + losses as f64 * (l1 / l0).ln();
    let lower = (config.beta / (1.0 - config.alpha)).ln();
    let upper = ((1.0 - config.beta) / config.alpha).ln();
    let decision = if games == 0 {
        SprtDecision::Continue
    } else if llr >= upper {
        SprtDecision::AcceptH1
    } else if llr <= lower {
        SprtDecision::AcceptH0
    } else {
        SprtDecision::Continue
    };
    Some(SprtStatus {
        enabled: true,
        elo0: config.elo0,
        elo1: config.elo1,
        alpha: config.alpha,
        beta: config.beta,
        llr,
        lower,
        upper,
        decision,
        games,
    })
}

fn engine_entry(row: &ScoreRow, confidence: f64) -> EngineStats {
    let (score_rate, elo, elo_low, elo_high, elo_error, los) =
        rate_statistics(row.wins, row.draws, row.losses, confidence);
    EngineStats {
        engine_id: row.engine_id.clone(),
        name: row.name.clone(),
        games: row.games,
        wins: row.wins,
        draws: row.draws,
        losses: row.losses,
        score_rate,
        elo,
        elo_low,
        elo_high,
        elo_error,
        los,
    }
}

/// 由积分榜和逐盘结果生成完整统计。`results` 可为空（例如旧续赛没有逐盘记录），
/// 此时只给出总体 Elo/CI，不虚构交手对局。
pub fn compute_stats(
    scoreboard: &[ScoreRow],
    results: &[GameRecord],
    confidence: f64,
    sprt: &SprtConfig,
) -> MatchStats {
    let engines: Vec<EngineStats> = scoreboard
        .iter()
        .map(|row| engine_entry(row, confidence))
        .collect();
    let mut pairs: Vec<PairStats> = Vec::new();
    for i in 0..scoreboard.len() {
        for j in (i + 1)..scoreboard.len() {
            let a = &scoreboard[i];
            let b = &scoreboard[j];
            let (mut games, mut a_wins, mut draws, mut b_wins) = (0u32, 0u32, 0u32, 0u32);
            for record in results {
                let a_red = record.red_id == a.engine_id && record.black_id == b.engine_id;
                let a_black = record.black_id == a.engine_id && record.red_id == b.engine_id;
                if !a_red && !a_black {
                    continue;
                }
                games += 1;
                match record.result {
                    GameResult::Draw => draws += 1,
                    GameResult::RedWin if a_red => a_wins += 1,
                    GameResult::BlackWin if a_black => a_wins += 1,
                    _ => b_wins += 1,
                }
            }
            if games == 0 {
                continue;
            }
            let (a_score_rate, elo, elo_low, elo_high, elo_error, los) =
                rate_statistics(a_wins, draws, b_wins, confidence);
            pairs.push(PairStats {
                a_id: a.engine_id.clone(),
                a_name: a.name.clone(),
                b_id: b.engine_id.clone(),
                b_name: b.name.clone(),
                games,
                a_wins,
                draws,
                b_wins,
                a_score_rate,
                elo,
                elo_low,
                elo_high,
                elo_error,
                los,
            });
        }
    }
    // SPRT 只对两方对局定义；多于两个引擎时不给出单一结论。
    let sprt_status = if scoreboard.len() == 2 {
        let a = &scoreboard[0];
        sprt_status(sprt, a.wins, a.draws, a.losses)
    } else {
        None
    };
    let games = engines.iter().map(|e| e.games).sum::<u32>() / 2;
    MatchStats {
        games,
        confidence,
        engines,
        pairs,
        sprt: sprt_status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elo_and_confidence_are_consistent() {
        assert!((elo_from_score(0.5).unwrap()).abs() < 1e-9);
        assert!((elo_from_score(0.75).unwrap() - 190.848).abs() < 0.2);
        assert!((elo_from_score(0.25).unwrap() + 190.848).abs() < 0.2);
        assert!(elo_from_score(0.0).is_none());
        assert!(elo_from_score(1.0).is_none());
        let (p, elo, low, high, err, los) = rate_statistics(60, 80, 60, 0.95);
        assert!((p - 0.5).abs() < 1e-9);
        assert!(elo.unwrap().abs() < 1e-7);
        assert!(low.unwrap() < 0.0 && high.unwrap() > 0.0);
        assert!(err.unwrap() > 0.0);
        assert!((los - 50.0).abs() < 1e-6);
        // 分数越高置信下界越高、LOS 越大。
        let (_, _, low2, _, _, los2) = rate_statistics(75, 60, 45, 0.95);
        assert!(low2 > low);
        assert!(los2 > los);
        // 零盘无统计；全胜/全负 Elo 无限大（None）但 LOS 明确。
        assert!(rate_statistics(0, 0, 0, 0.95).1.is_none());
        let (_, elo, _, _, _, los) = rate_statistics(5, 0, 0, 0.95);
        assert!(elo.is_none());
        assert!((los - 100.0).abs() < 1e-6);
    }

    #[test]
    fn sprt_accepts_strong_hypotheses_and_continues_on_mixed() {
        let cfg = SprtConfig::default();
        assert!(sprt_status(&cfg, 20, 10, 0).is_none());
        let enabled = SprtConfig {
            enabled: true,
            ..cfg
        };
        let strong_win = sprt_status(&enabled, 150, 20, 10).unwrap();
        assert_eq!(strong_win.decision, SprtDecision::AcceptH1);
        assert!(strong_win.llr >= strong_win.upper);
        let strong_loss = sprt_status(&enabled, 10, 20, 150).unwrap();
        assert_eq!(strong_loss.decision, SprtDecision::AcceptH0);
        assert!(strong_loss.llr <= strong_loss.lower);
        let mixed = sprt_status(&enabled, 30, 30, 30).unwrap();
        assert_eq!(mixed.decision, SprtDecision::Continue);
        assert!(mixed.llr < mixed.upper && mixed.llr > mixed.lower);
        // 全和棋没有方向，不会误判。
        assert_eq!(
            sprt_status(&enabled, 0, 100, 0).unwrap().decision,
            SprtDecision::Continue
        );
    }

    #[test]
    fn match_stats_builds_pairwise_elo_and_sprt() {
        let rows = vec![
            ScoreRow {
                engine_id: "a".into(),
                name: "A".into(),
                games: 10,
                wins: 6,
                losses: 2,
                draws: 2,
                points: 7.0,
                red_games: 5,
                black_games: 5,
            },
            ScoreRow {
                engine_id: "b".into(),
                name: "B".into(),
                games: 10,
                wins: 2,
                losses: 6,
                draws: 2,
                points: 3.0,
                red_games: 5,
                black_games: 5,
            },
        ];
        let results = vec![
            GameRecord {
                red_id: "a".into(),
                black_id: "b".into(),
                result: GameResult::RedWin,
            },
            GameRecord {
                red_id: "b".into(),
                black_id: "a".into(),
                result: GameResult::BlackWin,
            },
            GameRecord {
                red_id: "a".into(),
                black_id: "b".into(),
                result: GameResult::Draw,
            },
            GameRecord {
                red_id: "b".into(),
                black_id: "a".into(),
                result: GameResult::RedWin,
            },
        ];
        let stats = compute_stats(&rows, &results, 0.95, &SprtConfig::default());
        assert_eq!(stats.games, 10);
        assert!(!stats.pairs.is_empty());
        let pair = &stats.pairs[0];
        assert_eq!(
            (pair.games, pair.a_wins, pair.draws, pair.b_wins),
            (4, 2, 1, 1)
        );
        assert!((pair.elo.unwrap() - elo_from_score(0.625).unwrap()).abs() < 1e-9);
        assert!(pair.elo_low.is_some());
        assert!(
            pair.elo_high.is_none(),
            "小样本的 95% 区间上界超出 100% 时不虚构有限值"
        );
        assert!(stats.sprt.is_none());
        let enabled = SprtConfig {
            enabled: true,
            ..Default::default()
        };
        assert!(compute_stats(&rows, &results, 0.95, &enabled)
            .sprt
            .is_some());
    }
}
