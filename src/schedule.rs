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
