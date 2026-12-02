//! Background worker thread owning the SQLite Database.
//! Executes all storage and domain operations without ever blocking the Slint UI thread.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use codiac_core::achievements::{evaluate_achievements, AchievementSnapshot};
use codiac_core::focus::{build_session_record, calculate_focus_xp};
use codiac_core::models::{
    AchievementDef, AchievementRecord, AppSettings, Effort, ExportBundle, FocusSession, Priority,
    Project, Quest, Recurrence, StreakState, Task, TaskStatus, XpEntry,
};
use codiac_core::parser::parse_quick_add;
use codiac_core::quests::{
    apply_focus_completed_to_quests, apply_task_completed_to_quests, generate_daily_quests,
};
use codiac_core::recurrence::spawn_next_instance;
use codiac_core::streaks::{evaluate_streak, logical_day};
use codiac_core::xp::{calculate_task_xp, progress_from_total_xp, LevelProgress, TaskXpContext};
use codiac_storage::Database;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub enum DbCommand {
    LoadAll,
    CompleteOnboarding {
        display_name: String,
        dark_mode: bool,
        accent_preset: i32,
        daily_goal: u32,
    },
    QuickAdd {
        raw: String,
        default_project_id: Option<String>,
    },
    ToggleTask {
        task_id: String,
    },
    UpdateTask {
        id: String,
        title: String,
        notes: String,
        priority: i32,
        effort: String,
        project_id: Option<String>,
        due_text: String,
        recurrence_code: String,
    },
    AddSubtask {
        parent_id: String,
        title: String,
    },
    DeleteTask {
        task_id: String,
    },
    MoveTask {
        task_id: String,
        delta: i32, // -1 up, +1 down
    },
    UndoLast,
    CreateProject {
        name: String,
        color: String,
    },
    DeleteProject {
        id: String,
    },
    RecordFocusSession {
        task_id: Option<String>,
        planned_min: u32,
        actual_min: u32,
        completed: bool,
    },
    SaveSettings(AppSettings),
    ExportJson,
    ImportJson,
    ResetAllData,
}

