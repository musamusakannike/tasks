use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::balance;
use crate::models::FocusSession;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusPhase {
    Work,
    ShortBreak,
    LongBreak,
}

impl FocusPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Work => "Focus",
            Self::ShortBreak => "Short Break",
            Self::LongBreak => "Long Break",
        }
    }
}

/// Calculate XP earned from a focus session.
/// XP = 1 per focused minute + 10 bonus on completion.
/// Abandoning before 50% of planned duration earns 0 XP.
pub fn calculate_focus_xp(planned_min: u32, actual_min: u32, completed: bool) -> i64 {
    if planned_min == 0 || actual_min == 0 {
        return 0;
    }
    let ratio = actual_min as f64 / planned_min as f64;
    if !completed && ratio < balance::FOCUS_MIN_ABANDON_RATIO {
        return 0;
    }
    let base = i64::from(actual_min) * balance::FOCUS_XP_PER_MINUTE;
    if completed {
        base + balance::FOCUS_COMPLETION_BONUS_XP
    } else {
        base
    }
}

pub fn build_session_record(
    task_id: Option<String>,
    started_at: DateTime<Utc>,
    planned_min: u32,
    actual_min: u32,
    completed: bool,
) -> FocusSession {
    FocusSession {
        id: Uuid::new_v4().to_string(),
        task_id,
        started_at,
        planned_min,
        actual_min,
        completed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_xp_rules() {
        // Completed 25 min -> 25 + 10 = 35
        assert_eq!(calculate_focus_xp(25, 25, true), 35);
        // Abandoned at 10/25 (40% < 50%) -> 0
        assert_eq!(calculate_focus_xp(25, 10, false), 0);
        // Abandoned at 15/25 (60% >= 50%) -> 15 (no completion bonus)
        assert_eq!(calculate_focus_xp(25, 15, false), 15);
    }
}
