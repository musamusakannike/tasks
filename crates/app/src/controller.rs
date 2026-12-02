//! Single AppController wiring Slint UI callbacks and models to the background DB worker.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use chrono::{Duration as ChronoDuration, Local, Timelike, Utc};
use codiac_core::achievements::catalog;
use codiac_core::models::{AppSettings, Project, Recurrence, Task, TaskStatus};
use codiac_core::parser::{parse_quick_add, TokenKind};
use codiac_core::streaks::logical_day;
use slint::{Color, ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel, Weak};

use crate::audio::{self, SoundEffect};
use crate::desktop::{self, DesktopEvent};
use crate::worker::{project_lookup, AppSnapshot, DbCommand, ToastKind, UiEvent, WorkerUpdate};
use crate::{
    AchievementItem, AppWindow, CommandItem, ConfettiParticle, HeatmapCell, ParsedChip,
    ProjectItem, ProjectStatItem, QuestItem, SubtaskItem, TaskItem, Theme, XpBarPoint,
};

struct FocusRuntime {
    phase: i32, // 0=Work, 1=ShortBreak, 2=LongBreak
    running: bool,
    planned_secs: u32,
    remaining_secs: u32,
    linked_task_id: Option<String>,
    linked_task_title: String,
    timer: Timer,
}

struct ParticleState {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    size: f32,
    color: Color,
}

pub(crate) struct ControllerState {
    snapshot: Option<AppSnapshot>,
    search_query: String,
    search_filter: i32,
    stats_range_days: i32,
    selected_task_id: String,
    focus: FocusRuntime,
    toast_timer: Timer,
    xp_float_timer: Timer,
    confetti_timer: Timer,
}

pub struct AppController {
    _state: Rc<RefCell<ControllerState>>,
}

