use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    P1 = 1,
    P2 = 2,
    P3 = 3,
    P4 = 4,
}

impl Priority {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::P1,
            2 => Self::P2,
            3 => Self::P3,
            _ => Self::P4,
        }
    }

    pub fn as_i32(self) -> i32 {
        self as i32
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::P1 => "P1",
            Self::P2 => "P2",
            Self::P3 => "P3",
            Self::P4 => "P4",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Effort {
    S,
    M,
    L,
}

impl Effort {
    pub fn from_str_code(s: &str) -> Self {
        match s.to_ascii_uppercase().as_str() {
            "M" => Self::M,
            "L" => Self::L,
            _ => Self::S,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::S => "S",
            Self::M => "M",
            Self::L => "L",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Open,
    Completed,
    Archived,
}

impl TaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Completed => "completed",
            Self::Archived => "archived",
        }
    }

    pub fn from_str_code(s: &str) -> Self {
        match s {
            "completed" => Self::Completed,
            "archived" => Self::Archived,
            _ => Self::Open,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "interval", rename_all = "snake_case")]
pub enum Recurrence {
    Daily,
    Weekdays,
    Weekly,
    Monthly,
    EveryNDays(u32),
}

impl Recurrence {
    pub fn label(self) -> String {
        match self {
            Self::Daily => "Daily".to_string(),
            Self::Weekdays => "Weekdays".to_string(),
            Self::Weekly => "Weekly".to_string(),
            Self::Monthly => "Monthly".to_string(),
            Self::EveryNDays(n) => format!("Every {n}d"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub color: String,
    pub icon: String,
    pub archived: bool,
    pub created_at: DateTime<Utc>,
}

impl Project {
    pub fn new(name: impl Into<String>, color: impl Into<String>, now: DateTime<Utc>) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: name.into(),
            color: color.into(),
            icon: "projects".to_string(),
            archived: false,
            created_at: now,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub parent_id: Option<String>,
    pub project_id: Option<String>,
    pub title: String,
    pub notes: String,
    pub priority: Priority,
    pub effort: Effort,
    pub estimate_min: Option<u32>,
    pub due_at: Option<DateTime<Utc>>,
    pub recurrence: Option<Recurrence>,
    pub status: TaskStatus,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub sort_order: i64,
}

impl Task {
    pub fn new(title: impl Into<String>, now: DateTime<Utc>) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            parent_id: None,
            project_id: None,
            title: title.into(),
            notes: String::new(),
            priority: Priority::P4,
            effort: Effort::S,
            estimate_min: None,
            due_at: None,
            recurrence: None,
            status: TaskStatus::Open,
            completed_at: None,
            created_at: now,
            sort_order: 0,
        }
    }

    pub fn is_subtask(&self) -> bool {
        self.parent_id.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XpEntry {
    pub id: String,
    pub ts: DateTime<Utc>,
    pub delta: i64,
    pub reason: String,
    pub ref_task_id: Option<String>,
    pub ref_quest_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct StreakState {
    pub current: u32,
    pub best: u32,
    pub last_active_day: Option<NaiveDate>,
    pub freezes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestKind {
    CompleteTasks,
    CompleteHighPriority,
    CompleteFocusSession,
    ClearOverdue,
    FinishBeforeNoon,
    CompleteSubtasks,
    FocusMinutes,
}

impl QuestKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CompleteTasks => "complete_tasks",
            Self::CompleteHighPriority => "complete_high_priority",
            Self::CompleteFocusSession => "complete_focus_session",
            Self::ClearOverdue => "clear_overdue",
            Self::FinishBeforeNoon => "finish_before_noon",
            Self::CompleteSubtasks => "complete_subtasks",
            Self::FocusMinutes => "focus_minutes",
        }
    }

    pub fn from_str_code(s: &str) -> Self {
        match s {
            "complete_high_priority" => Self::CompleteHighPriority,
            "complete_focus_session" => Self::CompleteFocusSession,
            "clear_overdue" => Self::ClearOverdue,
            "finish_before_noon" => Self::FinishBeforeNoon,
            "complete_subtasks" => Self::CompleteSubtasks,
            "focus_minutes" => Self::FocusMinutes,
            _ => Self::CompleteTasks,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quest {
    pub id: String,
    pub day: NaiveDate,
    pub kind: QuestKind,
    pub title: String,
    pub target: u32,
    pub progress: u32,
    pub reward_xp: i64,
    pub completed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rarity {
    Common = 0,
    Rare = 1,
    Epic = 2,
    Legendary = 3,
}

impl Rarity {
    pub fn as_i32(self) -> i32 {
        self as i32
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Common => "Common",
            Self::Rare => "Rare",
            Self::Epic => "Epic",
            Self::Legendary => "Legendary",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementDef {
    pub id: String,
    pub title: String,
    pub description: String,
    pub rarity: Rarity,
    pub target: u32,
    pub xp_reward: i64,
    pub hidden: bool,
    pub icon: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementRecord {
    pub id: String,
    pub unlocked_at: Option<DateTime<Utc>>,
    pub progress: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusSession {
    pub id: String,
    pub task_id: Option<String>,
    pub started_at: DateTime<Utc>,
    pub planned_min: u32,
    pub actual_min: u32,
    pub completed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    pub display_name: String,
    pub onboarding_done: bool,
    pub theme_mode: String, // "dark" | "light" | "system"
    pub accent_preset: i32, // 0..=3
    pub text_scale: f32,    // 0.9 | 1.0 | 1.1 | 1.25
    pub reduce_motion: bool,
    pub sounds_enabled: bool,
    pub sound_volume: f32, // 0.0..=1.0
    pub notifications_enabled: bool,
    pub close_to_tray: bool,
    pub launch_at_login: bool,
    pub global_hotkey: String,
    pub day_start_hour: u32,
    pub daily_goal: u32,
    pub focus_min: u32,
    pub short_break_min: u32,
    pub long_break_min: u32,
    pub week_start_day: String, // "monday" | "sunday"
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            display_name: "Explorer".to_string(),
            onboarding_done: false,
            theme_mode: "dark".to_string(),
            accent_preset: 0,
            text_scale: 1.0,
            reduce_motion: false,
            sounds_enabled: false,
            sound_volume: 0.4,
            notifications_enabled: true,
            close_to_tray: true,
            launch_at_login: false,
            global_hotkey: "Cmd+Shift+Space".to_string(),
            day_start_hour: crate::balance::DEFAULT_DAY_START_HOUR,
            daily_goal: crate::balance::DEFAULT_DAILY_GOAL,
            focus_min: crate::balance::DEFAULT_FOCUS_MINUTES,
            short_break_min: crate::balance::DEFAULT_SHORT_BREAK_MINUTES,
            long_break_min: crate::balance::DEFAULT_LONG_BREAK_MINUTES,
            week_start_day: "monday".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportBundle {
    pub schema_version: i32,
    pub exported_at: DateTime<Utc>,
    pub projects: Vec<Project>,
    pub tasks: Vec<Task>,
    pub xp_ledger: Vec<XpEntry>,
    pub streak_state: StreakState,
    pub quests: Vec<Quest>,
    pub achievements: Vec<AchievementRecord>,
    pub focus_sessions: Vec<FocusSession>,
    pub settings: AppSettings,
}
