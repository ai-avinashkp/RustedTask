//! `TasksStore` — GPUI entity mirroring the current app's `store/tasks.tsx`.
//! Owns the selected date, the tasks for the currently-loaded month, and
//! lazily loads a new month's file only when the selected date crosses into
//! it (same "ensureMonthLoaded" behavior as the Solid store).

use std::sync::atomic::{AtomicU32, Ordering};

use gpui::Context;
use rustedtask_core::{
    model::{MonthData, Task, TaskStatus},
    storage,
};

fn today_key() -> String {
    chrono::Local::now().date_naive().format("%Y-%m-%d").to_string()
}

fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// A process-local counter appended to a timestamp so two tasks created
/// within the same millisecond still get distinct ids. Not a UUID — this app
/// never syncs across processes, so a globally-unique id isn't needed, just
/// a locally-unique one.
static ID_COUNTER: AtomicU32 = AtomicU32::new(0);

fn new_task_id() -> String {
    let n = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{n}", chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0))
}

/// Parses a `YYYY-MM-DD` date key into (year, month). Panics on malformed
/// input — every date key in this app is either `today_key()` or produced by
/// the date picker, both of which are always well-formed.
fn year_month_from_date_key(date_key: &str) -> (i32, u32) {
    let mut parts = date_key.split('-');
    let year: i32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1970);
    let month: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    (year, month)
}

pub struct TasksStore {
    pub selected_date: String,
    pub tasks: Vec<Task>,
    pub loaded_month_key: String,
    pub load_error: Option<String>,
}

impl TasksStore {
    /// Loads the month containing today and selects today.
    pub fn load_today(_cx: &mut Context<Self>) -> Self {
        let selected_date = today_key();
        let mut store =
            TasksStore { selected_date, tasks: Vec::new(), loaded_month_key: String::new(), load_error: None };
        store.ensure_month_loaded();
        store
    }

    fn ensure_month_loaded(&mut self) {
        let (year, month) = year_month_from_date_key(&self.selected_date);
        let key = storage::month_key(year, month);
        if key == self.loaded_month_key {
            return;
        }
        match storage::load_month(year, month) {
            Ok(data) => {
                self.tasks = data.tasks;
                self.loaded_month_key = key;
                self.load_error = None;
            }
            Err(e) => self.load_error = Some(e),
        }
    }

    pub fn set_selected_date(&mut self, date_key: String, cx: &mut Context<Self>) {
        self.selected_date = date_key;
        self.ensure_month_loaded();
        cx.notify();
    }

    fn tasks_for_date(&self) -> impl Iterator<Item = &Task> {
        self.tasks.iter().filter(|t| t.date == self.selected_date)
    }

    fn column(&self, status: TaskStatus) -> Vec<&Task> {
        let mut list: Vec<&Task> = self.tasks_for_date().filter(|t| t.status == status).collect();
        list.sort_by_key(|t| t.order);
        list
    }

    pub fn pending(&self) -> Vec<&Task> {
        self.column(TaskStatus::Pending)
    }

    pub fn done(&self) -> Vec<&Task> {
        self.column(TaskStatus::Done)
    }

    fn next_order(&self, status: TaskStatus) -> i64 {
        self.tasks_for_date()
            .filter(|t| t.status == status)
            .map(|t| t.order)
            .max()
            .map(|m| m + 1)
            .unwrap_or(0)
    }

    fn persist(&mut self, cx: &mut Context<Self>) {
        let (year, month) = year_month_from_date_key(&self.selected_date);
        let data = MonthData { year, month, tasks: self.tasks.clone() };
        if let Err(e) = storage::save_month(&data) {
            self.load_error = Some(e);
        }
        cx.notify();
    }

    pub fn add_task(&mut self, title: String, time_pill: String, end_time_pill: String, priority: u8, color: String, cx: &mut Context<Self>) {
        let task = Task {
            id: new_task_id(),
            title,
            date: self.selected_date.clone(),
            time_pill,
            end_time_pill,
            priority,
            color,
            status: TaskStatus::Pending,
            order: self.next_order(TaskStatus::Pending),
            created_at: now_iso(),
            done_at: None,
        };
        self.tasks.push(task);
        self.persist(cx);
    }

    pub fn update_task(
        &mut self,
        id: &str,
        title: String,
        time_pill: String,
        end_time_pill: String,
        priority: u8,
        color: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            t.title = title;
            t.time_pill = time_pill;
            t.end_time_pill = end_time_pill;
            t.priority = priority;
            t.color = color;
        }
        self.persist(cx);
    }

    pub fn delete_task(&mut self, id: &str, cx: &mut Context<Self>) {
        self.tasks.retain(|t| t.id != id);
        self.persist(cx);
    }

    /// Moves a task into `target_status`'s column at `index` (clamped to the
    /// column's length), reassigning `order` for every task in that column so
    /// the new position sticks. Handles both a same-column reorder (drag
    /// within Pending/Done) and a cross-column move (drag or the quick-toggle
    /// button, which passes `index = <column>.len()` to mean "append").
    /// Mirrors `applyMove` + `reorderColumn` in the original `TaskBoard.tsx`.
    pub fn move_task(&mut self, id: &str, target_status: TaskStatus, index: usize, cx: &mut Context<Self>) {
        let mut ids: Vec<String> = {
            let mut list = self.column(target_status);
            list.retain(|t| t.id != id);
            list.into_iter().map(|t| t.id.clone()).collect()
        };
        let index = index.min(ids.len());
        ids.insert(index, id.to_string());

        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            if t.status != target_status {
                t.status = target_status;
                t.done_at = if target_status == TaskStatus::Done { Some(now_iso()) } else { None };
            }
        }
        for (order, tid) in ids.iter().enumerate() {
            if let Some(t) = self.tasks.iter_mut().find(|t| &t.id == tid) {
                t.order = order as i64;
            }
        }
        self.persist(cx);
    }
}