impl AppController {
    pub fn bind(
        app: &AppWindow,
        tx: Sender<DbCommand>,
        desktop_rx: std::sync::mpsc::Receiver<DesktopEvent>,
    ) -> (Self, Rc<RefCell<ControllerState>>) {
        let state = Rc::new(RefCell::new(ControllerState {
            snapshot: None,
            search_query: String::new(),
            search_filter: 0,
            stats_range_days: 7,
            selected_task_id: String::new(),
            focus: FocusRuntime {
                phase: 0,
                running: false,
                planned_secs: 25 * 60,
                remaining_secs: 25 * 60,
                linked_task_id: None,
                linked_task_title: String::new(),
                timer: Timer::default(),
            },
            toast_timer: Timer::default(),
            xp_float_timer: Timer::default(),
            confetti_timer: Timer::default(),
        }));

        // Navigation
        {
            let weak = app.as_weak();
            app.on_navigate(move |route| {
                if let Some(a) = weak.upgrade() {
                    a.set_active_route(route);
                    if route != 2 {
                        a.set_active_project_id(SharedString::default());
                    }
                }
            });
        }

        // Select project
        {
            let weak = app.as_weak();
            let st = state.clone();
            app.on_select_project(move |pid| {
                if let Some(a) = weak.upgrade() {
                    a.set_active_route(2);
                    a.set_active_project_id(pid);
                    if let Some(ref snap) = st.borrow().snapshot {
                        project_into_ui(&a, snap, &st.borrow());
                    }
                }
            });
        }

        // Create / Delete Project
        {
            let tx = tx.clone();
            app.on_create_project(move |name, color| {
                let _ = tx.send(DbCommand::CreateProject {
                    name: name.to_string(),
                    color: color.to_string(),
                });
            });
        }
        {
            let tx = tx.clone();
            let weak = app.as_weak();
            app.on_delete_project(move |id| {
                if let Some(a) = weak.upgrade() {
                    a.set_active_project_id(SharedString::default());
                }
                let _ = tx.send(DbCommand::DeleteProject { id: id.to_string() });
            });
        }

        // Live inline quick-add parsing
        {
            let weak = app.as_weak();
            app.on_quick_add_changed(move |text| {
                if let Some(a) = weak.upgrade() {
                    let parsed = parse_quick_add(&text, Utc::now());
                    let chips: Vec<ParsedChip> = parsed
                        .tokens
                        .into_iter()
                        .map(|tok| {
                            let (kind, col) = match tok.kind {
                                TokenKind::Priority => (0, Color::from_rgb_u8(248, 113, 113)),
                                TokenKind::Project => (1, Color::from_rgb_u8(124, 92, 255)),
                                TokenKind::Estimate => (2, Color::from_rgb_u8(34, 211, 238)),
                                TokenKind::DueDate => (3, Color::from_rgb_u8(255, 200, 87)),
                                TokenKind::Effort => (4, Color::from_rgb_u8(52, 211, 153)),
                            };
                            ParsedChip {
                                label: tok.label.into(),
                                kind,
                                chip_color: col,
                            }
                        })
                        .collect();
                    a.set_parsed_chips(ModelRc::new(VecModel::from(chips)));
                }
            });
        }

        // Quick-add submit
        {
            let tx = tx.clone();
            let weak = app.as_weak();
            app.on_quick_add_submit(move |raw, bind_proj| {
                let default_project_id = if bind_proj {
                    weak.upgrade().and_then(|a| {
                        let pid = a.get_active_project_id().to_string();
                        (!pid.is_empty()).then_some(pid)
                    })
                } else {
                    None
                };
                let _ = tx.send(DbCommand::QuickAdd {
                    raw: raw.to_string(),
                    default_project_id,
                });
            });
        }

        // Toggle task complete / un-complete
        {
            let tx = tx.clone();
            app.on_toggle_task(move |id| {
                let _ = tx.send(DbCommand::ToggleTask {
                    task_id: id.to_string(),
                });
            });
        }

        // Select task -> open Detail Drawer
        {
            let weak = app.as_weak();
            let st = state.clone();
            app.on_select_task(move |id| {
                let id_str = id.to_string();
                st.borrow_mut().selected_task_id = id_str.clone();
                if let Some(a) = weak.upgrade() {
                    a.set_selected_task_id(id);
                    a.set_drawer_open(true);
                    if let Some(ref snap) = st.borrow().snapshot {
                        populate_detail_drawer(&a, snap, &id_str);
                    }
                }
            });
        }

        // Save task detail
        {
            let tx = tx.clone();
            app.on_save_task_detail(
                move |id, title, notes, prio, effort, proj_id, due_text, rec| {
                    let _ = tx.send(DbCommand::UpdateTask {
                        id: id.to_string(),
                        title: title.to_string(),
                        notes: notes.to_string(),
                        priority: prio,
                        effort: effort.to_string(),
                        project_id: {
                            let p = proj_id.to_string();
                            (!p.is_empty()).then_some(p)
                        },
                        due_text: due_text.to_string(),
                        recurrence_code: rec.to_string(),
                    });
                },
            );
        }

        // Subtasks
        {
            let tx = tx.clone();
            app.on_add_subtask(move |parent_id, title| {
                let _ = tx.send(DbCommand::AddSubtask {
                    parent_id: parent_id.to_string(),
                    title: title.to_string(),
                });
            });
        }
        {
            let tx = tx.clone();
            app.on_toggle_subtask(move |id| {
                let _ = tx.send(DbCommand::ToggleTask {
                    task_id: id.to_string(),
                });
            });
        }
        {
            let tx = tx.clone();
            app.on_delete_subtask(move |id| {
                let _ = tx.send(DbCommand::DeleteTask {
                    task_id: id.to_string(),
                });
            });
        }

        // Delete & Reorder task
        {
            let tx = tx.clone();
            let weak = app.as_weak();
            app.on_delete_task(move |id| {
                if let Some(a) = weak.upgrade() {
                    if a.get_selected_task_id() == id {
                        a.set_drawer_open(false);
                    }
                }
                let _ = tx.send(DbCommand::DeleteTask {
                    task_id: id.to_string(),
                });
            });
        }
        {
            let tx = tx.clone();
            app.on_move_task_up(move |id| {
                let _ = tx.send(DbCommand::MoveTask {
                    task_id: id.to_string(),
                    delta: -1,
                });
            });
        }
        {
            let tx = tx.clone();
            app.on_move_task_down(move |id| {
                let _ = tx.send(DbCommand::MoveTask {
                    task_id: id.to_string(),
                    delta: 1,
                });
            });
        }

        // Search & Filter (All Tasks)
        {
            let weak = app.as_weak();
            let st = state.clone();
            app.on_search_changed(move |query, filter| {
                {
                    let mut guard = st.borrow_mut();
                    guard.search_query = query.to_string();
                    guard.search_filter = filter;
                }
                if let Some(a) = weak.upgrade() {
                    if let Some(ref snap) = st.borrow().snapshot {
                        project_into_ui(&a, snap, &st.borrow());
                    }
                }
            });
        }

        // Focus Timer callbacks
        {
            let weak = app.as_weak();
            let st = state.clone();
            app.on_start_focus_for_task(move |task_id| {
                let id_str = task_id.to_string();
                let title = st
                    .borrow()
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.tasks.iter().find(|t| t.id == id_str))
                    .map(|t| t.title.clone())
                    .unwrap_or_default();
                {
                    let mut guard = st.borrow_mut();
                    guard.focus.linked_task_id = Some(id_str);
                    guard.focus.linked_task_title = title.clone();
                }
                if let Some(a) = weak.upgrade() {
                    a.set_focus_linked_title(title.into());
                    a.set_active_route(5);
                }
            });
        }
        {
            let weak = app.as_weak();
            let st = state.clone();
            app.on_focus_clear_linked(move || {
                {
                    let mut guard = st.borrow_mut();
                    guard.focus.linked_task_id = None;
                    guard.focus.linked_task_title.clear();
                }
                if let Some(a) = weak.upgrade() {
                    a.set_focus_linked_title(SharedString::default());
                }
            });
        }
        {
            let weak = app.as_weak();
            let st = state.clone();
            app.on_focus_select_phase(move |phase| {
                let mins = {
                    let guard = st.borrow();
                    let s = guard
                        .snapshot
                        .as_ref()
                        .map(|sn| &sn.settings)
                        .cloned()
                        .unwrap_or_default();
                    match phase {
                        1 => s.short_break_min,
                        2 => s.long_break_min,
                        _ => s.focus_min,
                    }
                };
                {
                    let mut guard = st.borrow_mut();
                    guard.focus.timer.stop();
                    guard.focus.running = false;
                    guard.focus.phase = phase;
                    guard.focus.planned_secs = mins * 60;
                    guard.focus.remaining_secs = mins * 60;
                }
                if let Some(a) = weak.upgrade() {
                    sync_focus_ui(&a, &st.borrow().focus);
                }
            });
        }
        {
            let weak = app.as_weak();
            let st = state.clone();
            let tx_focus = tx.clone();
            app.on_focus_toggle_run(move || {
                toggle_focus_timer(weak.clone(), st.clone(), tx_focus.clone());
            });
        }
        {
            let weak = app.as_weak();
            let st = state.clone();
            app.on_focus_reset(move || {
                {
                    let mut guard = st.borrow_mut();
                    guard.focus.timer.stop();
                    guard.focus.running = false;
                    guard.focus.remaining_secs = guard.focus.planned_secs;
                }
                if let Some(a) = weak.upgrade() {
                    sync_focus_ui(&a, &st.borrow().focus);
                }
            });
        }
        {
            let weak = app.as_weak();
            let st = state.clone();
            let tx_focus = tx.clone();
            app.on_focus_finish_early(move || {
                let (task_id, planned_min, actual_min) = {
                    let mut guard = st.borrow_mut();
                    guard.focus.timer.stop();
                    guard.focus.running = false;
                    let elapsed = guard
                        .focus
                        .planned_secs
                        .saturating_sub(guard.focus.remaining_secs);
                    let planned = (guard.focus.planned_secs / 60).max(1);
                    let actual = (elapsed / 60).max(if elapsed >= 30 { 1 } else { 0 });
                    guard.focus.remaining_secs = guard.focus.planned_secs;
                    (guard.focus.linked_task_id.clone(), planned, actual)
                };
                if let Some(a) = weak.upgrade() {
                    sync_focus_ui(&a, &st.borrow().focus);
                }
                if actual_min > 0 {
                    let _ = tx_focus.send(DbCommand::RecordFocusSession {
                        task_id,
                        planned_min,
                        actual_min,
                        completed: false,
                    });
                }
            });
        }

        // Stats range switcher
        {
            let weak = app.as_weak();
            let st = state.clone();
            app.on_stats_range_changed(move |days| {
                st.borrow_mut().stats_range_days = days;
                if let Some(a) = weak.upgrade() {
                    if let Some(ref snap) = st.borrow().snapshot {
                        project_into_ui(&a, snap, &st.borrow());
                    }
                }
            });
        }

