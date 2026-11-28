//! Portable storage: data lives in a `storage/` folder next to the running
//! executable rather than an OS app-data directory, so the whole app
//! (binary + data) can be copied or moved as one unit. Byte-for-byte the same
//! convention and file layout as the Tauri build's `src-tauri/src/lib.rs`,
//! so an existing `storage/` directory from that build is read unchanged.

use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{MonthData, Settings, TaskTemplate, WindowState};

pub fn storage_dir() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe
        .parent()
        .ok_or_else(|| "could not resolve executable directory".to_string())?
        .join("storage");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub fn tasks_dir() -> Result<PathBuf, String> {
    let dir = storage_dir()?.join("tasks");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub fn month_key(year: i32, month: u32) -> String {
    format!("{year:04}-{month:02}")
}

pub fn month_file(year: i32, month: u32) -> Result<PathBuf, String> {
    Ok(tasks_dir()?.join(format!("{}.json", month_key(year, month))))
}

fn read_month_file(path: &Path, year: i32, month: u32) -> Result<MonthData, String> {
    if !path.exists() {
        return Ok(MonthData::empty(year, month));
    }
    let content = fs::read_to_string(path).map_err(|e| e.to_string())?;
    if content.trim().is_empty() {
        return Ok(MonthData::empty(year, month));
    }
    serde_json::from_str(&content).map_err(|e| e.to_string())
}

/// Atomic write: content lands in `<path>.tmp` first, then the OS-level
/// rename swaps it into place, so a crash mid-write never leaves a half
/// written month file behind.
fn atomic_write(path: &Path, content: &str) -> Result<(), String> {
    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, content).map_err(|e| e.to_string())?;
    fs::rename(&tmp_path, path).map_err(|e| e.to_string())
}

pub fn load_month(year: i32, month: u32) -> Result<MonthData, String> {
    let path = month_file(year, month)?;
    read_month_file(&path, year, month)
}

pub fn save_month(data: &MonthData) -> Result<(), String> {
    let path = month_file(data.year, data.month)?;
    let content = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
    atomic_write(&path, &content)
}

/// Sorted list of "YYYY-MM" keys with a saved month file.
pub fn list_months() -> Result<Vec<String>, String> {
    let dir = tasks_dir()?;
    let mut months = vec![];
    for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if let Some(name) = entry.file_name().to_str() {
            if let Some(stripped) = name.strip_suffix(".json") {
                months.push(stripped.to_string());
            }
        }
    }
    months.sort();
    Ok(months)
}

pub fn load_months(keys: &[String]) -> Result<Vec<MonthData>, String> {
    let dir = tasks_dir()?;
    let mut out = vec![];
    for key in keys {
        let parts: Vec<&str> = key.split('-').collect();
        if parts.len() != 2 {
            continue;
        }
        let year: i32 = parts[0].parse().map_err(|_| "bad year".to_string())?;
        let month: u32 = parts[1].parse().map_err(|_| "bad month".to_string())?;
        let path = dir.join(format!("{key}.json"));
        out.push(read_month_file(&path, year, month)?);
    }
    Ok(out)
}

