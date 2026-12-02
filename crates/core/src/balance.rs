//! Central balance table for all tunable gamification constants.

/// Base XP awarded by task priority (P1 highest, P4 lowest).
pub const XP_BASE_P1: i64 = 50;
pub const XP_BASE_P2: i64 = 35;
pub const XP_BASE_P3: i64 = 20;
pub const XP_BASE_P4: i64 = 10;

/// Effort multipliers applied to base task XP.
pub const EFFORT_MULT_S: f64 = 1.0;
pub const EFFORT_MULT_M: f64 = 1.5;
pub const EFFORT_MULT_L: f64 = 2.0;

/// Flat XP for completing a subtask.
pub const XP_SUBTASK: i64 = 5;

/// Bonus fraction when a task with a due date is completed before it is due (+10%).
pub const ON_TIME_BONUS_RATE: f64 = 0.10;

/// Streak bonus per consecutive active day (+2% per day, capped at +25%).
pub const STREAK_BONUS_PER_DAY: f64 = 0.02;
pub const STREAK_BONUS_CAP: f64 = 0.25;

/// Anti-spam: soft daily XP cap. Above this threshold, additional XP is scaled by 50%.
pub const DAILY_XP_SOFT_CAP: i64 = 400;
pub const DAILY_XP_OVER_CAP_MULT: f64 = 0.50;

/// Anti-spam: tasks completed within this many seconds of creation earn 25% XP.
pub const QUICK_COMPLETE_THRESHOLD_SECS: i64 = 10;
pub const QUICK_COMPLETE_MULT: f64 = 0.25;

/// Level curve: `xp_to_next(level) = round(LEVEL_BASE_XP * level^LEVEL_EXPONENT)`.
pub const LEVEL_BASE_XP: f64 = 100.0;
pub const LEVEL_EXPONENT: f64 = 1.4;

/// Streaks & freezes.
pub const DEFAULT_DAILY_GOAL: u32 = 1;
pub const MAX_DAILY_GOAL: u32 = 10;
pub const DEFAULT_DAY_START_HOUR: u32 = 4;
pub const FREEZE_EARN_INTERVAL_DAYS: u32 = 7;
pub const MAX_STREAK_FREEZES: u32 = 2;

/// Daily quests.
pub const DAILY_QUEST_COUNT: usize = 3;

/// Focus timer XP rules.
pub const FOCUS_XP_PER_MINUTE: i64 = 1;
pub const FOCUS_COMPLETION_BONUS_XP: i64 = 10;
pub const FOCUS_MIN_ABANDON_RATIO: f64 = 0.50;

/// Default Pomodoro durations (in minutes).
pub const DEFAULT_FOCUS_MINUTES: u32 = 25;
pub const DEFAULT_SHORT_BREAK_MINUTES: u32 = 5;
pub const DEFAULT_LONG_BREAK_MINUTES: u32 = 15;

/// Cosmic rank titles mapped to minimum level thresholds.
pub const RANK_THRESHOLDS: &[(u32, &str)] = &[
    (1, "Stargazer"),
    (3, "Navigator"),
    (6, "Pathfinder"),
    (10, "Voyager"),
    (15, "Astronomer"),
    (21, "Constellation"),
    (28, "Nova"),
    (36, "Supernova"),
    (45, "Cosmic Legend"),
];
