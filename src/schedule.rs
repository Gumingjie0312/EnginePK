//! 总盘数编排：任意 ≥2 个已选引擎，两两循环；同一对每次相遇交换先后手。

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledGame {
    /// 从 1 开始的对局编号。
    pub number: u32,
    /// 从 1 开始的轮次（每对引擎各下一次为一轮）。
    pub round: u32,
    pub red_id: String,
    pub black_id: String,
}

/// 生成恰好 `total_games` 盘。`selected_ids` 的顺序决定配对顺序。
///
/// 例子（A、B、C）：A-B、A-C、B-C、B-A、C-A、C-B、A-B……
/// 两引擎时即 A-B、B-A、A-B……；不会出现同一引擎对自己。
pub fn build_schedule(
    selected_ids: &[String],
    total_games: u32,
) -> Result<Vec<ScheduledGame>, String> {
    build_schedule_with_swap(selected_ids, total_games, true)
}

/// 与 [`build_schedule`] 相同，但可控制同一对引擎再次相遇时是否交换红黑方。
/// 关闭后，每对引擎始终是 `selected_ids` 中靠前者执红。
pub fn build_schedule_with_swap(
    selected_ids: &[String],
    total_games: u32,
    swap_colors_each_game: bool,
) -> Result<Vec<ScheduledGame>, String> {
    if selected_ids.len() < 2 {
        return Err("至少选择两个引擎才能编排对局".into());
    }
    if total_games == 0 {
        return Err("总盘数必须至少为 1".into());
    }
    let mut unique = selected_ids.to_vec();
    unique.sort();
    unique.dedup();
    if unique.len() != selected_ids.len() {
        return Err("已选引擎列表包含重复 ID".into());
    }

    let mut pairs = Vec::new();
    for i in 0..selected_ids.len() {
        for j in (i + 1)..selected_ids.len() {
            pairs.push((i, j));
        }
    }
    let mut schedule = Vec::with_capacity(total_games as usize);
    for index in 0..total_games {
        let pair_index = index as usize % pairs.len();
        let meeting = index / pairs.len() as u32;
        let (first, second) = pairs[pair_index];
        let (red, black) = if meeting % 2 == 0 || !swap_colors_each_game {
            (first, second)
        } else {
            (second, first)
        };
        schedule.push(ScheduledGame {
            number: index + 1,
            round: meeting + 1,
            red_id: selected_ids[red].clone(),
            black_id: selected_ids[black].clone(),
        });
    }
    Ok(schedule)
}

/// 联赛制总场次：每对引擎交手 `legs` 次（每次一盘，颜色按轮换）。
pub fn league_total_games(engine_count: usize, legs: u32) -> Result<u32, String> {
    if engine_count < 2 {
        return Err("联赛至少需要两个引擎".into());
    }
    if !(1..=4).contains(&legs) {
        return Err("联赛循环次数必须在 1～4 之间".into());
    }
    let pairs = engine_count
        .checked_mul(engine_count.saturating_sub(1))
        .map(|value| value / 2)
        .ok_or_else(|| "联赛引擎数量过大".to_string())?;
    let total = pairs
        .checked_mul(legs as usize)
        .ok_or_else(|| "联赛场次过多".to_string())?;
    u32::try_from(total).map_err(|_| "联赛场次超过上限".to_string())
}