        // Settings save / export / import / reset
        {
            let weak = app.as_weak();
            let tx = tx.clone();
            let st = state.clone();
            app.on_save_settings(move || {
                if let Some(a) = weak.upgrade() {
                    let prev_onboarding = st
                        .borrow()
                        .snapshot
                        .as_ref()
                        .map(|s| s.settings.onboarding_done)
                        .unwrap_or(true);
                    let settings = AppSettings {
                        display_name: a.get_set_display_name().to_string(),
                        onboarding_done: prev_onboarding,
                        theme_mode: a.get_set_theme_mode().to_string(),
                        accent_preset: a.get_set_accent_preset(),
                        text_scale: a.get_set_text_scale(),
                        reduce_motion: a.get_set_reduce_motion(),
                        sounds_enabled: a.get_set_sounds_enabled(),
                        sound_volume: 0.45,
                        notifications_enabled: a.get_set_notifications_enabled(),
                        close_to_tray: a.get_set_close_to_tray(),
                        launch_at_login: a.get_set_launch_at_login(),
                        global_hotkey: a.get_set_global_hotkey().to_string(),
                        day_start_hour: a.get_set_day_start_hour().max(0) as u32,
                        daily_goal: a.get_set_daily_goal().clamp(1, 10) as u32,
                        focus_min: a.get_set_focus_min().max(5) as u32,
                        short_break_min: a.get_set_short_break_min().max(1) as u32,
                        long_break_min: a.get_set_long_break_min().max(5) as u32,
                        week_start_day: a.get_set_week_start_day().to_string(),
                    };
                    apply_theme(&a, &settings);
                    let _ = tx.send(DbCommand::SaveSettings(settings));
                }
            });
        }
        {
            let tx = tx.clone();
            app.on_export_data(move || {
                let _ = tx.send(DbCommand::ExportJson);
            });
        }
        {
            let tx = tx.clone();
            app.on_import_data(move || {
                let _ = tx.send(DbCommand::ImportJson);
            });
        }
        {
            let tx = tx.clone();
            app.on_reset_data(move || {
                let _ = tx.send(DbCommand::ResetAllData);
            });
        }

        // Toast & Level-up dismissal
        {
            let tx = tx.clone();
            let weak = app.as_weak();
            app.on_toast_action_clicked(move || {
                if let Some(a) = weak.upgrade() {
                    a.set_toast_visible(false);
                }
                let _ = tx.send(DbCommand::UndoLast);
            });
        }
        {
            let weak = app.as_weak();
            app.on_toast_dismissed(move || {
                if let Some(a) = weak.upgrade() {
                    a.set_toast_visible(false);
                }
            });
        }
        {
            let weak = app.as_weak();
            let st = state.clone();
            app.on_level_up_dismissed(move || {
                st.borrow_mut().confetti_timer.stop();
                if let Some(a) = weak.upgrade() {
                    a.set_show_level_up(false);
                    a.set_confetti_particles(ModelRc::new(VecModel::from(Vec::new())));
                }
            });
        }

        // Command Palette
        {
            let weak = app.as_weak();
            app.on_command_query_changed(move |q| {
                if let Some(a) = weak.upgrade() {
                    let ql = q.to_lowercase();
                    let filtered: Vec<CommandItem> = all_commands()
                        .into_iter()
                        .filter(|c| ql.is_empty() || c.title.to_lowercase().contains(&ql))
                        .collect();
                    a.set_command_items(ModelRc::new(VecModel::from(filtered)));
                }
            });
        }
        {
            let weak = app.as_weak();
            let tx_cmd = tx.clone();
            let st_cmd = state.clone();
            app.on_command_execute(move |cmd_id| {
                if let Some(a) = weak.upgrade() {
                    match cmd_id.as_str() {
                        "go_today" => a.set_active_route(0),
                        "go_upcoming" => a.set_active_route(1),
                        "go_projects" => a.set_active_route(2),
                        "go_all" => a.set_active_route(3),
                        "go_quests" => a.set_active_route(4),
                        "go_focus" => a.set_active_route(5),
                        "go_stats" => a.set_active_route(6),
                        "go_settings" => a.set_active_route(7),
                        "new_task" => a.set_show_quick_add_modal(true),
                        "new_project" => a.set_show_new_project_modal(true),
                        "toggle_focus" => {
                            toggle_focus_timer(weak.clone(), st_cmd.clone(), tx_cmd.clone());
                        }
                        "undo" => {
                            let _ = tx_cmd.send(DbCommand::UndoLast);
                        }
                        _ => {}
                    }
                }
            });
        }

        // Onboarding
        {
            let weak = app.as_weak();
            app.on_onboarding_preview_theme(move |dark, preset| {
                if let Some(a) = weak.upgrade() {
                    let theme = a.global::<Theme>();
                    theme.set_dark_mode(dark);
                    theme.set_accent_preset(preset);
                }
            });
        }
        {
            let tx = tx.clone();
            app.on_onboarding_finish(move |name, dark, preset, goal| {
                let _ = tx.send(DbCommand::CompleteOnboarding {
                    display_name: name.to_string(),
                    dark_mode: dark,
                    accent_preset: preset,
                    daily_goal: goal.max(1) as u32,
                });
            });
        }

        // Keyboard shortcuts from Slint FocusScope
        {
            let tx = tx.clone();
            let weak = app.as_weak();
            let st = state.clone();
            app.on_shortcut_triggered(move |action| match action.as_str() {
                "undo" => {
                    let _ = tx.send(DbCommand::UndoLast);
                }
                "toggle_selected" => {
                    let sel = st.borrow().selected_task_id.clone();
                    if !sel.is_empty() {
                        let _ = tx.send(DbCommand::ToggleTask { task_id: sel });
                    }
                }
                "edit_selected" => {
                    if let Some(a) = weak.upgrade() {
                        let sel = st.borrow().selected_task_id.clone();
                        if !sel.is_empty() {
                            a.set_drawer_open(true);
                            if let Some(ref snap) = st.borrow().snapshot {
                                populate_detail_drawer(&a, snap, &sel);
                            }
                        }
                    }
                }
                "focus_selected" => {
                    let sel = st.borrow().selected_task_id.clone();
                    if !sel.is_empty() {
                        let title = st
                            .borrow()
                            .snapshot
                            .as_ref()
                            .and_then(|s| s.tasks.iter().find(|t| t.id == sel))
                            .map(|t| t.title.clone())
                            .unwrap_or_default();
                        {
                            let mut guard = st.borrow_mut();
                            guard.focus.linked_task_id = Some(sel);
                            guard.focus.linked_task_title = title.clone();
                        }
                        if let Some(a) = weak.upgrade() {
                            a.set_focus_linked_title(title.into());
                            a.set_active_route(5);
                        }
                    }
                }
                "select_next" | "select_prev" => {
                    let next_id = {
                        let guard = st.borrow();
                        guard.snapshot.as_ref().and_then(|snap| {
                            let open_ids: Vec<&str> = snap
                                .tasks
                                .iter()
                                .filter(|t| t.parent_id.is_none() && t.status == TaskStatus::Open)
                                .map(|t| t.id.as_str())
                                .collect();
                            if open_ids.is_empty() {
                                return None;
                            }
                            let idx = open_ids.iter().position(|id| *id == guard.selected_task_id);
                            let new_idx = match (idx, action.as_str()) {
                                (Some(i), "select_next") => (i + 1).min(open_ids.len() - 1),
                                (Some(i), _) => i.saturating_sub(1),
                                (None, _) => 0,
                            };
                            Some(open_ids[new_idx].to_string())
                        })
                    };
                    if let Some(id) = next_id {
                        st.borrow_mut().selected_task_id = id.clone();
                        if let Some(a) = weak.upgrade() {
                            a.set_selected_task_id(id.into());
                        }
                    }
                }
                _ => {}
            });
        }

