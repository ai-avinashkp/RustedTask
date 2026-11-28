//! `TasksStore` — GPUI entity mirroring the current app's `store/tasks.tsx`.
//! Owns the selected date, the tasks for the currently-loaded month, and
//! lazily loads a new month's file only when the selected date crosses into
//! it (same "ensureMonthLoaded" behavior as the Solid store). Also owns the
//! user's default tasks (`TaskTemplate`s) and adds the daily ones to today.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

use gpui::Context;
use rustedtask_core::{
    model::{MonthData, Task, TaskStatus, TaskTemplate},
    storage,
};

pub fn today_key() -> String {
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

/// One past the highest `order` in `date`'s `status` column — i.e. "append".
fn next_order_in(tasks: &[Task], date: &str, status: TaskStatus) -> i64 {
    tasks.iter().filter(|t| t.date == date && t.status == status).map(|t| t.order).max().map_or(0, |m| m + 1)
}

pub struct TasksStore {
    pub selected_date: String,
    pub tasks: Vec<Task>,
    pub loaded_month_key: String,
    /// The loaded month's record of which daily defaults each day already got.
    applied_templates: BTreeMap<String, Vec<String>>,
    pub templates: Vec<TaskTemplate>,
    pub load_error: Option<String>,
}

impl TasksStore {
    /// Loads the month containing today, selects today, and adds any daily
    /// default tasks today doesn't have yet.
    pub fn load_today(_cx: &mut Context<Self>) -> Self {
        let selected_date = today_key();
        let mut store = TasksStore {
            selected_date,
            tasks: Vec::new(),
            loaded_month_key: String::new(),
            applied_templates: BTreeMap::new(),
            templates: Vec::new(),
            load_error: None,
        };
        match storage::load_templates() {
            Ok(t) => store.templates = t,
            Err(e) => store.load_error = Some(e),
        }
        store.ensure_month_loaded();
        store.apply_daily_templates();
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
                self.applied_templates = data.applied_templates;
                self.loaded_month_key = key;
                self.load_error = None;
            }
            Err(e) => self.load_error = Some(e),
        }
    }

    pub fn set_selected_date(&mut self, date_key: String, cx: &mut Context<Self>) {
        self.selected_date = date_key;
        self.ensure_month_loaded();
        self.apply_daily_templates();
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
        next_order_in(&self.tasks, &self.selected_date, status)
    }

    fn save_month(&mut self) {
        let (year, month) = year_month_from_date_key(&self.selected_date);
        let data = MonthData { year, month, tasks: self.tasks.clone(), applied_templates: self.applied_templates.clone() };
        if let Err(e) = storage::save_month(&data) {
            self.load_error = Some(e);
        }
    }

    fn persist(&mut self, cx: &mut Context<Self>) {
        self.save_month();
        cx.notify();
    }

    /// Appends a pending task to the selected date (no save).
    fn push_task(&mut self, title: String, time_pill: String, end_time_pill: String, priority: u8, color: String) {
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
    }

    /// Runs `f` on the task list of `date_key`'s month and saves it: the
    /// loaded month when that's the one, otherwise that month's file directly
    /// (so a task can be scheduled on any day without switching the board).
    fn with_month_of(&mut self, date_key: &str, f: impl FnOnce(&mut Vec<Task>)) {
        let (year, month) = year_month_from_date_key(date_key);
        if storage::month_key(year, month) == self.loaded_month_key {
            f(&mut self.tasks);
            self.save_month();
            return;
        }
        match storage::load_month(year, month) {
            Ok(mut data) => {
                f(&mut data.tasks);
                if let Err(e) = storage::save_month(&data) {
                    self.load_error = Some(e);
                }
            }
            Err(e) => self.load_error = Some(e),
        }
    }

    /// Adds a pending task on `date` (any day, defaulting in the UI to the
    /// selected one), at the end of that day's pending column.
    pub fn add_task(
        &mut self,
        date: String,
        title: String,
        time_pill: String,
        end_time_pill: String,
        priority: u8,
        color: String,
        cx: &mut Context<Self>,
    ) {
        let task = Task {
            id: new_task_id(),
            title,
            date: date.clone(),
            time_pill,
            end_time_pill,
            priority,
            color,
            status: TaskStatus::Pending,
            order: 0,
            created_at: now_iso(),
            done_at: None,
        };
        self.with_month_of(&date, |tasks| {
            let mut task = task;
            task.order = next_order_in(tasks, &task.date, TaskStatus::Pending);
            tasks.push(task);
        });
        cx.notify();
    }

    /// Edits a task on the selected day. A changed `date` moves it to the end
    /// of the same-status column on the new day, across month files if needed.
    pub fn update_task(
        &mut self,
        id: &str,
        date: String,
        title: String,
        time_pill: String,
        end_time_pill: String,
        priority: u8,
        color: String,
        cx: &mut Context<Self>,
    ) {
        let Some(pos) = self.tasks.iter().position(|t| t.id == id) else { return };
        {
            let t = &mut self.tasks[pos];
            t.title = title;
            t.time_pill = time_pill;
            t.end_time_pill = end_time_pill;
            t.priority = priority;
            t.color = color;
        }
        if self.tasks[pos].date != date {
            let mut moved = self.tasks.remove(pos);
            self.save_month();
            moved.date = date.clone();
            self.with_month_of(&date, |tasks| {
                moved.order = next_order_in(tasks, &moved.date, moved.status);
                tasks.push(moved);
            });
        } else {
            self.save_month();
        }
        cx.notify();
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

    // --- default tasks ------------------------------------------------------

    /// Adds every daily default task that today hasn't received yet. Runs only
    /// while today is the selected day — so browsing past or future days never
    /// back-fills them — and each one is recorded in `applied_templates`, so a
    /// daily task the user deletes or edits isn't re-added on the next launch.
    fn apply_daily_templates(&mut self) {
        let today = today_key();
        if self.selected_date != today || self.loaded_month_key.is_empty() {
            return;
        }
        let applied = self.applied_templates.get(&today).cloned().unwrap_or_default();
        let due: Vec<TaskTemplate> = self.templates.iter().filter(|t| t.daily && !applied.contains(&t.id)).cloned().collect();
        if due.is_empty() {
            return;
        }
        for t in &due {
            self.push_task(t.title.clone(), t.time_pill.clone(), t.end_time_pill.clone(), t.priority, t.color.clone());
        }
        self.applied_templates.entry(today).or_default().extend(due.into_iter().map(|t| t.id));
        self.save_month();
    }

    fn save_templates(&mut self) {
        if let Err(e) = storage::save_templates(&self.templates) {
            self.load_error = Some(e);
        }
    }

    pub fn add_template(&mut self, title: String, time_pill: String, end_time_pill: String, priority: u8, color: String, daily: bool, cx: &mut Context<Self>) {
        self.templates.push(TaskTemplate { id: new_task_id(), title, time_pill, end_time_pill, priority, color, daily });
        self.save_templates();
        self.apply_daily_templates();
        cx.notify();
    }

    pub fn update_template(
        &mut self,
        id: &str,
        title: String,
        time_pill: String,
        end_time_pill: String,
        color: String,
        daily: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(t) = self.templates.iter_mut().find(|t| t.id == id) {
            t.title = title;
            t.time_pill = time_pill;
            t.end_time_pill = end_time_pill;
            t.color = color;
            t.daily = daily;
        }
        self.save_templates();
        self.apply_daily_templates();
        cx.notify();
    }

    pub fn set_template_daily(&mut self, id: &str, daily: bool, cx: &mut Context<Self>) {
        if let Some(t) = self.templates.iter_mut().find(|t| t.id == id) {
            t.daily = daily;
        }
        self.save_templates();
        self.apply_daily_templates();
        cx.notify();
    }

    pub fn delete_template(&mut self, id: &str, cx: &mut Context<Self>) {
        self.templates.retain(|t| t.id != id);
        self.save_templates();
        cx.notify();
    }

    /// The Default tasks dialog's "+ Add": puts a copy on the selected day.
    pub fn add_template_to_selected_date(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(t) = self.templates.iter().find(|t| t.id == id).cloned() else { return };
        self.push_task(t.title, t.time_pill, t.end_time_pill, t.priority, t.color);
        self.persist(cx);
    }
}
