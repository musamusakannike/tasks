use std::collections::HashMap;
use std::sync::OnceLock;

use chrono::{DateTime, Timelike, Utc};

use crate::models::{AchievementDef, AchievementRecord};

const ACHIEVEMENTS_JSON: &str = include_str!("../data/achievements.json");

static CATALOG: OnceLock<Vec<AchievementDef>> = OnceLock::new();

/// Return the static catalog of all defined achievements.
pub fn catalog() -> &'static [AchievementDef] {
    CATALOG.get_or_init(|| {
        serde_json::from_str(ACHIEVEMENTS_JSON).expect("embedded achievements.json must be valid")
    })
}

#[derive(Debug, Clone, Default)]
pub struct AchievementSnapshot {
    pub total_tasks_completed: u32,
    pub total_p1_completed: u32,
    pub current_streak: u32,
    pub best_streak: u32,
    pub total_focus_sessions: u32,
    pub total_focus_minutes: u32,
    pub focus_minutes_today: u32,
    pub total_quests_completed: u32,
    pub quests_completed_today: u32,
    pub level: u32,
    pub open_today_count: u32,
    pub overdue_count: u32,
    pub tasks_completed_today: u32,
    pub active_projects_count: u32,
    pub idle_days_before_today: i64,
    pub just_completed_task_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
pub struct AchievementEvalResult {
    pub updated_records: Vec<AchievementRecord>,
    pub newly_unlocked: Vec<AchievementDef>,
}

/// Evaluate all achievements against `snap`, returning updated records and any
/// newly unlocked achievements.
pub fn evaluate_achievements(
    existing: &[AchievementRecord],
    snap: &AchievementSnapshot,
    now: DateTime<Utc>,
) -> AchievementEvalResult {
    let by_id: HashMap<&str, &AchievementRecord> =
        existing.iter().map(|r| (r.id.as_str(), r)).collect();

    let mut updated_records = Vec::with_capacity(catalog().len());
    let mut newly_unlocked = Vec::new();

    for def in catalog() {
        let prev = by_id.get(def.id.as_str()).copied();
        if let Some(rec) = prev {
            if rec.unlocked_at.is_some() {
                updated_records.push(rec.clone());
                continue;
            }
        }

        let current_progress = progress_for(def.id.as_str(), snap);
        let prev_progress = prev.map(|r| r.progress).unwrap_or(0);
        let best_progress = current_progress.max(prev_progress).min(def.target);

        let unlocked = best_progress >= def.target;
        let rec = AchievementRecord {
            id: def.id.clone(),
            unlocked_at: if unlocked { Some(now) } else { None },
            progress: best_progress,
        };

        if unlocked {
            newly_unlocked.push(def.clone());
        }
        updated_records.push(rec);
    }

    AchievementEvalResult {
        updated_records,
        newly_unlocked,
    }
}

fn progress_for(id: &str, snap: &AchievementSnapshot) -> u32 {
    let streak = snap.current_streak.max(snap.best_streak);
    match id {
        "first_blood" | "tasks_10" | "tasks_50" | "tasks_100" | "tasks_500" => {
            snap.total_tasks_completed
        }
        "streak_3" | "streak_7" | "streak_30" | "streak_100" => streak,
        "focus_first" | "focus_10" => snap.total_focus_sessions,
        "focus_marathon" => snap.focus_minutes_today,
        "focus_1000_min" => snap.total_focus_minutes,
        "p1_slayer" => snap.total_p1_completed,
        "quest_hunter" => snap.total_quests_completed,
        "quest_sweep" => snap.quests_completed_today,
        "level_5" | "level_15" | "level_30" => snap.level,
        "inbox_zero" => {
            if snap.tasks_completed_today > 0 && snap.open_today_count == 0 {
                1
            } else {
                0
            }
        }
        "perfectionist" => {
            if snap.overdue_count == 0 {
                snap.tasks_completed_today
            } else {
                0
            }
        }
        "early_bird" => match snap.just_completed_task_at {
            Some(ts) if ts.hour() < 7 => 1,
            _ => 0,
        },
        "night_owl" => match snap.just_completed_task_at {
            Some(ts) if ts.hour() < 4 => 1,
            _ => 0,
        },
        "comeback" => {
            if snap.just_completed_task_at.is_some() && snap.idle_days_before_today >= 7 {
                1
            } else {
                0
            }
        }
        "architect" => snap.active_projects_count,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_loads_25_achievements() {
        let defs = catalog();
        assert_eq!(defs.len(), 25);
        assert!(defs.iter().any(|d| d.hidden));
    }

    #[test]
    fn unlocks_first_blood_and_night_owl() {
        let now = DateTime::parse_from_rfc3339("2026-06-15T01:30:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let snap = AchievementSnapshot {
            total_tasks_completed: 1,
            tasks_completed_today: 1,
            open_today_count: 0,
            just_completed_task_at: Some(now),
            ..Default::default()
        };
        let res = evaluate_achievements(&[], &snap, now);
        let ids: Vec<&str> = res.newly_unlocked.iter().map(|d| d.id.as_str()).collect();
        assert!(ids.contains(&"first_blood"));
        assert!(ids.contains(&"night_owl"));
        assert!(ids.contains(&"inbox_zero"));
    }
}
