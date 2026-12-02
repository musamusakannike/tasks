use chrono::{DateTime, NaiveDate, Timelike, Utc};

use crate::balance;
use crate::models::{Priority, Quest, QuestKind, Task};

#[derive(Debug, Clone, Copy)]
struct QuestTemplate {
    kind: QuestKind,
    title: &'static str,
    target: u32,
    reward_xp: i64,
}

const TEMPLATES: &[QuestTemplate] = &[
    QuestTemplate {
        kind: QuestKind::CompleteTasks,
        title: "Complete 3 tasks",
        target: 3,
        reward_xp: 45,
    },
    QuestTemplate {
        kind: QuestKind::CompleteHighPriority,
        title: "Finish a P1 or P2 task",
        target: 1,
        reward_xp: 50,
    },
    QuestTemplate {
        kind: QuestKind::CompleteFocusSession,
        title: "Complete one 25-min focus session",
        target: 1,
        reward_xp: 55,
    },
    QuestTemplate {
        kind: QuestKind::ClearOverdue,
        title: "Clear an overdue task",
        target: 1,
        reward_xp: 45,
    },
    QuestTemplate {
        kind: QuestKind::FinishBeforeNoon,
        title: "Finish a task before 12:00",
        target: 1,
        reward_xp: 40,
    },
    QuestTemplate {
        kind: QuestKind::CompleteSubtasks,
        title: "Check off 2 subtasks",
        target: 2,
        reward_xp: 35,
    },
    QuestTemplate {
        kind: QuestKind::FocusMinutes,
        title: "Focus for 45 minutes total",
        target: 45,
        reward_xp: 65,
    },
];

/// Deterministic 64-bit hash (SplitMix64) from a date string.
fn seed_from_date(day: NaiveDate) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in day.format("%Y-%m-%d").to_string().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn next_rand(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

/// Generate 3 deterministic daily quests for `day`.
pub fn generate_daily_quests(day: NaiveDate) -> Vec<Quest> {
    let mut rng = seed_from_date(day);
    let mut indices: Vec<usize> = (0..TEMPLATES.len()).collect();

    // Fisher-Yates shuffle
    for i in (1..indices.len()).rev() {
        let j = (next_rand(&mut rng) as usize) % (i + 1);
        indices.swap(i, j);
    }

    indices
        .into_iter()
        .take(balance::DAILY_QUEST_COUNT)
        .enumerate()
        .map(|(slot, idx)| {
            let tpl = TEMPLATES[idx];
            Quest {
                id: format!("q-{}-{}", day.format("%Y%m%d"), slot),
                day,
                kind: tpl.kind,
                title: tpl.title.to_string(),
                target: tpl.target,
                progress: 0,
                reward_xp: tpl.reward_xp,
                completed: false,
            }
        })
        .collect()
}

pub fn title_for_quest(kind: QuestKind, target: u32) -> String {
    match kind {
        QuestKind::CompleteTasks => format!("Complete {target} tasks"),
        QuestKind::CompleteHighPriority => "Finish a P1 or P2 task".to_string(),
        QuestKind::CompleteFocusSession => "Complete one 25-min focus session".to_string(),
        QuestKind::ClearOverdue => "Clear an overdue task".to_string(),
        QuestKind::FinishBeforeNoon => "Finish a task before 12:00".to_string(),
        QuestKind::CompleteSubtasks => format!("Check off {target} subtasks"),
        QuestKind::FocusMinutes => format!("Focus for {target} minutes total"),
    }
}

/// Update daily quests in response to completing a task. Returns IDs of newly completed quests.
pub fn apply_task_completed_to_quests(
    quests: &mut [Quest],
    task: &Task,
    completed_at: DateTime<Utc>,
    was_overdue: bool,
) -> Vec<Quest> {
    let mut newly_completed = Vec::new();
    for q in quests.iter_mut() {
        if q.completed {
            continue;
        }
        let delta = match q.kind {
            QuestKind::CompleteTasks if !task.is_subtask() => 1,
            QuestKind::CompleteHighPriority
                if !task.is_subtask() && matches!(task.priority, Priority::P1 | Priority::P2) =>
            {
                1
            }
            QuestKind::ClearOverdue if was_overdue => 1,
            QuestKind::FinishBeforeNoon if !task.is_subtask() && completed_at.hour() < 12 => 1,
            QuestKind::CompleteSubtasks if task.is_subtask() => 1,
            _ => 0,
        };
        if delta > 0 {
            q.progress = (q.progress + delta).min(q.target);
            if q.progress >= q.target {
                q.completed = true;
                newly_completed.push(q.clone());
            }
        }
    }
    newly_completed
}

/// Update daily quests when a focus session finishes. Returns newly completed quests.
pub fn apply_focus_completed_to_quests(
    quests: &mut [Quest],
    actual_min: u32,
    completed_session: bool,
) -> Vec<Quest> {
    let mut newly_completed = Vec::new();
    for q in quests.iter_mut() {
        if q.completed {
            continue;
        }
        let delta = match q.kind {
            QuestKind::CompleteFocusSession if completed_session && actual_min >= 20 => 1,
            QuestKind::FocusMinutes => actual_min,
            _ => 0,
        };
        if delta > 0 {
            q.progress = (q.progress + delta).min(q.target);
            if q.progress >= q.target {
                q.completed = true;
                newly_completed.push(q.clone());
            }
        }
    }
    newly_completed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quests_are_deterministic_and_unique() {
        let day = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let q1 = generate_daily_quests(day);
        let q2 = generate_daily_quests(day);
        assert_eq!(q1, q2);
        assert_eq!(q1.len(), 3);
        assert_ne!(q1[0].kind, q1[1].kind);
        assert_ne!(q1[1].kind, q1[2].kind);
        assert_ne!(q1[0].kind, q1[2].kind);
    }

    #[test]
    fn quest_progress_and_completion() {
        let day = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let now = DateTime::parse_from_rfc3339("2026-06-15T09:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let mut quests = vec![
            Quest {
                id: "q1".into(),
                day,
                kind: QuestKind::CompleteHighPriority,
                title: "Finish a P1 or P2 task".into(),
                target: 1,
                progress: 0,
                reward_xp: 50,
                completed: false,
            },
            Quest {
                id: "q2".into(),
                day,
                kind: QuestKind::FinishBeforeNoon,
                title: "Finish before 12".into(),
                target: 1,
                progress: 0,
                reward_xp: 40,
                completed: false,
            },
        ];
        let mut t = Task::new("Urgent", now);
        t.priority = Priority::P1;

        let done = apply_task_completed_to_quests(&mut quests, &t, now, false);
        assert_eq!(done.len(), 2);
        assert!(quests.iter().all(|q| q.completed));
    }
}
