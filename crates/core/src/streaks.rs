use chrono::{DateTime, Duration, NaiveDate, Timelike, Utc};

use crate::balance;
use crate::models::StreakState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreakUpdateOutcome {
    pub state: StreakState,
    pub extended: bool,
    pub freeze_used: bool,
    pub freeze_earned: bool,
    pub idle_days_before: i64,
}

/// Compute the logical calendar date for `ts`, shifting backwards when the hour
/// is earlier than `day_start_hour` (default 4 AM so late-night work counts for
/// the previous day).
pub fn logical_day(ts: DateTime<Utc>, day_start_hour: u32) -> NaiveDate {
    let hour = ts.hour();
    let date = ts.date_naive();
    if hour < day_start_hour {
        date - Duration::days(1)
    } else {
        date
    }
}

/// Reconcile a streak when the user opens the app or completes a task on `today`.
/// `tasks_completed_today` is the count of completed top-level tasks on `today`.
pub fn evaluate_streak(
    prev: &StreakState,
    today: NaiveDate,
    tasks_completed_today: u32,
    daily_goal: u32,
) -> StreakUpdateOutcome {
    let goal = daily_goal.clamp(1, balance::MAX_DAILY_GOAL);
    let mut state = prev.clone();
    let mut freeze_used = false;
    let mut freeze_earned = false;
    let mut extended = false;

    let idle_days_before = match prev.last_active_day {
        Some(last) => (today - last).num_days().max(0),
        None => 0,
    };

    // First, check if any days were missed before today.
    if let Some(last) = state.last_active_day {
        let gap = (today - last).num_days();
        if gap > 1 {
            let missed = (gap - 1) as u32;
            if state.freezes >= missed {
                state.freezes -= missed;
                freeze_used = true;
            } else {
                // Streak broken
                state.current = 0;
            }
        }
    }

    // Now check if today's daily goal has been met.
    if tasks_completed_today >= goal && state.last_active_day != Some(today) {
        state.current += 1;
        state.last_active_day = Some(today);
        if state.current > state.best {
            state.best = state.current;
        }
        extended = true;

        // Earn 1 streak freeze every 7 consecutive days (max 2).
        if state.current > 0
            && state
                .current
                .is_multiple_of(balance::FREEZE_EARN_INTERVAL_DAYS)
            && state.freezes < balance::MAX_STREAK_FREEZES
        {
            state.freezes += 1;
            freeze_earned = true;
        }
    }

    StreakUpdateOutcome {
        state,
        extended,
        freeze_used,
        freeze_earned,
        idle_days_before,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn logical_day_respects_day_start_hour() {
        let late_night = DateTime::parse_from_rfc3339("2026-06-15T02:30:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(logical_day(late_night, 4), d(2026, 6, 14));

        let morning = DateTime::parse_from_rfc3339("2026-06-15T04:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(logical_day(morning, 4), d(2026, 6, 15));
    }

    #[test]
    fn streak_extends_and_earns_freeze_on_day_7() {
        let mut s = StreakState::default();
        for offset in 0..7 {
            let day = d(2026, 6, 1) + Duration::days(offset);
            let out = evaluate_streak(&s, day, 1, 1);
            assert!(out.extended);
            if offset == 6 {
                assert!(out.freeze_earned);
                assert_eq!(out.state.freezes, 1);
            }
            s = out.state;
        }
        assert_eq!(s.current, 7);
        assert_eq!(s.best, 7);
    }

    #[test]
    fn streak_freeze_auto_consumed_on_missed_day() {
        let s = StreakState {
            current: 7,
            best: 7,
            last_active_day: Some(d(2026, 6, 7)),
            freezes: 1,
        };
        // Skipped June 8, active on June 9
        let out = evaluate_streak(&s, d(2026, 6, 9), 1, 1);
        assert!(out.freeze_used);
        assert!(out.extended);
        assert_eq!(out.state.current, 8);
        assert_eq!(out.state.freezes, 0);
    }

    #[test]
    fn streak_resets_without_enough_freezes() {
        let s = StreakState {
            current: 5,
            best: 10,
            last_active_day: Some(d(2026, 6, 1)),
            freezes: 0,
        };
        let out = evaluate_streak(&s, d(2026, 6, 4), 1, 1);
        assert!(!out.freeze_used);
        assert!(out.extended);
        assert_eq!(out.state.current, 1);
        assert_eq!(out.state.best, 10);
        assert_eq!(out.idle_days_before, 3);
    }
}