        // Poll desktop tray / hotkey events on macOS & Windows (non-blocking channel)
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let weak = app.as_weak();
            let st_desk = state.clone();
            let tx_desk = tx.clone();
            let poll_timer = Box::leak(Box::new(Timer::default()));
            poll_timer.start(TimerMode::Repeated, Duration::from_millis(200), move || {
                while let Ok(ev) = desktop_rx.try_recv() {
                    match ev {
                        DesktopEvent::ShowWindow => {
                            if let Some(a) = weak.upgrade() {
                                let _ = a.show();
                            }
                        }
                        DesktopEvent::OpenQuickAdd => {
                            if let Some(a) = weak.upgrade() {
                                let _ = a.show();
                                a.set_show_quick_add_modal(true);
                            }
                        }
                        DesktopEvent::ToggleFocus => {
                            toggle_focus_timer(weak.clone(), st_desk.clone(), tx_desk.clone());
                        }
                        DesktopEvent::Quit => {
                            let _ = slint::quit_event_loop();
                        }
                    }
                }
            });
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = desktop_rx;

        // Kick off initial DB load
        let _ = tx.send(DbCommand::LoadAll);

        (
            Self {
                _state: state.clone(),
            },
            state,
        )
    }
}

pub fn apply_worker_update(
    app: &AppWindow,
    state: &Rc<RefCell<ControllerState>>,
    update: WorkerUpdate,
) {
    let settings = update.snapshot.settings.clone();
    apply_theme(app, &settings);

    if !settings.onboarding_done {
        app.set_show_onboarding(true);
    }

    // Sync settings screen properties
    app.set_set_display_name(settings.display_name.clone().into());
    app.set_set_theme_mode(settings.theme_mode.clone().into());
    app.set_set_accent_preset(settings.accent_preset);
    app.set_set_text_scale(settings.text_scale);
    app.set_set_reduce_motion(settings.reduce_motion);
    app.set_set_sounds_enabled(settings.sounds_enabled);
    app.set_set_notifications_enabled(settings.notifications_enabled);
    app.set_set_close_to_tray(settings.close_to_tray);
    app.set_set_launch_at_login(settings.launch_at_login);
    app.set_set_global_hotkey(settings.global_hotkey.clone().into());
    app.set_set_day_start_hour(settings.day_start_hour as i32);
    app.set_set_daily_goal(settings.daily_goal as i32);
    app.set_set_focus_min(settings.focus_min as i32);
    app.set_set_short_break_min(settings.short_break_min as i32);
    app.set_set_long_break_min(settings.long_break_min as i32);
    app.set_set_week_start_day(settings.week_start_day.clone().into());

    // Update focus planned duration when timer is idle
    {
        let mut guard = state.borrow_mut();
        if !guard.focus.running && guard.focus.phase == 0 {
            let secs = settings.focus_min * 60;
            if guard.focus.planned_secs != secs {
                guard.focus.planned_secs = secs;
                guard.focus.remaining_secs = secs;
            }
        }
        guard.snapshot = Some(update.snapshot.clone());
    }
    sync_focus_ui(app, &state.borrow().focus);

    project_into_ui(app, &update.snapshot, &state.borrow());

    // Refresh detail drawer if open
    if app.get_drawer_open() {
        let sel = state.borrow().selected_task_id.clone();
        populate_detail_drawer(app, &update.snapshot, &sel);
    }

    // Process UI events (floating XP, sounds, toasts, level-up confetti)
    for ev in update.events {
        match ev {
            UiEvent::XpEarned(xp) => {
                audio::play(
                    SoundEffect::TaskComplete,
                    settings.sounds_enabled,
                    settings.sound_volume,
                );
                if !settings.reduce_motion {
                    trigger_xp_float(app.as_weak(), state.clone(), xp);
                }
            }
            UiEvent::LevelUp { level, rank } => {
                audio::play(
                    SoundEffect::LevelUp,
                    settings.sounds_enabled,
                    settings.sound_volume,
                );
                app.set_level_up_level(level as i32);
                app.set_level_up_rank(rank.into());
                app.set_show_level_up(true);
                if !settings.reduce_motion {
                    trigger_confetti(app.as_weak(), state.clone());
                }
            }
            UiEvent::StreakExtended(days) => {
                show_toast(
                    app,
                    state,
                    format!("Streak extended: {days} days!"),
                    "Keep the cosmic flame alive.".into(),
                    String::new(),
                    Color::from_rgb_u8(251, 146, 60),
                );
            }
            UiEvent::StreakFreezeUsed => {
                show_toast(
                    app,
                    state,
                    "Your streak is safe. Freeze used.".into(),
                    "A streak freeze protected your momentum.".into(),
                    String::new(),
                    Color::from_rgb_u8(34, 211, 238),
                );
            }
            UiEvent::AchievementUnlocked(def) => {
                let col = match def.rarity.as_i32() {
                    1 => Color::from_rgb_u8(96, 165, 250),
                    2 => Color::from_rgb_u8(167, 139, 250),
                    3 => Color::from_rgb_u8(255, 200, 87),
                    _ => Color::from_rgb_u8(148, 163, 184),
                };
                show_toast(
                    app,
                    state,
                    format!("Achievement Unlocked: {}", def.title),
                    format!("{} (+{} XP)", def.description, def.xp_reward),
                    String::new(),
                    col,
                );
                desktop::send_notification(
                    settings.notifications_enabled,
                    &format!("Achievement Unlocked: {}", def.title),
                    &def.description,
                );
            }
            UiEvent::Toast {
                message,
                sub,
                action,
                kind,
            } => {
                let col = match kind {
                    ToastKind::Success => Color::from_rgb_u8(52, 211, 153),
                    ToastKind::Undo => Color::from_rgb_u8(124, 92, 255),
                    ToastKind::Info => Color::from_rgb_u8(34, 211, 238),
                };
                show_toast(app, state, message, sub, action, col);
            }
            UiEvent::DataStatus(msg) => {
                app.set_settings_data_status(msg.into());
            }
        }
    }
}

