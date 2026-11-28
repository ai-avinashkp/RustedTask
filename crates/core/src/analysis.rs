//! Streaks, heatmap buckets, and bar aggregations. Function-for-function port
//! of `src/lib/analysis.ts`; `chrono::NaiveDate` replaces hand-rolled `Date`
//! arithmetic for weekday/day-in-month/add-days.

use std::collections::BTreeMap;

use chrono::{Datelike, Local, NaiveDate};

use crate::model::{MonthData, Task, TaskStatus};

pub struct AnalysisResult {
    pub all_tasks: Vec<Task>,
    pub done_tasks: Vec<Task>,
    pub pending_tasks: Vec<Task>,
    pub per_day: BTreeMap<NaiveDate, u32>,
    pub current_streak: u32,
    pub longest_streak: u32,
    pub total_done: usize,
    pub total_pending: usize,
    pub completion_rate: f64,
    pub avg_priority: f64,
    /// index 0..9 => priority 1..10
    pub priority_buckets: [u32; 10],
}

#[derive(Debug, Clone, PartialEq)]
pub struct BarDatum {
    pub label: String,
    pub value: u32,
}

pub fn flatten_tasks(months: &[MonthData]) -> Vec<Task> {
    months.iter().flat_map(|m| m.tasks.iter().cloned()).collect()
}

/// The date-only (`YYYY-MM-DD`) prefix of an ISO datetime string, parsed as a
/// `NaiveDate`. Returns `None` for anything that doesn't parse — a done-task
/// whose `doneAt` fails to parse is dropped from the per-day bucket, mirroring
/// the original code's silent `Map` no-op on a malformed key.
fn parse_date_prefix(iso: &str) -> Option<NaiveDate> {
    let prefix = iso.get(0..10)?;
    NaiveDate::parse_from_str(prefix, "%Y-%m-%d").ok()
}

/// `compute_analysis` over only the tasks scheduled on or before `today`, so
/// tasks planned for future days don't count as pending yet. Tasks with no
/// parseable date (very old files) are kept.
pub fn compute_analysis_until(months: &[MonthData], today: NaiveDate) -> AnalysisResult {
    let trimmed: Vec<MonthData> = months
        .iter()
        .map(|m| MonthData {
            tasks: m
                .tasks
                .iter()
                .filter(|t| NaiveDate::parse_from_str(&t.date, "%Y-%m-%d").map_or(true, |d| d <= today))
                .cloned()
                .collect(),
            ..MonthData::empty(m.year, m.month)
        })
        .collect();
    compute_analysis(&trimmed)
}

pub fn compute_analysis(months: &[MonthData]) -> AnalysisResult {
    let all_tasks = flatten_tasks(months);
    let done_tasks: Vec<Task> = all_tasks
        .iter()
        .filter(|t| t.status == TaskStatus::Done && t.done_at.is_some())
        .cloned()
        .collect();
    let pending_tasks: Vec<Task> =
        all_tasks.iter().filter(|t| t.status == TaskStatus::Pending).cloned().collect();

    let mut per_day: BTreeMap<NaiveDate, u32> = BTreeMap::new();
    for t in &done_tasks {
        if let Some(date) = t.done_at.as_deref().and_then(parse_date_prefix) {
            *per_day.entry(date).or_insert(0) += 1;
        }
    }

    let (current_streak, longest_streak) = compute_streaks(&per_day);

    let mut priority_buckets = [0u32; 10];
    for t in &all_tasks {
        let p = t.priority.clamp(1, 10);
        priority_buckets[(p - 1) as usize] += 1;
    }

    let total_done = done_tasks.len();
    let total_pending = pending_tasks.len();
    let total = total_done + total_pending;
    let completion_rate = if total == 0 { 0.0 } else { total_done as f64 / total as f64 };
    let avg_priority = if all_tasks.is_empty() {
        0.0
    } else {
        all_tasks.iter().map(|t| t.priority as f64).sum::<f64>() / all_tasks.len() as f64
    };

    AnalysisResult {
        all_tasks,
        done_tasks,
        pending_tasks,
        per_day,
        current_streak,
        longest_streak,
        total_done,
        total_pending,
        completion_rate,
        avg_priority,
        priority_buckets,
    }
}

pub fn compute_streaks(per_day: &BTreeMap<NaiveDate, u32>) -> (u32, u32) {
    compute_streaks_from(per_day, Local::now().date_naive())
}