/// 生成真正的联赛轮转赛程（圆桌旋转法）：
/// - 每个“轮”中同一引擎最多出场一次，奇数引擎时每轮有一人轮空；
/// - 单循环每对引擎相遇一次；双循环相遇两次并交换先后手；
/// - 第一循环尽量平衡各引擎的执红次数，之后每个循环反转颜色。
pub fn build_league_schedule(
    selected_ids: &[String],
    legs: u32,
) -> Result<Vec<ScheduledGame>, String> {
    let total = league_total_games(selected_ids.len(), legs)?;
    let mut unique = selected_ids.to_vec();
    unique.sort();
    unique.dedup();
    if unique.len() != selected_ids.len() {
        return Err("已选引擎列表包含重复 ID".into());
    }
    let n = selected_ids.len();
    let even = if n % 2 == 0 { n } else { n + 1 };
    let rounds_per_leg = (even - 1) as u32;
    // 圆桌：0 号种子固定，其余位置每轮顺时针旋转一格；奇数人数时最后一格为轮空。
    let mut order: Vec<Option<usize>> = (0..even)
        .map(|slot| if slot < n { Some(slot) } else { None })
        .collect();
    let mut first_leg: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut red_counts = vec![0u32; n];
    let mut black_counts = vec![0u32; n];
    for _ in 0..rounds_per_leg {
        let mut pairs = Vec::new();
        for i in 0..even / 2 {
            let a = order[i];
            let b = order[even - 1 - i];
            if let (Some(a), Some(b)) = (a, b) {
                // 尽量让执红次数少的引擎执红，第一循环后颜色反转。
                let (red, black) = if red_counts[a] < red_counts[b] {
                    (a, b)
                } else if red_counts[b] < red_counts[a] {
                    (b, a)
                } else if black_counts[a] <= black_counts[b] {
                    (a, b)
                } else {
                    (b, a)
                };
                red_counts[red] += 1;
                black_counts[black] += 1;
                pairs.push((red, black));
            }
        }
        // 轮空者不算执色；保持顺序确定。
        first_leg.push(pairs);
        // 固定 order[0]，把其余元素右移一格。
        if even > 2 {
            let last = order.pop().unwrap();
            order.insert(1, last);
        }
    }
    let mut schedule = Vec::with_capacity(total as usize);
    let mut number = 1u32;
    for leg in 0..legs {
        for (round_in_leg, pairs) in first_leg.iter().enumerate() {
            let round = leg * rounds_per_leg + round_in_leg as u32 + 1;
            for &(red, black) in pairs {
                let (red, black) = if leg % 2 == 0 {
                    (red, black)
                } else {
                    (black, red)
                };
                schedule.push(ScheduledGame {
                    number,
                    round,
                    red_id: selected_ids[red].clone(),
                    black_id: selected_ids[black].clone(),
                });
                number += 1;
            }
        }
    }
    if schedule.len() as u32 != total {
        return Err("联赛赛程生成失败：场次数量不一致".into());
    }
    Ok(schedule)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("e{i}")).collect()
    }

    #[test]
    fn league_round_robin_gives_each_engine_one_game_per_round() {
        let ids = ids(5);
        let schedule = build_league_schedule(&ids, 1).unwrap();
        assert_eq!(schedule.len(), 10);
        let mut rounds = std::collections::BTreeMap::new();
        for game in &schedule {
            assert_ne!(game.red_id, game.black_id);
            rounds.entry(game.round).or_insert_with(Vec::new).push(game);
        }
        assert_eq!(rounds.len(), 5, "五引擎单循环应有 5 轮");
        let mut seen_pairs = std::collections::BTreeSet::new();
        for games in rounds.values() {
            let mut players = std::collections::BTreeSet::new();
            for game in games {
                assert!(players.insert(game.red_id.clone()));
                assert!(players.insert(game.black_id.clone()));
                let pair = if game.red_id < game.black_id {
                    (game.red_id.clone(), game.black_id.clone())
                } else {
                    (game.black_id.clone(), game.red_id.clone())
                };
                assert!(seen_pairs.insert(pair), "单循环每对只能相遇一次");
            }
            assert!(players.len() <= 5);
        }
        assert_eq!(seen_pairs.len(), 10);
    }

    #[test]
    fn league_double_round_robin_swaps_colors_and_groups_rounds() {
        let ids = ids(4);
        let schedule = build_league_schedule(&ids, 2).unwrap();
        assert_eq!(schedule.len(), 12);
        assert_eq!(schedule.iter().map(|g| g.round).max(), Some(6));
        let mut first_meetings = std::collections::BTreeMap::new();
        for game in &schedule {
            let pair = (game.red_id.clone(), game.black_id.clone());
            first_meetings
                .entry(pair)
                .or_insert_with(Vec::new)
                .push(game.round);
        }
        assert_eq!(first_meetings.len(), 12, "两循环每次相遇为一组独立先后手");
        for round in 1..=6 {
            let games: Vec<_> = schedule.iter().filter(|g| g.round == round).collect();
            assert_eq!(games.len(), 2, "四引擎每轮两盘");
            let mut players = std::collections::BTreeSet::new();
            for game in games {
                assert!(players.insert(game.red_id.clone()));
                assert!(players.insert(game.black_id.clone()));
            }
            assert_eq!(players.len(), 4);
        }
        // 同一对引擎第二次相遇时颜色交换。
        for first in schedule.iter().filter(|g| g.round <= 3) {
            let reverse = schedule
                .iter()
                .any(|g| g.red_id == first.black_id && g.black_id == first.red_id && g.round > 3);
            assert!(
                reverse,
                "{} vs {} 第二循环应交换先后手",
                first.red_id, first.black_id
            );
        }
    }

    #[test]
    fn league_total_games_and_validation() {
        assert_eq!(league_total_games(2, 1).unwrap(), 1);
        assert_eq!(league_total_games(2, 2).unwrap(), 2);
        assert_eq!(league_total_games(4, 2).unwrap(), 12);
        assert!(league_total_games(1, 1).is_err());
        assert!(league_total_games(4, 0).is_err());
        assert!(build_league_schedule(&ids(3), 5).is_err());
    }
}