/// Deletes every month file — all task data, permanently. Leaves
/// `settings.json` and `window-state.json` alone, since theme/zoom/window
/// position are preferences, not data the user would think of as "my tasks".
pub fn purge_all_tasks() -> Result<(), String> {
    let dir = tasks_dir()?;
    for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn settings_file() -> Result<PathBuf, String> {
    Ok(storage_dir()?.join("settings.json"))
}

pub fn load_settings() -> Result<Settings, String> {
    let path = settings_file()?;
    if !path.exists() {
        return Ok(Settings::default());
    }
    let content = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    serde_json::from_str(&content).map_err(|e| e.to_string())
}

pub fn save_settings(settings: &Settings) -> Result<(), String> {
    let path = settings_file()?;
    let content = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(&path, content).map_err(|e| e.to_string())
}

fn templates_file() -> Result<PathBuf, String> {
    Ok(storage_dir()?.join("templates.json"))
}

/// The user's default tasks. A missing or empty file means none yet.
pub fn load_templates() -> Result<Vec<TaskTemplate>, String> {
    let path = templates_file()?;
    if !path.exists() {
        return Ok(vec![]);
    }
    let content = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    if content.trim().is_empty() {
        return Ok(vec![]);
    }
    serde_json::from_str(&content).map_err(|e| e.to_string())
}

pub fn save_templates(templates: &[TaskTemplate]) -> Result<(), String> {
    let path = templates_file()?;
    let content = serde_json::to_string_pretty(templates).map_err(|e| e.to_string())?;
    atomic_write(&path, &content)
}

fn window_state_file() -> Result<PathBuf, String> {
    Ok(storage_dir()?.join("window-state.json"))
}

pub fn load_window_state() -> Option<WindowState> {
    let path = window_state_file().ok()?;
    let content = fs::read_to_string(path).ok()?;
    serde_json::from_str(&content).ok()
}

pub fn save_window_state(state: &WindowState) {
    if let Ok(path) = window_state_file() {
        if let Ok(content) = serde_json::to_string_pretty(state) {
            let _ = fs::write(path, content);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Task, TaskStatus};
    use std::sync::Mutex;

    // current_exe() is fixed per-process, so tests exercise the file-level
    // helpers directly against a temp dir rather than storage_dir() itself.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn sample_task(id: &str, order: i64) -> Task {
        Task {
            id: id.into(),
            title: "Test".into(),
            date: "2026-01-05".into(),
            time_pill: "9:00 AM".into(),
            end_time_pill: String::new(),
            priority: 5,
            color: "#7c9eff".into(),
            status: TaskStatus::Pending,
            order,
            created_at: "2026-01-01T00:00:00.000Z".into(),
            done_at: None,
        }
    }

    #[test]
    fn month_key_pads_month() {
        assert_eq!(month_key(2026, 1), "2026-01");
        assert_eq!(month_key(2026, 12), "2026-12");
    }

    #[test]
    fn read_missing_month_file_is_empty() {
        let _guard = SERIAL.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("2026-03.json");
        let data = read_month_file(&path, 2026, 3).unwrap();
        assert_eq!(data.year, 2026);
        assert_eq!(data.month, 3);
        assert!(data.tasks.is_empty());
    }

    #[test]
    fn round_trip_month_via_atomic_write() {
        let _guard = SERIAL.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("2026-05.json");
        let data = MonthData { tasks: vec![sample_task("t1", 0)], ..MonthData::empty(2026, 5) };
        let content = serde_json::to_string_pretty(&data).unwrap();
        atomic_write(&path, &content).unwrap();
        assert!(path.exists());
        assert!(!path.with_extension("json.tmp").exists());
        let read_back = read_month_file(&path, 2026, 5).unwrap();
        assert_eq!(read_back, data);
    }

    #[test]
    fn task_status_serializes_lowercase() {
        let task = sample_task("t1", 0);
        let json = serde_json::to_string(&task).unwrap();
        assert!(json.contains("\"status\":\"pending\""));
        assert!(json.contains("\"timePill\""));
        assert!(json.contains("\"createdAt\""));
    }

    #[test]
    fn parses_legacy_tauri_month_json() {
        // Exact shape the old Tauri backend wrote (status as a raw string).
        let legacy = r##"{
            "year": 2026, "month": 2,
            "tasks": [{
                "id": "abc", "title": "Legacy task", "date": "2026-02-10",
                "timePill": "10:30 AM", "priority": 3, "color": "#8fd8a4",
                "status": "done", "order": 1,
                "createdAt": "2026-02-01T00:00:00.000Z",
                "doneAt": "2026-02-10T00:00:00.000Z"
            }]
        }"##;
        let data: MonthData = serde_json::from_str(legacy).unwrap();
        assert_eq!(data.tasks[0].status, TaskStatus::Done);
        assert_eq!(data.tasks[0].done_at.as_deref(), Some("2026-02-10T00:00:00.000Z"));
    }

    #[test]
    fn settings_defaults_to_light_and_zoom_one() {
        let s = Settings::default();
        assert_eq!(s.theme, crate::model::Theme::Light);
        assert_eq!(s.zoom, 1.0);
        assert_eq!(s.date_step, crate::model::DateStep::Day);
    }

    #[test]
    fn settings_from_0_2_0_without_date_step_still_parse() {
        let s: Settings = serde_json::from_str(r#"{"theme":"dark","zoom":1.2}"#).unwrap();
        assert_eq!(s.date_step, crate::model::DateStep::Day);
    }

    #[test]
    fn month_without_applied_templates_round_trips_unchanged() {
        // Older files have no "appliedTemplates" key, and an empty map is not
        // written back, so untouched months keep their exact old shape.
        let data = MonthData::empty(2026, 1);
        let json = serde_json::to_string(&data).unwrap();
        assert!(!json.contains("appliedTemplates"));
        let back: MonthData = serde_json::from_str(r#"{"year":2026,"month":1,"tasks":[]}"#).unwrap();
        assert_eq!(back, data);
    }
}