/// `today` is injected so streak math is testable without depending on the
/// wall clock.
fn compute_streaks_from(per_day: &BTreeMap<NaiveDate, u32>, today: NaiveDate) -> (u32, u32) {
    if per_day.is_empty() {
        return (0, 0);
    }
    let days: Vec<NaiveDate> = per_day.keys().copied().collect(); // BTreeMap keys are already sorted
    let mut longest: u32 = 1;
    let mut run: u32 = 1;
    for i in 1..days.len() {
        let diff = (days[i] - days[i - 1]).num_days();
        if diff == 1 {
            run += 1;
        } else if diff > 1 {
            run = 1;
        }
        longest = longest.max(run);
    }

    let mut cursor = today;
    if !per_day.contains_key(&cursor) {
        cursor -= chrono::Duration::days(1);
        if !per_day.contains_key(&cursor) {
            return (0, longest);
        }
    }
    let mut current: u32 = 0;
    while per_day.contains_key(&cursor) {
        current += 1;
        cursor -= chrono::Duration::days(1);
    }

    (current, longest)
}

pub fn level_for_count(count: i32) -> i32 {
    if count < 0 {
        -1
    } else if count == 0 {
        0
    } else if count == 1 {
        1
    } else if count <= 3 {
        2
    } else if count <= 5 {
        3
    } else {
        4
    }
}

fn tasks_done_on(tasks: &[Task], mut predicate: impl FnMut(NaiveDate) -> bool) -> Vec<Task> {
    tasks
        .iter()
        .filter(|t| {
            t.status == TaskStatus::Done
                && t.done_at.as_deref().and_then(parse_date_prefix).is_some_and(&mut predicate)
        })
        .cloned()
        .collect()
}

const WEEKDAY_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

pub fn last_7_days_bars(done_tasks: &[Task]) -> Vec<BarDatum> {
    last_7_days_bars_from(done_tasks, Local::now().date_naive())
}

fn last_7_days_bars_from(done_tasks: &[Task], today: NaiveDate) -> Vec<BarDatum> {
    (0..7)
        .rev()
        .map(|i| {
            let day = today - chrono::Duration::days(i);
            let count = tasks_done_on(done_tasks, |d| d == day).len() as u32;
            // chrono weekday 0=Mon..6=Sun; remap to a Sun-first short label.
            let label = WEEKDAY_SHORT[day.weekday().num_days_from_sunday() as usize].to_string();
            BarDatum { label, value: count }
        })
        .collect()
}

pub fn month_week_bars(done_tasks: &[Task], year: i32, month: u32) -> Vec<BarDatum> {
    let days_in_month = days_in_month(year, month);
    let weeks = (days_in_month + 6) / 7;
    (0..weeks)
        .map(|w| {
            let start_day = w * 7 + 1;
            let end_day = (start_day + 6).min(days_in_month);
            let count = tasks_done_on(done_tasks, |d| {
                d.year() == year
                    && d.month() == month
                    && d.day() >= start_day
                    && d.day() <= end_day
            })
            .len() as u32;
            BarDatum { label: format!("W{}", w + 1), value: count }
        })
        .collect()
}

const MONTH_NAMES_SHORT: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn year_month_bars(done_tasks: &[Task], year: i32) -> Vec<BarDatum> {
    MONTH_NAMES_SHORT
        .iter()
        .enumerate()
        .map(|(idx, label)| {
            let month = idx as u32 + 1;
            let count =
                tasks_done_on(done_tasks, |d| d.year() == year && d.month() == month).len() as u32;
            BarDatum { label: label.to_string(), value: count }
        })
        .collect()
}

pub fn all_time_year_bars(done_tasks: &[Task]) -> Vec<BarDatum> {
    all_time_year_bars_from(done_tasks, Local::now().date_naive().year())
}

fn all_time_year_bars_from(done_tasks: &[Task], current_year: i32) -> Vec<BarDatum> {
    let mut by_year: BTreeMap<i32, u32> = BTreeMap::new();
    for t in done_tasks {
        if let Some(d) = t.done_at.as_deref().and_then(parse_date_prefix) {
            *by_year.entry(d.year()).or_insert(0) += 1;
        }
    }
    if by_year.is_empty() {
        return vec![BarDatum { label: current_year.to_string(), value: 0 }];
    }
    by_year.into_iter().map(|(y, v)| BarDatum { label: y.to_string(), value: v }).collect()
}

