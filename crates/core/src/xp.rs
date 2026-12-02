use chrono::{DateTime, Utc};

use crate::balance;
use crate::models::{Effort, Priority, Task, XpEntry};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelProgress {
    pub total_xp: i64,
    pub level: u32,
    pub xp_in_level: i64,
    pub xp_for_next_level: i64,
    pub rank_title: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskXpContext {
    pub completed_at: DateTime<Utc>,
    pub streak_days: u32,
    pub xp_earned_today: i64,
}

/// XP required to advance from `level` to `level + 1`.
/// Formula: `round(100 * level^1.4)`
pub fn xp_to_next(level: u32) -> i64 {
    let lvl = level.max(1) as f64;
    (balance::LEVEL_BASE_XP * lvl.powf(balance::LEVEL_EXPONENT)).round() as i64
}

/// Cosmic rank title for a given level.
pub fn rank_for_level(level: u32) -> &'static str {
    let mut title = balance::RANK_THRESHOLDS[0].1;
    for &(threshold, name) in balance::RANK_THRESHOLDS {
        if level >= threshold {
            title = name;
        }
    }
    title
}

/// Derive level progress from total XP (clamped at >= 0).
pub fn progress_from_total_xp(total_xp: i64) -> LevelProgress {
    let total = total_xp.max(0);
    let mut remaining = total;
    let mut level: u32 = 1;

    loop {
        let needed = xp_to_next(level);
        if remaining >= needed {
            remaining -= needed;
            level += 1;
        } else {
            return LevelProgress {
                total_xp: total,
                level,
                xp_in_level: remaining,
                xp_for_next_level: needed,
                rank_title: rank_for_level(level),
            };
        }
    }
}

/// Derive level progress directly from the append-only XP ledger.
pub fn progress_from_ledger(entries: &[XpEntry]) -> LevelProgress {
    let total: i64 = entries.iter().map(|e| e.delta).sum();
    progress_from_total_xp(total)
}

/// Base XP by priority.
pub fn base_xp_for_priority(priority: Priority) -> i64 {
    match priority {
        Priority::P1 => balance::XP_BASE_P1,
        Priority::P2 => balance::XP_BASE_P2,
        Priority::P3 => balance::XP_BASE_P3,
        Priority::P4 => balance::XP_BASE_P4,
    }
}

/// Effort multiplier.
pub fn effort_multiplier(effort: Effort) -> f64 {
    match effort {
        Effort::S => balance::EFFORT_MULT_S,
        Effort::M => balance::EFFORT_MULT_M,
        Effort::L => balance::EFFORT_MULT_L,
    }
}

/// Calculate XP awarded for completing `task` under `ctx`.
pub fn calculate_task_xp(task: &Task, ctx: TaskXpContext) -> i64 {
    if task.is_subtask() {
        return apply_daily_soft_cap(balance::XP_SUBTASK, ctx.xp_earned_today);
    }

    let base = base_xp_for_priority(task.priority) as f64 * effort_multiplier(task.effort);

    let on_time_mult = match task.due_at {
        Some(due) if ctx.completed_at <= due => 1.0 + balance::ON_TIME_BONUS_RATE,
        _ => 1.0,
    };

    let streak_bonus =
        (ctx.streak_days as f64 * balance::STREAK_BONUS_PER_DAY).min(balance::STREAK_BONUS_CAP);
    let streak_mult = 1.0 + streak_bonus;

    let mut raw = base * on_time_mult * streak_mult;

    // Anti-spam: completing within 10s of creation yields 25% XP.
    let age_secs = (ctx.completed_at - task.created_at).num_seconds();
    if age_secs < balance::QUICK_COMPLETE_THRESHOLD_SECS {
        raw *= balance::QUICK_COMPLETE_MULT;
    }

    let earned = (raw.round() as i64).max(1);
    apply_daily_soft_cap(earned, ctx.xp_earned_today)
}