#[derive(Debug, Clone)]
pub enum UiEvent {
    XpEarned(i64),
    LevelUp {
        level: u32,
        rank: String,
    },
    StreakExtended(u32),
    StreakFreezeUsed,
    AchievementUnlocked(AchievementDef),
    Toast {
        message: String,
        sub: String,
        action: String,
        kind: ToastKind,
    },
    DataStatus(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Undo,
}

#[derive(Debug, Clone)]
pub struct AppSnapshot {
    pub now: DateTime<Utc>,
    pub logical_today: NaiveDate,
    pub settings: AppSettings,
    pub projects: Vec<Project>,
    pub tasks: Vec<Task>,
    pub xp_ledger: Vec<XpEntry>,
    pub level_progress: LevelProgress,
    pub streak: StreakState,
    pub daily_quests: Vec<Quest>,
    pub achievements: Vec<AchievementRecord>,
    pub focus_sessions: Vec<FocusSession>,
    pub tasks_completed_today: u32,
}

#[derive(Debug, Clone)]
pub struct WorkerUpdate {
    pub snapshot: AppSnapshot,
    pub events: Vec<UiEvent>,
}

enum UndoAction {
    RestoreDeletedTask(Task, Vec<Task>),
    ReverseToggle(String),
}

pub fn app_data_dir() -> PathBuf {
    if let Some(proj) = directories::ProjectDirs::from("online", "codiac", "Codiac Tasks") {
        proj.data_local_dir().to_path_buf()
    } else {
        PathBuf::from(".codiac-tasks-data")
    }
}

pub fn backup_file_path() -> PathBuf {
    app_data_dir().join("codiac-tasks-backup.json")
}

pub fn spawn_worker<F>(on_update: F) -> Sender<DbCommand>
where
    F: Fn(WorkerUpdate) + Send + 'static,
{
    let (tx, rx) = mpsc::channel::<DbCommand>();
    std::thread::Builder::new()
        .name("codiac-db-worker".into())
        .spawn(move || {
            let db_path = app_data_dir().join("codiac-tasks.db");
            let mut db = Database::open(&db_path).unwrap_or_else(|e| {
                tracing::error!(
                    "Failed to open DB at {}: {e}; using in-memory",
                    db_path.display()
                );
                Database::open_in_memory().expect("in-memory sqlite")
            });
            run_loop(&mut db, rx, on_update);
        })
        .expect("spawn worker thread");
    tx
}

fn run_loop<F>(db: &mut Database, rx: Receiver<DbCommand>, on_update: F)
where
    F: Fn(WorkerUpdate) + Send + 'static,
{
    let mut undo_slot: Option<UndoAction> = None;

    while let Ok(cmd) = rx.recv() {
        let now = Utc::now();
        let mut events: Vec<UiEvent> = Vec::new();

        if let Err(err) = handle_command(db, cmd, now, &mut undo_slot, &mut events) {
            tracing::error!("DB command failed: {err:#}");
            events.push(UiEvent::Toast {
                message: "Action failed".into(),
                sub: err.to_string(),
                action: String::new(),
                kind: ToastKind::Info,
            });
        }

        match build_snapshot(db, now) {
            Ok(snapshot) => on_update(WorkerUpdate { snapshot, events }),
            Err(err) => tracing::error!("Failed to build snapshot: {err:#}"),
        }
    }
}

fn handle_command(
    db: &mut Database,
    cmd: DbCommand,
    now: DateTime<Utc>,
    undo_slot: &mut Option<UndoAction>,
    events: &mut Vec<UiEvent>,
) -> anyhow::Result<()> {
    let settings = db.load_settings()?;
    let today = logical_day(now, settings.day_start_hour);

    // Ensure today's 3 deterministic daily quests exist
    ensure_daily_quests(db, today)?;

    match cmd {
        DbCommand::LoadAll => {
            // Reconcile streak on startup (check if freeze should be consumed)
            let done_today = count_completed_today(db, today, settings.day_start_hour)?;
            let prev = db.get_streak_state()?;
            let out = evaluate_streak(&prev, today, done_today, settings.daily_goal);
            if out.state != prev {
                db.save_streak_state(&out.state)?;
                if out.freeze_used {
                    events.push(UiEvent::StreakFreezeUsed);
                }
            }
        }

        DbCommand::CompleteOnboarding {
            display_name,
            dark_mode,
            accent_preset,
            daily_goal,
        } => {
            let mut s = settings;
            s.display_name = display_name;
            s.theme_mode = if dark_mode { "dark" } else { "light" }.to_string();
            s.accent_preset = accent_preset;
            s.daily_goal = daily_goal.clamp(1, 10);
            s.onboarding_done = true;
            db.save_settings(&s)?;

            // Seed one starter project and one welcoming sample task if empty
            if db.list_projects(true)?.is_empty() {
                let p = Project::new("Personal", "#7C5CFF", now);
                db.upsert_project(&p)?;
            }
            if db.list_tasks()?.is_empty() {
                let mut sample = Task::new(
                    "Complete your first task to earn XP",
                    now - Duration::seconds(30),
                );
                sample.priority = Priority::P2;
                sample.effort = Effort::M;
                sample.due_at = Some(now + Duration::hours(4));
                sample.notes =
                    "Click the circle on the left to feel the Codiac Tasks reward loop.".into();
                sample.sort_order = 10;
                db.upsert_task(&sample)?;
            }
        }

        DbCommand::QuickAdd {
            raw,
            default_project_id,
        } => {
            let parsed = parse_quick_add(&raw, now);
            let title = if parsed.title.trim().is_empty() {
                raw.trim().to_string()
            } else {
                parsed.title
            };
            if title.is_empty() {
                return Ok(());
            }

            let mut project_id = default_project_id;
            if let Some(ref pname) = parsed.project_name {
                let existing = db.list_projects(false)?;
                if let Some(found) = existing.iter().find(|p| p.name.eq_ignore_ascii_case(pname)) {
                    project_id = Some(found.id.clone());
                } else {
                    let new_proj = Project::new(pname.clone(), "#22D3EE", now);
                    db.upsert_project(&new_proj)?;
                    project_id = Some(new_proj.id);
                }
            }

            let mut task = Task::new(title, now);
            task.priority = parsed.priority.unwrap_or(Priority::P4);
            task.effort = parsed.effort.unwrap_or(Effort::S);
            task.estimate_min = parsed.estimate_min;
            task.due_at = parsed.due_at;
            task.project_id = project_id;
            task.sort_order = db.next_sort_order()?;
            db.upsert_task(&task)?;
        }

        DbCommand::ToggleTask { task_id } => {
            toggle_task_inner(db, &task_id, now, &settings, today, undo_slot, events)?;
        }

        DbCommand::UpdateTask {
            id,
            title,
            notes,
            priority,
            effort,
            project_id,
            due_text,
            recurrence_code,
        } => {
            if let Some(mut task) = db.get_task(&id)? {
                if !title.trim().is_empty() {
                    task.title = title.trim().to_string();
                }
                task.notes = notes;
                task.priority = Priority::from_i32(priority);
                task.effort = Effort::from_str_code(&effort);
                task.project_id = project_id.filter(|s| !s.is_empty());
                task.due_at = if due_text.trim().is_empty() {
                    None
                } else {
                    parse_quick_add(due_text.trim(), now).due_at
                };
                task.recurrence = match recurrence_code.as_str() {
                    "daily" => Some(Recurrence::Daily),
                    "weekdays" => Some(Recurrence::Weekdays),
                    "weekly" => Some(Recurrence::Weekly),
                    "monthly" => Some(Recurrence::Monthly),
                    "every3d" => Some(Recurrence::EveryNDays(3)),
                    _ => None,
                };
                db.upsert_task(&task)?;
            }
        }

        DbCommand::AddSubtask { parent_id, title } => {
            if !title.trim().is_empty() {
                let mut sub = Task::new(title.trim(), now);
                sub.parent_id = Some(parent_id);
                sub.sort_order = db.next_sort_order()?;
                db.upsert_task(&sub)?;
            }
        }

        DbCommand::DeleteTask { task_id } => {
            if let Some(task) = db.get_task(&task_id)? {
                let subs: Vec<Task> = db
                    .list_tasks()?
                    .into_iter()
                    .filter(|t| t.parent_id.as_deref() == Some(task_id.as_str()))
                    .collect();
                let title = task.title.clone();
                *undo_slot = Some(UndoAction::RestoreDeletedTask(task, subs));
                db.delete_task(&task_id)?;
                events.push(UiEvent::Toast {
                    message: format!("Deleted \"{title}\""),
                    sub: String::new(),
                    action: "Undo".into(),
                    kind: ToastKind::Undo,
                });
            }
        }

        DbCommand::MoveTask { task_id, delta } => {
            let mut open_top: Vec<Task> = db
                .list_tasks()?
                .into_iter()
                .filter(|t| t.parent_id.is_none() && t.status == TaskStatus::Open)
                .collect();
            if let Some(pos) = open_top.iter().position(|t| t.id == task_id) {
                let target = if delta < 0 {
                    pos.saturating_sub(1)
                } else {
                    (pos + 1).min(open_top.len().saturating_sub(1))
                };
                if target != pos {
                    open_top.swap(pos, target);
                    for (idx, t) in open_top.iter_mut().enumerate() {
                        t.sort_order = (idx as i64 + 1) * 10;
                        db.upsert_task(t)?;
                    }
                }
            }
        }

        DbCommand::UndoLast => {
            if let Some(action) = undo_slot.take() {
                match action {
                    UndoAction::RestoreDeletedTask(task, subs) => {
                        db.upsert_task(&task)?;
                        for s in subs {
                            db.upsert_task(&s)?;
                        }
                        events.push(UiEvent::Toast {
                            message: "Task restored".into(),
                            sub: String::new(),
                            action: String::new(),
                            kind: ToastKind::Info,
                        });
                    }
                    UndoAction::ReverseToggle(task_id) => {
                        toggle_task_inner(db, &task_id, now, &settings, today, undo_slot, events)?;
                    }
                }
            }
        }

        DbCommand::CreateProject { name, color } => {
            if !name.trim().is_empty() {
                let proj = Project::new(name.trim(), color, now);
                db.upsert_project(&proj)?;
                evaluate_and_emit_achievements(db, now, &settings, today, 0, None, events)?;
            }
        }

        DbCommand::DeleteProject { id } => {
            db.delete_project(&id)?;
        }

        DbCommand::RecordFocusSession {
            task_id,
            planned_min,
            actual_min,
            completed,
        } => {
            let session = build_session_record(task_id, now, planned_min, actual_min, completed);
            db.insert_focus_session(&session)?;

            let prev_level = progress_from_total_xp(db.total_xp()?).level;
            let xp = calculate_focus_xp(planned_min, actual_min, completed);
            if xp > 0 {
                db.append_xp(&XpEntry {
                    id: Uuid::new_v4().to_string(),
                    ts: now,
                    delta: xp,
                    reason: "focus_session".into(),
                    ref_task_id: session.task_id.clone(),
                    ref_quest_id: None,
                })?;
                events.push(UiEvent::XpEarned(xp));
            }

            let mut quests = db.get_quests_for_day(today)?;
            let done_quests = apply_focus_completed_to_quests(&mut quests, actual_min, completed);
            for q in &quests {
                db.upsert_quest(q)?;
            }
            for dq in done_quests {
                db.append_xp(&XpEntry {
                    id: Uuid::new_v4().to_string(),
                    ts: now,
                    delta: dq.reward_xp,
                    reason: "daily_quest".into(),
                    ref_task_id: None,
                    ref_quest_id: Some(dq.id.clone()),
                })?;
                events.push(UiEvent::Toast {
                    message: format!("Quest Complete: {}", dq.title),
                    sub: format!("+{} XP bonus earned", dq.reward_xp),
                    action: String::new(),
                    kind: ToastKind::Success,
                });
            }

            evaluate_and_emit_achievements(db, now, &settings, today, 0, None, events)?;

            let after = progress_from_total_xp(db.total_xp()?);
            if after.level > prev_level {
                events.push(UiEvent::LevelUp {
                    level: after.level,
                    rank: after.rank_title.to_string(),
                });
            }
        }

        DbCommand::SaveSettings(new_settings) => {
            db.save_settings(&new_settings)?;
        }

        DbCommand::ExportJson => {
            let bundle = db.export_bundle(now)?;
            let path = backup_file_path();
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let json = serde_json::to_string_pretty(&bundle)?;
            std::fs::write(&path, json)?;
            events.push(UiEvent::DataStatus(format!(
                "Exported backup to {}",
                path.display()
            )));
        }

        DbCommand::ImportJson => {
            let path = backup_file_path();
            let raw = std::fs::read_to_string(&path)?;
            let bundle: ExportBundle = serde_json::from_str(&raw)?;
            db.import_bundle(&bundle)?;
            events.push(UiEvent::DataStatus(format!(
                "Imported backup from {}",
                path.display()
            )));
        }

        DbCommand::ResetAllData => {
            db.reset_all_data()?;
            events.push(UiEvent::DataStatus("All local data reset.".into()));
        }
    }

    Ok(())
}

fn toggle_task_inner(
    db: &mut Database,
    task_id: &str,
    now: DateTime<Utc>,
    settings: &AppSettings,
    today: NaiveDate,
    undo_slot: &mut Option<UndoAction>,
    events: &mut Vec<UiEvent>,
) -> anyhow::Result<()> {
    let Some(mut task) = db.get_task(task_id)? else {
        return Ok(());
    };

    let prev_level = progress_from_total_xp(db.total_xp()?).level;

    if task.status == TaskStatus::Completed {
        // Un-complete: append exact negative reversal to XP ledger
        task.status = TaskStatus::Open;
        task.completed_at = None;
        db.upsert_task(&task)?;

        let net_xp = db.net_xp_for_task(&task.id)?;
        if net_xp > 0 {
            db.append_xp(&XpEntry {
                id: Uuid::new_v4().to_string(),
                ts: now,
                delta: -net_xp,
                reason: "task_reversal".into(),
                ref_task_id: Some(task.id.clone()),
                ref_quest_id: None,
            })?;
        }
        return Ok(());
    }

    // Complete task
    let was_overdue = task.due_at.map(|d| d < now).unwrap_or(false);
    task.status = TaskStatus::Completed;
    task.completed_at = Some(now);
    db.upsert_task(&task)?;

    // Spawn next recurrence instance if recurring
    if let Some(next_instance) = spawn_next_instance(&task, now) {
        db.upsert_task(&next_instance)?;
    }

    // Calculate & append XP
    let streak = db.get_streak_state()?;
    let xp_today = xp_earned_on_day(db, today, settings.day_start_hour)?;
    let earned = calculate_task_xp(
        &task,
        TaskXpContext {
            completed_at: now,
            streak_days: streak.current,
            xp_earned_today: xp_today,
        },
    );

    db.append_xp(&XpEntry {
        id: Uuid::new_v4().to_string(),
        ts: now,
        delta: earned,
        reason: if task.is_subtask() {
            "subtask_complete".into()
        } else {
            "task_complete".into()
        },
        ref_task_id: Some(task.id.clone()),
        ref_quest_id: None,
    })?;
    events.push(UiEvent::XpEarned(earned));

    // Store undo action (5s Undo toast)
    if !task.is_subtask() {
        *undo_slot = Some(UndoAction::ReverseToggle(task.id.clone()));
        events.push(UiEvent::Toast {
            message: format!("Completed \"{}\" (+{} XP)", task.title, earned),
            sub: String::new(),
            action: "Undo".into(),
            kind: ToastKind::Undo,
        });
    }

    // Update Streak
    let done_today = count_completed_today(db, today, settings.day_start_hour)?;
    let streak_out = evaluate_streak(&streak, today, done_today, settings.daily_goal);
    if streak_out.state != streak {
        db.save_streak_state(&streak_out.state)?;
        if streak_out.freeze_used {
            events.push(UiEvent::StreakFreezeUsed);
        }
        if streak_out.extended {
            events.push(UiEvent::StreakExtended(streak_out.state.current));
        }
    }

    // Update Daily Quests
    let mut quests = db.get_quests_for_day(today)?;
    let newly_done = apply_task_completed_to_quests(&mut quests, &task, now, was_overdue);
    for q in &quests {
        db.upsert_quest(q)?;
    }
    for dq in newly_done {
        db.append_xp(&XpEntry {
            id: Uuid::new_v4().to_string(),
            ts: now,
            delta: dq.reward_xp,
            reason: "daily_quest".into(),
            ref_task_id: None,
            ref_quest_id: Some(dq.id.clone()),
        })?;
        events.push(UiEvent::Toast {
            message: format!("Quest Complete: {}", dq.title),
            sub: format!("+{} XP bonus", dq.reward_xp),
            action: String::new(),
            kind: ToastKind::Success,
        });
    }

    // Evaluate Achievements
    evaluate_and_emit_achievements(
        db,
        now,
        settings,
        today,
        streak_out.idle_days_before,
        Some(now),
        events,
    )?;

    // Level-Up check
    let after = progress_from_total_xp(db.total_xp()?);
    if after.level > prev_level {
        events.push(UiEvent::LevelUp {
            level: after.level,
            rank: after.rank_title.to_string(),
        });
    }

    Ok(())
}

fn evaluate_and_emit_achievements(
    db: &Database,
    now: DateTime<Utc>,
    settings: &AppSettings,
    today: NaiveDate,
    idle_days_before: i64,
    just_completed_at: Option<DateTime<Utc>>,
    events: &mut Vec<UiEvent>,
) -> anyhow::Result<()> {
    let tasks = db.list_tasks()?;
    let top_tasks: Vec<&Task> = tasks.iter().filter(|t| t.parent_id.is_none()).collect();
    let total_tasks_completed = top_tasks
        .iter()
        .filter(|t| t.status == TaskStatus::Completed)
        .count() as u32;
    let total_p1_completed = top_tasks
        .iter()
        .filter(|t| t.status == TaskStatus::Completed && t.priority == Priority::P1)
        .count() as u32;
    let tasks_completed_today = top_tasks
        .iter()
        .filter(|t| {
            t.status == TaskStatus::Completed
                && t.completed_at
                    .map(|c| logical_day(c, settings.day_start_hour) == today)
                    .unwrap_or(false)
        })
        .count() as u32;
    let overdue_count = top_tasks
        .iter()
        .filter(|t| t.status == TaskStatus::Open && t.due_at.map(|d| d < now).unwrap_or(false))
        .count() as u32;
    let open_today_count = top_tasks
        .iter()
        .filter(|t| {
            t.status == TaskStatus::Open
                && match t.due_at {
                    None => true,
                    Some(d) => logical_day(d, settings.day_start_hour) <= today,
                }
        })
        .count() as u32;

    let focus = db.list_focus_sessions()?;
    let total_focus_sessions = focus.iter().filter(|f| f.completed).count() as u32;
    let total_focus_minutes: u32 = focus.iter().map(|f| f.actual_min).sum();
    let focus_minutes_today: u32 = focus
        .iter()
        .filter(|f| logical_day(f.started_at, settings.day_start_hour) == today)
        .map(|f| f.actual_min)
        .sum();

    let streak = db.get_streak_state()?;
    let level = progress_from_total_xp(db.total_xp()?).level;
    let total_quests_completed = db.count_completed_quests()?;
    let quests_completed_today = db
        .get_quests_for_day(today)?
        .iter()
        .filter(|q| q.completed)
        .count() as u32;
    let active_projects_count = db.list_projects(false)?.len() as u32;

    let snap = AchievementSnapshot {
        total_tasks_completed,
        total_p1_completed,
        current_streak: streak.current,
        best_streak: streak.best,
        total_focus_sessions,
        total_focus_minutes,
        focus_minutes_today,
        total_quests_completed,
        quests_completed_today,
        level,
        open_today_count,
        overdue_count,
        tasks_completed_today,
        active_projects_count,
        idle_days_before_today: idle_days_before,
        just_completed_task_at: just_completed_at,
    };

    let existing = db.list_achievements()?;
    let eval = evaluate_achievements(&existing, &snap, now);
    for rec in &eval.updated_records {
        db.upsert_achievement(rec)?;
    }
    for def in eval.newly_unlocked {
        db.append_xp(&XpEntry {
            id: Uuid::new_v4().to_string(),
            ts: now,
            delta: def.xp_reward,
            reason: format!("achievement:{}", def.id),
            ref_task_id: None,
            ref_quest_id: None,
        })?;
        events.push(UiEvent::AchievementUnlocked(def));
    }
    Ok(())
}

fn ensure_daily_quests(db: &Database, today: NaiveDate) -> anyhow::Result<()> {
    if db.get_quests_for_day(today)?.is_empty() {
        for q in generate_daily_quests(today) {
            db.upsert_quest(&q)?;
        }
    }
    Ok(())
}

fn count_completed_today(
    db: &Database,
    today: NaiveDate,
    day_start_hour: u32,
) -> anyhow::Result<u32> {
    let tasks = db.list_tasks()?;
    Ok(tasks
        .iter()
        .filter(|t| {
            t.parent_id.is_none()
                && t.status == TaskStatus::Completed
                && t.completed_at
                    .map(|c| logical_day(c, day_start_hour) == today)
                    .unwrap_or(false)
        })
        .count() as u32)
}

fn xp_earned_on_day(db: &Database, day: NaiveDate, day_start_hour: u32) -> anyhow::Result<i64> {
    let entries = db.list_xp_ledger()?;
    Ok(entries
        .iter()
        .filter(|e| logical_day(e.ts, day_start_hour) == day)
        .map(|e| e.delta)
        .sum::<i64>()
        .max(0))
}

fn build_snapshot(db: &Database, now: DateTime<Utc>) -> anyhow::Result<AppSnapshot> {
    let settings = db.load_settings()?;
    let today = logical_day(now, settings.day_start_hour);
    ensure_daily_quests(db, today)?;

    let projects = db.list_projects(false)?;
    let tasks = db.list_tasks()?;
    let xp_ledger = db.list_xp_ledger()?;
    let total_xp = db.total_xp()?;
    let level_progress = progress_from_total_xp(total_xp);
    let streak = db.get_streak_state()?;
    let daily_quests = db.get_quests_for_day(today)?;
    let achievements = db.list_achievements()?;
    let focus_sessions = db.list_focus_sessions()?;
    let tasks_completed_today = tasks
        .iter()
        .filter(|t| {
            t.parent_id.is_none()
                && t.status == TaskStatus::Completed
                && t.completed_at
                    .map(|c| logical_day(c, settings.day_start_hour) == today)
                    .unwrap_or(false)
        })
        .count() as u32;

    Ok(AppSnapshot {
        now,
        logical_today: today,
        settings,
        projects,
        tasks,
        xp_ledger,
        level_progress,
        streak,
        daily_quests,
        achievements,
        focus_sessions,
        tasks_completed_today,
    })
}

/// Helper to build a map of project ID -> Project for UI projection.
pub fn project_lookup(projects: &[Project]) -> HashMap<&str, &Project> {
    projects.iter().map(|p| (p.id.as_str(), p)).collect()
}
