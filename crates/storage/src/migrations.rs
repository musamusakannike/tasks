use anyhow::{Context, Result};
use rusqlite::Connection;

pub const LATEST_SCHEMA_VERSION: i32 = 1;

const MIGRATION_V1: &str = r#"
CREATE TABLE IF NOT EXISTS projects (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    color TEXT NOT NULL,
    icon TEXT NOT NULL DEFAULT 'projects',
    archived INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS tasks (
    id TEXT PRIMARY KEY NOT NULL,
    parent_id TEXT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    project_id TEXT NULL REFERENCES projects(id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    notes TEXT NOT NULL DEFAULT '',
    priority INTEGER NOT NULL DEFAULT 4 CHECK(priority BETWEEN 1 AND 4),
    effort TEXT NOT NULL DEFAULT 'S' CHECK(effort IN ('S', 'M', 'L')),
    estimate_min INTEGER NULL,
    due_at TEXT NULL,
    recurrence TEXT NULL,
    status TEXT NOT NULL DEFAULT 'open' CHECK(status IN ('open', 'completed', 'archived')),
    completed_at TEXT NULL,
    created_at TEXT NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_tasks_status ON tasks(status);
CREATE INDEX IF NOT EXISTS idx_tasks_due_at ON tasks(due_at);
CREATE INDEX IF NOT EXISTS idx_tasks_project_id ON tasks(project_id);
CREATE INDEX IF NOT EXISTS idx_tasks_parent_id ON tasks(parent_id);

CREATE TABLE IF NOT EXISTS xp_ledger (
    id TEXT PRIMARY KEY NOT NULL,
    ts TEXT NOT NULL,
    delta INTEGER NOT NULL,
    reason TEXT NOT NULL,
    ref_task_id TEXT NULL,
    ref_quest_id TEXT NULL
);

CREATE INDEX IF NOT EXISTS idx_xp_ledger_ts ON xp_ledger(ts);
CREATE INDEX IF NOT EXISTS idx_xp_ledger_ref_task ON xp_ledger(ref_task_id);

CREATE TABLE IF NOT EXISTS streak_state (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    current INTEGER NOT NULL DEFAULT 0,
    best INTEGER NOT NULL DEFAULT 0,
    last_active_day TEXT NULL,
    freezes INTEGER NOT NULL DEFAULT 0
);

INSERT OR IGNORE INTO streak_state (id, current, best, last_active_day, freezes)
VALUES (1, 0, 0, NULL, 0);

CREATE TABLE IF NOT EXISTS quests (
    id TEXT PRIMARY KEY NOT NULL,
    day TEXT NOT NULL,
    kind TEXT NOT NULL,
    target INTEGER NOT NULL,
    progress INTEGER NOT NULL DEFAULT 0,
    reward_xp INTEGER NOT NULL,
    completed INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_quests_day ON quests(day);

CREATE TABLE IF NOT EXISTS achievements (
    id TEXT PRIMARY KEY NOT NULL,
    unlocked_at TEXT NULL,
    progress INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS focus_sessions (
    id TEXT PRIMARY KEY NOT NULL,
    task_id TEXT NULL,
    started_at TEXT NOT NULL,
    planned_min INTEGER NOT NULL,
    actual_min INTEGER NOT NULL,
    completed INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_focus_started_at ON focus_sessions(started_at);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);
"#;

pub fn migrate(conn: &Connection) -> Result<()> {
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
    let current: i32 = conn
        .query_row("PRAGMA user_version;", [], |row| row.get(0))
        .context("read PRAGMA user_version")?;

    if current < 1 {
        conn.execute_batch(MIGRATION_V1)
            .context("apply schema migration v1")?;
        conn.pragma_update(None, "user_version", LATEST_SCHEMA_VERSION)?;
        tracing::info!("Applied SQLite schema migration v1");
    }

    Ok(())
}