fn apply_theme(app: &AppWindow, s: &AppSettings) {
    let theme = app.global::<Theme>();
    let dark = s.theme_mode != "light";
    theme.set_dark_mode(dark);
    theme.set_accent_preset(s.accent_preset);
    theme.set_text_scale(s.text_scale);
    theme.set_reduce_motion(s.reduce_motion);
}

fn project_into_ui(app: &AppWindow, snap: &AppSnapshot, state: &ControllerState) {
    let proj_map = project_lookup(&snap.projects);

    // Subtask counts per parent
    let mut sub_counts: HashMap<&str, (i32, i32)> = HashMap::new();
    for t in &snap.tasks {
        if let Some(ref pid) = t.parent_id {
            let entry = sub_counts.entry(pid.as_str()).or_insert((0, 0));
            entry.1 += 1;
            if t.status == TaskStatus::Completed {
                entry.0 += 1;
            }
        }
    }

    // Player & greeting
    let name = &snap.settings.display_name;
    let monogram = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "E".into());
    app.set_display_name(name.clone().into());
    app.set_monogram(monogram.into());
    app.set_level(snap.level_progress.level as i32);
    app.set_rank_title(snap.level_progress.rank_title.into());
    app.set_xp_in_level(snap.level_progress.xp_in_level as i32);
    app.set_xp_for_next(snap.level_progress.xp_for_next_level as i32);
    app.set_total_xp(snap.level_progress.total_xp as i32);
    app.set_streak_days(snap.streak.current as i32);
    app.set_best_streak(snap.streak.best as i32);
    app.set_streak_freezes(snap.streak.freezes as i32);
    app.set_daily_done(snap.tasks_completed_today as i32);
    app.set_daily_goal(snap.settings.daily_goal as i32);

    // Projects list with open counts
    let top_tasks: Vec<&Task> = snap
        .tasks
        .iter()
        .filter(|t| t.parent_id.is_none())
        .collect();
    let proj_items: Vec<ProjectItem> = snap
        .projects
        .iter()
        .map(|p| {
            let open_count = top_tasks
                .iter()
                .filter(|t| {
                    t.status == TaskStatus::Open && t.project_id.as_deref() == Some(p.id.as_str())
                })
                .count() as i32;
            ProjectItem {
                id: p.id.clone().into(),
                name: p.name.clone().into(),
                color: parse_hex_color(&p.color),
                color_hex: p.color.clone().into(),
                open_count,
            }
        })
        .collect();
    app.set_projects(ModelRc::new(VecModel::from(proj_items)));

    // Today groups: Overdue, Today, Done Today
    let mut overdue = Vec::new();
    let mut today_open = Vec::new();
    let mut done_today = Vec::new();
    let mut upcoming_raw: Vec<&Task> = Vec::new();

    for t in &top_tasks {
        match t.status {
            TaskStatus::Open => match t.due_at {
                Some(d)
                    if d < snap.now
                        && logical_day(d, snap.settings.day_start_hour) < snap.logical_today =>
                {
                    overdue.push(to_task_item(t, &proj_map, &sub_counts, snap.now, ""));
                    upcoming_raw.push(t);
                }
                Some(d) if logical_day(d, snap.settings.day_start_hour) == snap.logical_today => {
                    today_open.push(to_task_item(t, &proj_map, &sub_counts, snap.now, ""));
                    upcoming_raw.push(t);
                }
                Some(_) => {
                    upcoming_raw.push(t);
                }
                None => {
                    today_open.push(to_task_item(t, &proj_map, &sub_counts, snap.now, ""));
                }
            },
            TaskStatus::Completed => {
                if t.completed_at
                    .map(|c| logical_day(c, snap.settings.day_start_hour) == snap.logical_today)
                    .unwrap_or(false)
                {
                    done_today.push(to_task_item(t, &proj_map, &sub_counts, snap.now, ""));
                }
            }
            TaskStatus::Archived => {}
        }
    }

    let open_remaining = overdue.len() + today_open.len();
    let hour = Local::now().hour();
    let time_greeting = if hour < 12 {
        "Good morning"
    } else if hour < 18 {
        "Good afternoon"
    } else {
        "Good evening"
    };
    app.set_today_greeting(format!("{time_greeting}, {name}.").into());
    app.set_today_subtitle(
        if open_remaining == 0 {
            "All clear for today.".to_string()
        } else if open_remaining == 1 {
            "1 task to go.".to_string()
        } else {
            format!("{open_remaining} tasks to go.")
        }
        .into(),
    );
    app.set_today_count(open_remaining as i32);
    app.set_upcoming_count(upcoming_raw.len() as i32);
    app.set_overdue_tasks(ModelRc::new(VecModel::from(overdue)));
    app.set_today_tasks(ModelRc::new(VecModel::from(today_open)));
    app.set_done_today_tasks(ModelRc::new(VecModel::from(done_today)));

    // Upcoming grouped by day
    upcoming_raw.sort_by_key(|t| t.due_at);
    let mut last_header = String::new();
    let upcoming_items: Vec<TaskItem> = upcoming_raw
        .into_iter()
        .map(|t| {
            let h = t
                .due_at
                .map(|d| d.format("%A, %b %d").to_string())
                .unwrap_or_default();
            let show_h = if h != last_header {
                last_header = h.clone();
                h
            } else {
                String::new()
            };
            to_task_item(t, &proj_map, &sub_counts, snap.now, &show_h)
        })
        .collect();
    app.set_upcoming_tasks(ModelRc::new(VecModel::from(upcoming_items)));

    // Active project tasks
    let active_pid = app.get_active_project_id().to_string();
    if let Some(p) = proj_map.get(active_pid.as_str()) {
        app.set_active_project_name(p.name.clone().into());
        let ptasks: Vec<TaskItem> = top_tasks
            .iter()
            .filter(|t| t.project_id.as_deref() == Some(active_pid.as_str()))
            .map(|t| to_task_item(t, &proj_map, &sub_counts, snap.now, ""))
            .collect();
        app.set_project_tasks(ModelRc::new(VecModel::from(ptasks)));
    } else {
        app.set_active_project_name("Projects".into());
        app.set_project_tasks(ModelRc::new(VecModel::from(Vec::new())));
    }

    // All Tasks + search + filter
    let ql = state.search_query.to_lowercase();
    let all_items: Vec<TaskItem> = top_tasks
        .iter()
        .filter(|t| match state.search_filter {
            1 => t.status == TaskStatus::Open,
            2 => t.status == TaskStatus::Completed,
            _ => true,
        })
        .filter(|t| {
            if ql.is_empty() {
                return true;
            }
            let pname = t
                .project_id
                .as_deref()
                .and_then(|id| proj_map.get(id))
                .map(|p| p.name.as_str())
                .unwrap_or("");
            t.title.to_lowercase().contains(&ql)
                || t.notes.to_lowercase().contains(&ql)
                || pname.to_lowercase().contains(&ql)
        })
        .map(|t| to_task_item(t, &proj_map, &sub_counts, snap.now, ""))
        .collect();
    app.set_all_tasks(ModelRc::new(VecModel::from(all_items)));

    // Daily Quests
    let quest_items: Vec<QuestItem> = snap
        .daily_quests
        .iter()
        .map(|q| QuestItem {
            id: q.id.clone().into(),
            title: q.title.clone().into(),
            progress: q.progress as i32,
            target: q.target as i32,
            reward_xp: q.reward_xp as i32,
            completed: q.completed,
        })
        .collect();
    app.set_daily_quests(ModelRc::new(VecModel::from(quest_items)));

    // Achievements
    let rec_map: HashMap<&str, &codiac_core::models::AchievementRecord> = snap
        .achievements
        .iter()
        .map(|r| (r.id.as_str(), r))
        .collect();
    let mut unlocked_n = 0;
    let ach_items: Vec<AchievementItem> = catalog()
        .iter()
        .map(|def| {
            let rec = rec_map.get(def.id.as_str()).copied();
            let unlocked = rec.and_then(|r| r.unlocked_at).is_some();
            if unlocked {
                unlocked_n += 1;
            }
            let unlocked_label = rec
                .and_then(|r| r.unlocked_at)
                .map(|d| d.format("%b %d").to_string())
                .unwrap_or_default();
            AchievementItem {
                id: def.id.clone().into(),
                title: def.title.clone().into(),
                description: def.description.clone().into(),
                rarity: def.rarity.as_i32(),
                rarity_label: def.rarity.label().into(),
                progress: rec.map(|r| r.progress as i32).unwrap_or(0),
                target: def.target as i32,
                xp_reward: def.xp_reward as i32,
                unlocked,
                hidden: def.hidden,
                unlocked_label: unlocked_label.into(),
            }
        })
        .collect();
    app.set_unlocked_achievements(unlocked_n);
    app.set_achievements(ModelRc::new(VecModel::from(ach_items)));

    // Focus summary
    let sessions_today = snap
        .focus_sessions
        .iter()
        .filter(|f| logical_day(f.started_at, snap.settings.day_start_hour) == snap.logical_today)
        .count() as i32;
    let minutes_today: i32 = snap
        .focus_sessions
        .iter()
        .filter(|f| logical_day(f.started_at, snap.settings.day_start_hour) == snap.logical_today)
        .map(|f| f.actual_min as i32)
        .sum();
    let total_focus_min: i32 = snap
        .focus_sessions
        .iter()
        .map(|f| f.actual_min as i32)
        .sum();
    app.set_focus_sessions_today(sessions_today);
    app.set_focus_minutes_today(minutes_today);
    app.set_total_focus_minutes(total_focus_min);

    // Stats: total completed, XP bars (7 or 30 days), heatmap (35 days), project stats
    let total_completed = top_tasks
        .iter()
        .filter(|t| t.status == TaskStatus::Completed)
        .count() as i32;
    app.set_total_completed(total_completed);

    let days = state.stats_range_days.max(7);
    let mut xp_by_day: HashMap<chrono::NaiveDate, i64> = HashMap::new();
    for e in &snap.xp_ledger {
        let d = logical_day(e.ts, snap.settings.day_start_hour);
        *xp_by_day.entry(d).or_insert(0) += e.delta;
    }
    let mut raw_bars = Vec::with_capacity(days as usize);
    let mut max_xp: i64 = 1;
    for offset in (0..days).rev() {
        let d = snap.logical_today - ChronoDuration::days(i64::from(offset));
        let xp = (*xp_by_day.get(&d).unwrap_or(&0)).max(0);
        if xp > max_xp {
            max_xp = xp;
        }
        let label = if days == 7 {
            d.format("%a").to_string()
        } else if offset % 5 == 0 {
            d.format("%d").to_string()
        } else {
            String::new()
        };
        raw_bars.push((label, xp));
    }
    let xp_bars: Vec<XpBarPoint> = raw_bars
        .into_iter()
        .map(|(label, xp)| XpBarPoint {
            label: label.into(),
            xp: xp as i32,
            ratio: (xp as f32) / (max_xp as f32),
        })
        .collect();
    app.set_xp_bars(ModelRc::new(VecModel::from(xp_bars)));

    // Heatmap (last 35 days)
    let mut done_by_day: HashMap<chrono::NaiveDate, i32> = HashMap::new();
    for t in &top_tasks {
        if let Some(c) = t.completed_at {
            if t.status == TaskStatus::Completed {
                let d = logical_day(c, snap.settings.day_start_hour);
                *done_by_day.entry(d).or_insert(0) += 1;
            }
        }
    }
    let heatmap: Vec<HeatmapCell> = (0..35)
        .rev()
        .map(|offset| {
            let d = snap.logical_today - ChronoDuration::days(offset);
            let count = *done_by_day.get(&d).unwrap_or(&0);
            let level = match count {
                0 => 0,
                1 => 1,
                2..=3 => 2,
                4..=5 => 3,
                _ => 4,
            };
            HeatmapCell {
                day_label: d.format("%b %d").to_string().into(),
                count,
                level,
            }
        })
        .collect();
    app.set_heatmap_cells(ModelRc::new(VecModel::from(heatmap)));

    // Project stats
    let mut pstats = Vec::new();
    for p in &snap.projects {
        let done = top_tasks
            .iter()
            .filter(|t| {
                t.project_id.as_deref() == Some(p.id.as_str()) && t.status == TaskStatus::Completed
            })
            .count() as i32;
        let open = top_tasks
            .iter()
            .filter(|t| {
                t.project_id.as_deref() == Some(p.id.as_str()) && t.status == TaskStatus::Open
            })
            .count() as i32;
        let total = (done + open).max(1);
        pstats.push(ProjectStatItem {
            name: p.name.clone().into(),
            color: parse_hex_color(&p.color),
            completed: done,
            open,
            ratio: done as f32 / total as f32,
        });
    }
    app.set_project_stats(ModelRc::new(VecModel::from(pstats)));
}