/// (completed, pending) among tasks *scheduled* (by `Task::date`) within
/// `from..=to`; `None` leaves that end open. Feeds the analysis page's
/// completed / pending / total cards and pie chart.
pub fn status_counts_between(tasks: &[Task], from: Option<NaiveDate>, to: Option<NaiveDate>) -> (u32, u32) {
    let mut done = 0;
    let mut pending = 0;
    for t in tasks {
        let Ok(date) = NaiveDate::parse_from_str(&t.date, "%Y-%m-%d") else { continue };
        if from.is_some_and(|f| date < f) || to.is_some_and(|e| date > e) {
            continue;
        }
        match t.status {
            TaskStatus::Done => done += 1,
            TaskStatus::Pending => pending += 1,
        }
    }
    (done, pending)
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let first_of_next = NaiveDate::from_ymd_opt(next_year, next_month, 1).unwrap();
    let first_of_this = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
    (first_of_next - first_of_this).num_days() as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TaskStatus;

    fn task(priority: u8, status: TaskStatus, done_at: Option<&str>) -> Task {
        Task {
            id: "id".into(),
            title: "t".into(),
            date: "2026-01-01".into(),
            time_pill: "9:00 AM".into(),
            end_time_pill: String::new(),
            priority,
            color: "#000".into(),
            status,
            order: 0,
            created_at: "2026-01-01T00:00:00.000Z".into(),
            done_at: done_at.map(str::to_string),
        }
    }

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn days_in_month_handles_year_boundary() {
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2024, 2), 29); // leap year
        assert_eq!(days_in_month(2026, 12), 31);
    }

    #[test]
    fn level_for_count_buckets() {
        assert_eq!(level_for_count(-1), -1);
        assert_eq!(level_for_count(0), 0);
        assert_eq!(level_for_count(1), 1);
        assert_eq!(level_for_count(3), 2);
        assert_eq!(level_for_count(5), 3);
        assert_eq!(level_for_count(6), 4);
    }

    #[test]
    fn streaks_empty_when_no_done_days() {
        let per_day = BTreeMap::new();
        assert_eq!(compute_streaks_from(&per_day, d("2026-01-10")), (0, 0));
    }

    #[test]
    fn current_streak_counts_consecutive_days_ending_today() {
        let mut per_day = BTreeMap::new();
        for day in ["2026-01-08", "2026-01-09", "2026-01-10"] {
            per_day.insert(d(day), 1);
        }
        let (current, longest) = compute_streaks_from(&per_day, d("2026-01-10"));
        assert_eq!(current, 3);
        assert_eq!(longest, 3);
    }

    #[test]
    fn current_streak_tolerates_missing_today_but_not_missing_yesterday() {
        let mut per_day = BTreeMap::new();
        per_day.insert(d("2026-01-09"), 1);
        // today (01-10) has no entry, but yesterday does -> streak still counts from yesterday.
        let (current, _) = compute_streaks_from(&per_day, d("2026-01-10"));
        assert_eq!(current, 1);

        // gap of 2+ days before "today" -> streak is broken entirely.
        let mut per_day2 = BTreeMap::new();
        per_day2.insert(d("2026-01-05"), 1);
        let (current2, _) = compute_streaks_from(&per_day2, d("2026-01-10"));
        assert_eq!(current2, 0);
    }

    #[test]
    fn longest_streak_survives_a_later_gap() {
        let mut per_day = BTreeMap::new();
        for day in ["2026-01-01", "2026-01-02", "2026-01-03", "2026-01-10"] {
            per_day.insert(d(day), 1);
        }
        let (_, longest) = compute_streaks_from(&per_day, d("2026-01-10"));
        assert_eq!(longest, 3);
    }

    #[test]
    fn priority_buckets_clamp_into_1_to_10() {
        let months = vec![MonthData {
            year: 2026,
            month: 1,
            applied_templates: Default::default(),
            tasks: vec![
                task(1, TaskStatus::Pending, None),
                task(10, TaskStatus::Pending, None),
                task(5, TaskStatus::Done, Some("2026-01-01T00:00:00.000Z")),
            ],
        }];
        let result = compute_analysis(&months);
        assert_eq!(result.priority_buckets[0], 1);
        assert_eq!(result.priority_buckets[9], 1);
        assert_eq!(result.priority_buckets[4], 1);
        assert_eq!(result.avg_priority, (1.0 + 10.0 + 5.0) / 3.0);
        assert_eq!(result.total_done, 1);
        assert_eq!(result.total_pending, 2);
        assert_eq!(result.completion_rate, 1.0 / 3.0);
    }

    #[test]
    fn done_task_without_done_at_is_excluded_from_done_bucket() {
        // Mirrors the original filter: status == "done" && t.doneAt truthy.
        let months = vec![MonthData {
            year: 2026,
            month: 1,
            applied_templates: Default::default(),
            tasks: vec![task(5, TaskStatus::Done, None)],
        }];
        let result = compute_analysis(&months);
        assert_eq!(result.total_done, 0);
        assert!(result.per_day.is_empty());
    }

    #[test]
    fn last_7_days_bars_has_seven_entries_ending_today() {
        let tasks = vec![task(5, TaskStatus::Done, Some("2026-01-10T12:00:00.000Z"))];
        let bars = last_7_days_bars_from(&tasks, d("2026-01-10"));
        assert_eq!(bars.len(), 7);
        assert_eq!(bars.last().unwrap().value, 1);
    }

    #[test]
    fn month_week_bars_splits_into_weeks() {
        let tasks = vec![
            task(5, TaskStatus::Done, Some("2026-02-01T00:00:00.000Z")),
            task(5, TaskStatus::Done, Some("2026-02-08T00:00:00.000Z")),
        ];
        let bars = month_week_bars(&tasks, 2026, 2);
        assert_eq!(bars.len(), 4); // 28 days / 7
        assert_eq!(bars[0].value, 1);
        assert_eq!(bars[1].value, 1);
    }

    #[test]
    fn year_month_bars_has_twelve_entries() {
        let tasks = vec![task(5, TaskStatus::Done, Some("2026-03-15T00:00:00.000Z"))];
        let bars = year_month_bars(&tasks, 2026);
        assert_eq!(bars.len(), 12);
        assert_eq!(bars[2].label, "Mar");
        assert_eq!(bars[2].value, 1);
    }

    #[test]
    fn all_time_year_bars_falls_back_to_current_year_when_empty() {
        let bars = all_time_year_bars_from(&[], 2026);
        assert_eq!(bars, vec![BarDatum { label: "2026".into(), value: 0 }]);
    }

    #[test]
    fn compute_analysis_until_ignores_future_tasks() {
        let mut past = task(5, TaskStatus::Pending, None);
        past.date = "2026-01-09".into();
        let mut future = task(5, TaskStatus::Pending, None);
        future.date = "2026-01-11".into();
        let mut undated = task(5, TaskStatus::Pending, None);
        undated.date = String::new();
        let months = vec![MonthData { tasks: vec![past, future, undated], ..MonthData::empty(2026, 1) }];
        let result = compute_analysis_until(&months, d("2026-01-10"));
        assert_eq!(result.total_pending, 2);
        assert_eq!(result.all_tasks.len(), 2);
    }

    #[test]
    fn status_counts_between_filters_by_scheduled_date() {
        let mut a = task(5, TaskStatus::Done, Some("2026-01-20T00:00:00.000Z"));
        a.date = "2026-01-05".into();
        let mut b = task(5, TaskStatus::Pending, None);
        b.date = "2026-01-06".into();
        let mut c = task(5, TaskStatus::Pending, None);
        c.date = "2026-02-01".into();
        let tasks = vec![a, b, c];
        assert_eq!(status_counts_between(&tasks, Some(d("2026-01-01")), Some(d("2026-01-31"))), (1, 1));
        assert_eq!(status_counts_between(&tasks, None, None), (1, 2));
        assert_eq!(status_counts_between(&tasks, Some(d("2026-01-06")), None), (0, 2));
    }

    #[test]
    fn all_time_year_bars_groups_by_year() {
        let tasks = vec![
            task(5, TaskStatus::Done, Some("2025-06-01T00:00:00.000Z")),
            task(5, TaskStatus::Done, Some("2026-01-01T00:00:00.000Z")),
        ];
        let bars = all_time_year_bars_from(&tasks, 2026);
        assert_eq!(bars, vec![
            BarDatum { label: "2025".into(), value: 1 },
            BarDatum { label: "2026".into(), value: 1 },
        ]);
    }
}
