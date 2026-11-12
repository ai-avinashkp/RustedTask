//! Data model. Field names/casing mirror the original Tauri JSON shape
//! exactly (`serde(rename)` where the JS side used camelCase) so existing
//! `storage/` directories from the Tauri build stay readable byte-for-byte.

use serde::{Deserialize, Serialize};

pub const PRESET_COLORS: [&str; 8] = [
    "#7c9eff", "#8fd8a4", "#ffd580", "#ff9d9d", "#c9a2ff", "#7fe3d8", "#ffb1d9", "#b0b7c6",
];

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Pending,
    Done,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct Task {
    pub id: String,
    pub title: String,
    /// YYYY-MM-DD, the day this task belongs to.
    #[serde(default)]
    pub date: String,
    #[serde(rename = "timePill")]
    pub time_pill: String,
    /// End-of-task time pill, e.g. "10:00 AM". Empty string means "no end
    /// time set" — added after the original Tauri build shipped, so it
    /// defaults to empty on any pre-existing task file that lacks it.
    #[serde(rename = "endTimePill", default)]
    pub end_time_pill: String,
    /// 1-10.
    pub priority: u8,
    /// Hex color, e.g. "#7c9eff".
    pub color: String,
    pub status: TaskStatus,
    pub order: i64,
    /// ISO datetime.
    #[serde(rename = "createdAt")]
    pub created_at: String,
    /// ISO datetime, set when the task is marked done.
    #[serde(rename = "doneAt")]
    pub done_at: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct MonthData {
    pub year: i32,
    /// 1-12.
    pub month: u32,
    pub tasks: Vec<Task>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq)]
pub struct Settings {
    pub theme: Theme,
    pub zoom: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: Theme::Light, zoom: 1.0 }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Default)]
pub struct WindowState {
    pub width: u32,
    pub height: u32,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub maximized: bool,
}
