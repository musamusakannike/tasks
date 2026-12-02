//! Local-first SQLite storage layer for Codiac Tasks.

pub mod migrations;

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use chrono::{DateTime, NaiveDate, Utc};
use codiac_core::models::{
    AchievementRecord, AppSettings, Effort, ExportBundle, FocusSession, Priority, Project, Quest,
    QuestKind, Recurrence, StreakState, Task, TaskStatus, XpEntry,
};
use codiac_core::quests::title_for_quest;
use rusqlite::{params, Connection, OptionalExtension};

pub fn schema_version() -> i32 {
    migrations::LATEST_SCHEMA_VERSION
}

pub struct Database {
    conn: Connection,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create db dir {}", parent.display()))?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("open SQLite database at {}", path.display()))?;
        migrations::migrate(&conn)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        migrations::migrate(&conn)?;
        Ok(Self { conn })
    }

    // -------------------------------------------------------------------------
    // Projects
    // -------------------------------------------------------------------------

    pub fn upsert_project(&self, p: &Project) -> Result<()> {
        self.conn.execute(
            "INSERT INTO projects (id, name, color, icon, archived, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               color = excluded.color,
               icon = excluded.icon,
               archived = excluded.archived",
            params![
                p.id,
                p.name,
                p.color,
                p.icon,
                i32::from(p.archived),
                p.created_at.to_rfc3339()
            ],
        )?;
        Ok(())
    }

    pub fn list_projects(&self, include_archived: bool) -> Result<Vec<Project>> {
        let sql = if include_archived {
            "SELECT id, name, color, icon, archived, created_at FROM projects ORDER BY created_at ASC"
        } else {
            "SELECT id, name, color, icon, archived, created_at FROM projects WHERE archived = 0 ORDER BY created_at ASC"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], |r| {
            Ok(Project {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                icon: r.get(3)?,
                archived: r.get::<_, i32>(4)? != 0,
                created_at: parse_dt(&r.get::<_, String>(5)?),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn delete_project(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM projects WHERE id = ?1", params![id])?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Tasks
    // -------------------------------------------------------------------------

    pub fn upsert_task(&self, t: &Task) -> Result<()> {
        let rec_json = t
            .recurrence
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        self.conn.execute(
            "INSERT INTO tasks (
                id, parent_id, project_id, title, notes, priority, effort,
                estimate_min, due_at, recurrence, status, completed_at, created_at, sort_order
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(id) DO UPDATE SET
                parent_id = excluded.parent_id,
                project_id = excluded.project_id,
                title = excluded.title,
                notes = excluded.notes,
                priority = excluded.priority,
                effort = excluded.effort,
                estimate_min = excluded.estimate_min,
                due_at = excluded.due_at,
                recurrence = excluded.recurrence,
                status = excluded.status,
                completed_at = excluded.completed_at,
                sort_order = excluded.sort_order",
            params![
                t.id,
                t.parent_id,
                t.project_id,
                t.title,
                t.notes,
                t.priority.as_i32(),
                t.effort.as_str(),
                t.estimate_min.map(i64::from),
                t.due_at.map(|d| d.to_rfc3339()),
                rec_json,
                t.status.as_str(),
                t.completed_at.map(|d| d.to_rfc3339()),
                t.created_at.to_rfc3339(),
                t.sort_order
            ],
        )?;
        Ok(())
    }

    pub fn get_task(&self, id: &str) -> Result<Option<Task>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, parent_id, project_id, title, notes, priority, effort,
                    estimate_min, due_at, recurrence, status, completed_at, created_at, sort_order
             FROM tasks WHERE id = ?1",
        )?;
        let res = stmt.query_row(params![id], map_task_row).optional()?;
        Ok(res)
    }

    pub fn list_tasks(&self) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, parent_id, project_id, title, notes, priority, effort,
                    estimate_min, due_at, recurrence, status, completed_at, created_at, sort_order
             FROM tasks
             ORDER BY sort_order ASC, priority ASC, created_at ASC",
        )?;
        let rows = stmt.query_map([], map_task_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn delete_task(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM tasks WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn next_sort_order(&self) -> Result<i64> {
        let max: Option<i64> =
            self.conn
                .query_row("SELECT MAX(sort_order) FROM tasks", [], |r| r.get(0))?;
        Ok(max.unwrap_or(0) + 10)
    }

    // -------------------------------------------------------------------------
    // XP Ledger (append-only)
    // -------------------------------------------------------------------------

    pub fn append_xp(&self, entry: &XpEntry) -> Result<()> {
        self.conn.execute(
            "INSERT INTO xp_ledger (id, ts, delta, reason, ref_task_id, ref_quest_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                entry.id,
                entry.ts.to_rfc3339(),
                entry.delta,
                entry.reason,
                entry.ref_task_id,
                entry.ref_quest_id
            ],
        )?;
        Ok(())
    }

    pub fn list_xp_ledger(&self) -> Result<Vec<XpEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, ts, delta, reason, ref_task_id, ref_quest_id
             FROM xp_ledger ORDER BY ts ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(XpEntry {
                id: r.get(0)?,
                ts: parse_dt(&r.get::<_, String>(1)?),
                delta: r.get(2)?,
                reason: r.get(3)?,
                ref_task_id: r.get(4)?,
                ref_quest_id: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn total_xp(&self) -> Result<i64> {
        let total: i64 =
            self.conn
                .query_row("SELECT COALESCE(SUM(delta), 0) FROM xp_ledger", [], |r| {
                    r.get(0)
                })?;
        Ok(total.max(0))
    }

    /// Net XP currently attributed to a specific task (used for exact reversal on un-complete).
    pub fn net_xp_for_task(&self, task_id: &str) -> Result<i64> {
        let net: i64 = self.conn.query_row(
            "SELECT COALESCE(SUM(delta), 0) FROM xp_ledger WHERE ref_task_id = ?1",
            params![task_id],
            |r| r.get(0),
        )?;
        Ok(net)
    }

    // -------------------------------------------------------------------------
    // Streak State
    // -------------------------------------------------------------------------

    pub fn get_streak_state(&self) -> Result<StreakState> {
        let state = self.conn.query_row(
            "SELECT current, best, last_active_day, freezes FROM streak_state WHERE id = 1",
            [],
            |r| {
                let last_str: Option<String> = r.get(2)?;
                let last_active_day =
                    last_str.and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok());
                Ok(StreakState {
                    current: r.get::<_, u32>(0)?,
                    best: r.get::<_, u32>(1)?,
                    last_active_day,
                    freezes: r.get::<_, u32>(3)?,
                })
            },
        )?;
        Ok(state)
    }

    pub fn save_streak_state(&self, s: &StreakState) -> Result<()> {
        self.conn.execute(
            "UPDATE streak_state SET current = ?1, best = ?2, last_active_day = ?3, freezes = ?4 WHERE id = 1",
            params![
                s.current,
                s.best,
                s.last_active_day.map(|d| d.format("%Y-%m-%d").to_string()),
                s.freezes
            ],
        )?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Quests
    // -------------------------------------------------------------------------

    pub fn get_quests_for_day(&self, day: NaiveDate) -> Result<Vec<Quest>> {
        let day_str = day.format("%Y-%m-%d").to_string();
        let mut stmt = self.conn.prepare(
            "SELECT id, day, kind, target, progress, reward_xp, completed
             FROM quests WHERE day = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![day_str], map_quest_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn list_all_quests(&self) -> Result<Vec<Quest>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, day, kind, target, progress, reward_xp, completed
             FROM quests ORDER BY day ASC, id ASC",
        )?;
        let rows = stmt.query_map([], map_quest_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn upsert_quest(&self, q: &Quest) -> Result<()> {
        self.conn.execute(
            "INSERT INTO quests (id, day, kind, target, progress, reward_xp, completed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
               progress = excluded.progress,
               completed = excluded.completed",
            params![
                q.id,
                q.day.format("%Y-%m-%d").to_string(),
                q.kind.as_str(),
                q.target,
                q.progress,
                q.reward_xp,
                i32::from(q.completed)
            ],
        )?;
        Ok(())
    }

    pub fn count_completed_quests(&self) -> Result<u32> {
        let c: u32 =
            self.conn
                .query_row("SELECT COUNT(*) FROM quests WHERE completed = 1", [], |r| {
                    r.get(0)
                })?;
        Ok(c)
    }

    // -------------------------------------------------------------------------
    // Achievements
    // -------------------------------------------------------------------------

    pub fn list_achievements(&self) -> Result<Vec<AchievementRecord>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, unlocked_at, progress FROM achievements")?;
        let rows = stmt.query_map([], |r| {
            let unlocked: Option<String> = r.get(1)?;
            Ok(AchievementRecord {
                id: r.get(0)?,
                unlocked_at: unlocked.map(|s| parse_dt(&s)),
                progress: r.get::<_, u32>(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn upsert_achievement(&self, rec: &AchievementRecord) -> Result<()> {
        self.conn.execute(
            "INSERT INTO achievements (id, unlocked_at, progress)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET
               unlocked_at = COALESCE(achievements.unlocked_at, excluded.unlocked_at),
               progress = MAX(achievements.progress, excluded.progress)",
            params![
                rec.id,
                rec.unlocked_at.map(|d| d.to_rfc3339()),
                rec.progress
            ],
        )?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Focus Sessions
    // -------------------------------------------------------------------------

    pub fn insert_focus_session(&self, s: &FocusSession) -> Result<()> {
        self.conn.execute(
            "INSERT INTO focus_sessions (id, task_id, started_at, planned_min, actual_min, completed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                s.id,
                s.task_id,
                s.started_at.to_rfc3339(),
                s.planned_min,
                s.actual_min,
                i32::from(s.completed)
            ],
        )?;
        Ok(())
    }

    pub fn list_focus_sessions(&self) -> Result<Vec<FocusSession>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, task_id, started_at, planned_min, actual_min, completed
             FROM focus_sessions ORDER BY started_at ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(FocusSession {
                id: r.get(0)?,
                task_id: r.get(1)?,
                started_at: parse_dt(&r.get::<_, String>(2)?),
                planned_min: r.get::<_, u32>(3)?,
                actual_min: r.get::<_, u32>(4)?,
                completed: r.get::<_, i32>(5)? != 0,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    // -------------------------------------------------------------------------
    // Settings
    // -------------------------------------------------------------------------

    pub fn load_settings(&self) -> Result<AppSettings> {
        let mut stmt = self.conn.prepare("SELECT key, value FROM settings")?;
        let mut map: HashMap<String, String> = HashMap::new();
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (k, v) = row?;
            map.insert(k, v);
        }
        if let Some(json) = map.get("app_settings") {
            if let Ok(parsed) = serde_json::from_str::<AppSettings>(json) {
                return Ok(parsed);
            }
        }
        Ok(AppSettings::default())
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<()> {
        let json = serde_json::to_string(settings)?;
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES ('app_settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json],
        )?;
        Ok(())
    }

    pub fn get_setting_raw(&self, key: &str) -> Result<Option<String>> {
        let val = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(val)
    }

    pub fn set_setting_raw(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Export / Import / Reset
    // -------------------------------------------------------------------------

    pub fn export_bundle(&self, now: DateTime<Utc>) -> Result<ExportBundle> {
        Ok(ExportBundle {
            schema_version: schema_version(),
            exported_at: now,
            projects: self.list_projects(true)?,
            tasks: self.list_tasks()?,
            xp_ledger: self.list_xp_ledger()?,
            streak_state: self.get_streak_state()?,
            quests: self.list_all_quests()?,
            achievements: self.list_achievements()?,
            focus_sessions: self.list_focus_sessions()?,
            settings: self.load_settings()?,
        })
    }

    pub fn reset_all_data(&mut self) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute_batch(
            "DELETE FROM tasks;
             DELETE FROM projects;
             DELETE FROM xp_ledger;
             DELETE FROM quests;
             DELETE FROM achievements;
             DELETE FROM focus_sessions;
             DELETE FROM settings;
             UPDATE streak_state SET current = 0, best = 0, last_active_day = NULL, freezes = 0 WHERE id = 1;",
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn import_bundle(&mut self, bundle: &ExportBundle) -> Result<()> {
        self.reset_all_data()?;
        for p in &bundle.projects {
            self.upsert_project(p)?;
        }
        // Insert parents before subtasks so FK constraint on parent_id is satisfied.
        for t in bundle.tasks.iter().filter(|t| t.parent_id.is_none()) {
            self.upsert_task(t)?;
        }
        for t in bundle.tasks.iter().filter(|t| t.parent_id.is_some()) {
            self.upsert_task(t)?;
        }
        for e in &bundle.xp_ledger {
            self.append_xp(e)?;
        }
        self.save_streak_state(&bundle.streak_state)?;
        for q in &bundle.quests {
            self.upsert_quest(q)?;
        }
        for a in &bundle.achievements {
            self.upsert_achievement(a)?;
        }
        for f in &bundle.focus_sessions {
            self.insert_focus_session(f)?;
        }
        self.save_settings(&bundle.settings)?;
        Ok(())
    }
}

fn parse_dt(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s)
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| DateTime::UNIX_EPOCH)
}

fn map_task_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    let rec_str: Option<String> = r.get(9)?;
    let recurrence = rec_str.and_then(|s| serde_json::from_str::<Recurrence>(&s).ok());
    let due_str: Option<String> = r.get(8)?;
    let comp_str: Option<String> = r.get(11)?;
    let est: Option<i64> = r.get(7)?;
    Ok(Task {
        id: r.get(0)?,
        parent_id: r.get(1)?,
        project_id: r.get(2)?,
        title: r.get(3)?,
        notes: r.get(4)?,
        priority: Priority::from_i32(r.get(5)?),
        effort: Effort::from_str_code(&r.get::<_, String>(6)?),
        estimate_min: est.map(|v| v.max(0) as u32),
        due_at: due_str.map(|s| parse_dt(&s)),
        recurrence,
        status: TaskStatus::from_str_code(&r.get::<_, String>(10)?),
        completed_at: comp_str.map(|s| parse_dt(&s)),
        created_at: parse_dt(&r.get::<_, String>(12)?),
        sort_order: r.get(13)?,
    })
}

fn map_quest_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Quest> {
    let day_str: String = r.get(1)?;
    let day = NaiveDate::parse_from_str(&day_str, "%Y-%m-%d")
        .unwrap_or_else(|_| NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    let kind = QuestKind::from_str_code(&r.get::<_, String>(2)?);
    let target: u32 = r.get(3)?;
    Ok(Quest {
        id: r.get(0)?,
        day,
        kind,
        title: title_for_quest(kind, target),
        target,
        progress: r.get(4)?,
        reward_xp: r.get(5)?,
        completed: r.get::<_, i32>(6)? != 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use codiac_core::quests::generate_daily_quests;

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-06-15T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn round_trip_crud_and_export_import() {
        let db = Database::open_in_memory().unwrap();
        let proj = Project::new("Deep Space", "#7C5CFF", now());
        db.upsert_project(&proj).unwrap();

        let mut task = Task::new("Build propulsion", now());
        task.project_id = Some(proj.id.clone());
        task.priority = Priority::P1;
        task.effort = Effort::L;
        db.upsert_task(&task).unwrap();

        let mut sub = Task::new("Test thruster", now());
        sub.parent_id = Some(task.id.clone());
        db.upsert_task(&sub).unwrap();

        db.append_xp(&XpEntry {
            id: "xp-1".into(),
            ts: now(),
            delta: 100,
            reason: "task".into(),
            ref_task_id: Some(task.id.clone()),
            ref_quest_id: None,
        })
        .unwrap();
        assert_eq!(db.total_xp().unwrap(), 100);
        assert_eq!(db.net_xp_for_task(&task.id).unwrap(), 100);

        let quests = generate_daily_quests(now().date_naive());
        for q in &quests {
            db.upsert_quest(q).unwrap();
        }
        assert_eq!(db.get_quests_for_day(now().date_naive()).unwrap().len(), 3);

        let bundle = db.export_bundle(now()).unwrap();
        let json = serde_json::to_string(&bundle).unwrap();
        let decoded: ExportBundle = serde_json::from_str(&json).unwrap();

        let mut db2 = Database::open_in_memory().unwrap();
        db2.import_bundle(&decoded).unwrap();
        assert_eq!(db2.list_tasks().unwrap().len(), 2);
        assert_eq!(db2.total_xp().unwrap(), 100);
        assert_eq!(db2.list_projects(true).unwrap().len(), 1);
    }
}