fn populate_detail_drawer(app: &AppWindow, snap: &AppSnapshot, task_id: &str) {
    let proj_map = project_lookup(&snap.projects);
    let sub_counts = HashMap::new();
    if let Some(t) = snap.tasks.iter().find(|t| t.id == task_id) {
        let item = to_task_item(t, &proj_map, &sub_counts, snap.now, "");
        app.set_detail_edit_title(t.title.clone().into());
        app.set_detail_edit_notes(t.notes.clone().into());
        app.set_detail_edit_due(
            t.due_at
                .map(|d| d.format("%Y-%m-%d").to_string())
                .unwrap_or_default()
                .into(),
        );
        app.set_detail_task(item);

        let subs: Vec<SubtaskItem> = snap
            .tasks
            .iter()
            .filter(|s| s.parent_id.as_deref() == Some(task_id))
            .map(|s| SubtaskItem {
                id: s.id.clone().into(),
                title: s.title.clone().into(),
                completed: s.status == TaskStatus::Completed,
            })
            .collect();
        app.set_detail_subtasks(ModelRc::new(VecModel::from(subs)));
    }
}

fn to_task_item(
    t: &Task,
    proj_map: &HashMap<&str, &Project>,
    sub_counts: &HashMap<&str, (i32, i32)>,
    now: chrono::DateTime<Utc>,
    group_header: &str,
) -> TaskItem {
    let proj = t
        .project_id
        .as_deref()
        .and_then(|id| proj_map.get(id))
        .copied();
    let (sub_done, sub_total) = sub_counts.get(t.id.as_str()).copied().unwrap_or((0, 0));
    let is_overdue = t.status == TaskStatus::Open && t.due_at.map(|d| d < now).unwrap_or(false);
    let due_label = t
        .due_at
        .map(|d| d.format("%b %d").to_string())
        .unwrap_or_default();
    let due_iso = t
        .due_at
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default();
    let estimate_label = t.estimate_min.map(|m| format!("~{m}m")).unwrap_or_default();
    let rec_code = match t.recurrence {
        Some(Recurrence::Daily) => "daily",
        Some(Recurrence::Weekdays) => "weekdays",
        Some(Recurrence::Weekly) => "weekly",
        Some(Recurrence::Monthly) => "monthly",
        Some(Recurrence::EveryNDays(_)) => "every3d",
        None => "",
    };

    TaskItem {
        id: t.id.clone().into(),
        title: t.title.clone().into(),
        notes: t.notes.clone().into(),
        priority: t.priority.as_i32(),
        effort: t.effort.as_str().into(),
        estimate_label: estimate_label.into(),
        estimate_min: t.estimate_min.unwrap_or(0) as i32,
        due_label: due_label.into(),
        due_iso: due_iso.into(),
        is_overdue,
        project_id: t.project_id.clone().unwrap_or_default().into(),
        project_name: proj.map(|p| p.name.clone()).unwrap_or_default().into(),
        project_color: proj
            .map(|p| parse_hex_color(&p.color))
            .unwrap_or_else(|| Color::from_rgb_u8(124, 92, 255)),
        recurrence_label: t.recurrence.map(|r| r.label()).unwrap_or_default().into(),
        recurrence_code: rec_code.into(),
        completed: t.status == TaskStatus::Completed,
        subtask_done: sub_done,
        subtask_total: sub_total,
        selected: false,
        group_header: group_header.into(),
    }
}

