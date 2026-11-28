//! Data model. Field names/casing mirror the original Tauri JSON shape
//! exactly (`serde(rename)` where the JS side used camelCase) so existing
//! `storage/` directories from the Tauri build stay readable byte-for-byte.

use std::collections::BTreeMap;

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
    /// date key (YYYY-MM-DD) -> ids of the daily default tasks already added
    /// to that day. Recorded separately from the tasks themselves so a daily
    /// task the user deletes stays deleted instead of reappearing on reload.
    #[serde(rename = "appliedTemplates", default, skip_serializing_if = "BTreeMap::is_empty")]
    pub applied_templates: BTreeMap<String, Vec<String>>,
}

impl MonthData {
    pub fn empty(year: i32, month: u32) -> Self {
        MonthData { year, month, tasks: vec![], applied_templates: BTreeMap::new() }
    }
}

/// A reusable "default task". Added to a day by hand from the Default tasks
/// dialog, or — when `daily` is set — automatically to every new day.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct TaskTemplate {
    pub id: String,
    pub title: String,
    #[serde(rename = "timePill")]
    pub time_pill: String,
    #[serde(rename = "endTimePill", default)]
    pub end_time_pill: String,
    pub priority: u8,
    pub color: String,
    #[serde(default)]
    pub daily: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
}

/// How far the date bar's ‹ / › arrows move the selected date.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum DateStep {
    #[default]
    Day,
    Week,
    Month,
    Year,
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq)]
pub struct Settings {
    pub theme: Theme,
    pub zoom: f64,
    /// Added after 0.2.0, so older settings files default it to `Day`.
    #[serde(rename = "dateStep", default)]
    pub date_step: DateStep,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: Theme::Light, zoom: 1.0, date_step: DateStep::Day }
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
