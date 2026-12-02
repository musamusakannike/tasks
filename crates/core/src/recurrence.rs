use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Timelike, Utc, Weekday};

use crate::models::{Recurrence, Task, TaskStatus};
use uuid::Uuid;

/// Compute the next due timestamp after `from` for a given recurrence rule.
pub fn next_occurrence(from: DateTime<Utc>, rule: Recurrence) -> DateTime<Utc> {
    match rule {
        Recurrence::Daily => from + Duration::days(1),
        Recurrence::Weekdays => {
            let mut next = from + Duration::days(1);
            while matches!(next.weekday(), Weekday::Sat | Weekday::Sun) {
                next += Duration::days(1);
            }
            next
        }
        Recurrence::Weekly => from + Duration::days(7),
        Recurrence::Monthly => add_one_month(from),
        Recurrence::EveryNDays(n) => from + Duration::days(i64::from(n.max(1))),
    }
}

fn add_one_month(dt: DateTime<Utc>) -> DateTime<Utc> {
    let (year, month) = if dt.month() == 12 {
        (dt.year() + 1, 1)
    } else {
        (dt.year(), dt.month() + 1)
    };
    let last_day = days_in_month(year, month);
    let day = dt.day().min(last_day);
    let date = NaiveDate::from_ymd_opt(year, month, day).expect("valid date");
    let naive = date
        .and_hms_opt(dt.hour(), dt.minute(), dt.second())
        .expect("valid time");
    Utc.from_utc_datetime(&naive)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let next_month = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    };
    (next_month.unwrap() - Duration::days(1)).day()
}

/// If `task` has a recurrence rule, spawn the next open task instance.
pub fn spawn_next_instance(task: &Task, completed_at: DateTime<Utc>) -> Option<Task> {
    let rule = task.recurrence?;
    let base = task.due_at.unwrap_or(completed_at);
    let next_due = next_occurrence(base, rule);

    let mut next = task.clone();
    next.id = Uuid::new_v4().to_string();
    next.status = TaskStatus::Open;
    next.completed_at = None;
    next.created_at = completed_at;
    next.due_at = Some(next_due);
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn recurrence_rules() {
        // Friday 2026-06-12 -> Weekdays jumps to Monday 2026-06-15
        let fri = dt("2026-06-12T09:00:00Z");
        assert_eq!(
            next_occurrence(fri, Recurrence::Weekdays),
            dt("2026-06-15T09:00:00Z")
        );

        // Jan 31 -> Monthly clamps to Feb 28
        let jan31 = dt("2026-01-31T10:00:00Z");
        assert_eq!(
            next_occurrence(jan31, Recurrence::Monthly),
            dt("2026-02-28T10:00:00Z")
        );

        assert_eq!(
            next_occurrence(fri, Recurrence::EveryNDays(3)),
            dt("2026-06-15T09:00:00Z")
        );
    }

    #[test]
    fn spawn_next_creates_open_instance() {
        let now = dt("2026-06-15T10:00:00Z");
        let mut t = Task::new("Standup", now);
        t.due_at = Some(now);
        t.recurrence = Some(Recurrence::Daily);
        t.status = TaskStatus::Completed;

        let next = spawn_next_instance(&t, now).unwrap();
        assert_ne!(next.id, t.id);
        assert_eq!(next.status, TaskStatus::Open);
        assert_eq!(next.due_at, Some(dt("2026-06-16T10:00:00Z")));
    }
}