fn toggle_focus_timer(
    weak: Weak<AppWindow>,
    state: Rc<RefCell<ControllerState>>,
    tx: Sender<DbCommand>,
) {
    let should_start = {
        let mut guard = state.borrow_mut();
        if guard.focus.running {
            guard.focus.timer.stop();
            guard.focus.running = false;
            false
        } else {
            guard.focus.running = true;
            true
        }
    };

    if let Some(a) = weak.upgrade() {
        sync_focus_ui(&a, &state.borrow().focus);
    }

    if !should_start {
        return;
    }

    let weak_tick = weak.clone();
    let st_tick = state.clone();
    state
        .borrow_mut()
        .focus
        .timer
        .start(TimerMode::Repeated, Duration::from_secs(1), move || {
            let finished = {
                let mut guard = st_tick.borrow_mut();
                if guard.focus.remaining_secs > 0 {
                    guard.focus.remaining_secs -= 1;
                }
                if guard.focus.remaining_secs == 0 {
                    guard.focus.timer.stop();
                    guard.focus.running = false;
                    let phase = guard.focus.phase;
                    let planned_min = (guard.focus.planned_secs / 60).max(1);
                    let linked = guard.focus.linked_task_id.clone();
                    guard.focus.remaining_secs = guard.focus.planned_secs;
                    Some((phase, planned_min, linked))
                } else {
                    None
                }
            };

            if let Some(a) = weak_tick.upgrade() {
                sync_focus_ui(&a, &st_tick.borrow().focus);
            }

            if let Some((phase, planned_min, linked)) = finished {
                let settings = st_tick
                    .borrow()
                    .snapshot
                    .as_ref()
                    .map(|s| s.settings.clone())
                    .unwrap_or_default();
                audio::play(
                    SoundEffect::FocusEnd,
                    settings.sounds_enabled,
                    settings.sound_volume,
                );
                if phase == 0 {
                    desktop::send_notification(
                        settings.notifications_enabled,
                        "Focus Session Complete",
                        &format!("Great work! You focused for {planned_min} minutes."),
                    );
                    let _ = tx.send(DbCommand::RecordFocusSession {
                        task_id: linked,
                        planned_min,
                        actual_min: planned_min,
                        completed: true,
                    });
                } else {
                    desktop::send_notification(
                        settings.notifications_enabled,
                        "Break Finished",
                        "Ready to jump back into focus?",
                    );
                }
            }
        });
}

fn sync_focus_ui(app: &AppWindow, f: &FocusRuntime) {
    let mins = f.remaining_secs / 60;
    let secs = f.remaining_secs % 60;
    app.set_focus_timer_display(format!("{mins:02}:{secs:02}").into());
    let progress = if f.planned_secs > 0 {
        1.0 - (f.remaining_secs as f32 / f.planned_secs as f32)
    } else {
        0.0
    };
    app.set_focus_timer_progress(progress);
    app.set_focus_phase(f.phase);
    app.set_focus_running(f.running);
    app.set_focus_planned_min((f.planned_secs / 60) as i32);
}