/// Apply the soft daily XP cap (after 400 XP in a day, further XP is scaled by 50%).
pub fn apply_daily_soft_cap(earned: i64, xp_earned_today: i64) -> i64 {
    if earned <= 0 {
        return 0;
    }
    let already = xp_earned_today.max(0);
    if already >= balance::DAILY_XP_SOFT_CAP {
        return ((earned as f64 * balance::DAILY_XP_OVER_CAP_MULT).round() as i64).max(1);
    }
    let headroom = balance::DAILY_XP_SOFT_CAP - already;
    if earned <= headroom {
        earned
    } else {
        let overflow = earned - headroom;
        let scaled_overflow =
            ((overflow as f64 * balance::DAILY_XP_OVER_CAP_MULT).round() as i64).max(1);
        headroom + scaled_overflow
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn base_time() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-06-15T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn level_curve_and_ranks() {
        assert_eq!(xp_to_next(1), 100);
        assert_eq!(xp_to_next(2), 264);
        assert_eq!(xp_to_next(5), 952);

        let p0 = progress_from_total_xp(0);
        assert_eq!(p0.level, 1);
        assert_eq!(p0.xp_in_level, 0);
        assert_eq!(p0.rank_title, "Stargazer");

        let p1 = progress_from_total_xp(100);
        assert_eq!(p1.level, 2);
        assert_eq!(p1.xp_in_level, 0);

        // Level 5 requires 100 + 264 + 466 + 696 = 1526 XP (~1 week of normal use)
        let to_l5 = xp_to_next(1) + xp_to_next(2) + xp_to_next(3) + xp_to_next(4);
        let p5 = progress_from_total_xp(to_l5);
        assert_eq!(p5.level, 5);
        assert_eq!(p5.rank_title, "Navigator");
        assert_eq!(rank_for_level(45), "Cosmic Legend");
    }

    #[test]
    fn task_xp_priority_effort_on_time_streak() {
        let t0 = base_time();
        let mut task = Task::new("Ship feature", t0);
        task.priority = Priority::P1; // 50
        task.effort = Effort::L; // x2.0 = 100
        task.due_at = Some(t0 + Duration::hours(2));

        let xp = calculate_task_xp(
            &task,
            TaskXpContext {
                completed_at: t0 + Duration::minutes(30), // on-time (+10%)
                streak_days: 10,                          // +20%
                xp_earned_today: 0,
            },
        );
        // 100 * 1.10 * 1.20 = 132
        assert_eq!(xp, 132);
    }

    #[test]
    fn streak_multiplier_caps_at_25_percent() {
        let t0 = base_time();
        let mut task = Task::new("Task", t0);
        task.priority = Priority::P2; // 35
        let xp_20 = calculate_task_xp(
            &task,
            TaskXpContext {
                completed_at: t0 + Duration::minutes(5),
                streak_days: 20, // capped at +25%
                xp_earned_today: 0,
            },
        );
        let xp_100 = calculate_task_xp(
            &task,
            TaskXpContext {
                completed_at: t0 + Duration::minutes(5),
                streak_days: 100,
                xp_earned_today: 0,
            },
        );
        assert_eq!(xp_20, xp_100);
        assert_eq!(xp_20, (35.0_f64 * 1.25).round() as i64);
    }

    #[test]
    fn anti_spam_quick_complete_and_soft_cap() {
        let t0 = base_time();
        let mut task = Task::new("Spam", t0);
        task.priority = Priority::P1; // 50

        // Completed 3s after creation -> 25% of 50 = 12.5 -> 13
        let quick = calculate_task_xp(
            &task,
            TaskXpContext {
                completed_at: t0 + Duration::seconds(3),
                streak_days: 0,
                xp_earned_today: 0,
            },
        );
        assert_eq!(quick, 13);

        // Soft daily cap: already at 400 XP -> 50% of 50 = 25
        let capped = calculate_task_xp(
            &task,
            TaskXpContext {
                completed_at: t0 + Duration::minutes(5),
                streak_days: 0,
                xp_earned_today: 400,
            },
        );
        assert_eq!(capped, 25);

        // Straddling soft cap: 380 today + 50 earned -> 20 full + 15 half = 35
        let straddle = apply_daily_soft_cap(50, 380);
        assert_eq!(straddle, 35);
    }

    #[test]
    fn subtask_flat_xp_and_ledger_reversal() {
        let t0 = base_time();
        let mut sub = Task::new("Sub", t0);
        sub.parent_id = Some("parent-1".to_string());
        let xp = calculate_task_xp(
            &sub,
            TaskXpContext {
                completed_at: t0 + Duration::seconds(1),
                streak_days: 10,
                xp_earned_today: 0,
            },
        );
        assert_eq!(xp, 5);

        let entries = vec![
            XpEntry {
                id: "1".into(),
                ts: t0,
                delta: 50,
                reason: "task".into(),
                ref_task_id: Some("t1".into()),
                ref_quest_id: None,
            },
            XpEntry {
                id: "2".into(),
                ts: t0,
                delta: -50,
                reason: "task_reversal".into(),
                ref_task_id: Some("t1".into()),
                ref_quest_id: None,
            },
        ];
        let prog = progress_from_ledger(&entries);
        assert_eq!(prog.total_xp, 0);
        assert_eq!(prog.level, 1);
    }
}