fn show_toast(
    app: &AppWindow,
    state: &Rc<RefCell<ControllerState>>,
    message: String,
    sub: String,
    action: String,
    accent: Color,
) {
    app.set_toast_message(message.into());
    app.set_toast_sub(sub.into());
    app.set_toast_action(action.into());
    app.set_toast_accent(accent);
    app.set_toast_visible(true);

    let weak = app.as_weak();
    state.borrow_mut().toast_timer.start(
        TimerMode::SingleShot,
        Duration::from_secs(5),
        move || {
            if let Some(a) = weak.upgrade() {
                a.set_toast_visible(false);
            }
        },
    );
}

fn trigger_xp_float(weak: Weak<AppWindow>, state: Rc<RefCell<ControllerState>>, xp: i64) {
    if let Some(a) = weak.upgrade() {
        a.set_xp_float_text(format!("+{xp} XP").into());
        a.set_xp_float_progress(0.0);
        a.set_xp_float_visible(true);
    }
    let frame = Rc::new(RefCell::new(0u32));
    let st_stop = state.clone();
    state.borrow_mut().xp_float_timer.start(
        TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            let mut f = frame.borrow_mut();
            *f += 1;
            let p = (*f as f32 / 55.0).min(1.0);
            if let Some(a) = weak.upgrade() {
                a.set_xp_float_progress(p);
                if p >= 1.0 {
                    a.set_xp_float_visible(false);
                    st_stop.borrow_mut().xp_float_timer.stop();
                }
            }
        },
    );
}

fn trigger_confetti(weak: Weak<AppWindow>, state: Rc<RefCell<ControllerState>>) {
    let palette = [
        Color::from_rgb_u8(124, 92, 255),
        Color::from_rgb_u8(34, 211, 238),
        Color::from_rgb_u8(255, 200, 87),
        Color::from_rgb_u8(52, 211, 153),
        Color::from_rgb_u8(236, 72, 153),
    ];
    let mut seed: u64 = 0x517cc1b727220a95;
    let mut next_f = || -> f32 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((seed >> 33) as f32) / (u32::MAX as f32)
    };

    let particles: Rc<RefCell<Vec<ParticleState>>> = Rc::new(RefCell::new(
        (0..42)
            .map(|i| {
                let angle = next_f() * std::f32::consts::TAU;
                let speed = 0.006 + next_f() * 0.016;
                ParticleState {
                    x: 0.5,
                    y: 0.45,
                    vx: angle.cos() * speed,
                    vy: angle.sin() * speed - 0.012,
                    size: 5.0 + next_f() * 6.0,
                    color: palette[i % palette.len()],
                }
            })
            .collect(),
    ));

    let tick = Rc::new(RefCell::new(0u32));
    let st_stop = state.clone();
    state.borrow_mut().confetti_timer.start(
        TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            let mut t = tick.borrow_mut();
            *t += 1;
            let opacity = (1.0 - (*t as f32 / 130.0)).max(0.0);
            let mut list = particles.borrow_mut();
            let ui_particles: Vec<ConfettiParticle> = list
                .iter_mut()
                .map(|p| {
                    p.x += p.vx;
                    p.y += p.vy;
                    p.vy += 0.00045; // gravity
                    ConfettiParticle {
                        x: p.x,
                        y: p.y,
                        size: p.size,
                        color: p.color,
                        opacity,
                    }
                })
                .collect();

            if let Some(a) = weak.upgrade() {
                a.set_confetti_particles(ModelRc::new(VecModel::from(ui_particles)));
            }
            if *t >= 130 {
                st_stop.borrow_mut().confetti_timer.stop();
                if let Some(a) = weak.upgrade() {
                    a.set_confetti_particles(ModelRc::new(VecModel::from(Vec::new())));
                }
            }
        },
    );
}

fn all_commands() -> Vec<CommandItem> {
    vec![
        CommandItem {
            id: "new_task".into(),
            title: "Quick Capture New Task".into(),
            shortcut: "Cmd+N".into(),
            category: "Action".into(),
        },
        CommandItem {
            id: "new_project".into(),
            title: "Create New Project".into(),
            shortcut: "".into(),
            category: "Action".into(),
        },
        CommandItem {
            id: "toggle_focus".into(),
            title: "Start / Pause Focus Timer".into(),
            shortcut: "F".into(),
            category: "Focus".into(),
        },
        CommandItem {
            id: "undo".into(),
            title: "Undo Last Complete / Delete".into(),
            shortcut: "Cmd+Z".into(),
            category: "Action".into(),
        },
        CommandItem {
            id: "go_today".into(),
            title: "Go to Today".into(),
            shortcut: "".into(),
            category: "Navigate".into(),
        },
        CommandItem {
            id: "go_upcoming".into(),
            title: "Go to Upcoming".into(),
            shortcut: "".into(),
            category: "Navigate".into(),
        },
        CommandItem {
            id: "go_projects".into(),
            title: "Go to Projects".into(),
            shortcut: "".into(),
            category: "Navigate".into(),
        },
        CommandItem {
            id: "go_all".into(),
            title: "Search All Tasks".into(),
            shortcut: "Cmd+F".into(),
            category: "Navigate".into(),
        },
        CommandItem {
            id: "go_quests".into(),
            title: "Go to Quests & Achievements".into(),
            shortcut: "".into(),
            category: "Navigate".into(),
        },
        CommandItem {
            id: "go_focus".into(),
            title: "Go to Focus Timer".into(),
            shortcut: "".into(),
            category: "Navigate".into(),
        },
        CommandItem {
            id: "go_stats".into(),
            title: "Go to Stats & Progress".into(),
            shortcut: "".into(),
            category: "Navigate".into(),
        },
        CommandItem {
            id: "go_settings".into(),
            title: "Open Settings".into(),
            shortcut: "Cmd+,".into(),
            category: "Navigate".into(),
        },
    ]
}

fn parse_hex_color(hex: &str) -> Color {
    let h = hex.trim_start_matches('#');
    if h.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&h[0..2], 16),
            u8::from_str_radix(&h[2..4], 16),
            u8::from_str_radix(&h[4..6], 16),
        ) {
            return Color::from_rgb_u8(r, g, b);
        }
    }
    Color::from_rgb_u8(124, 92, 255)
}
