//! `AnalysisPageView` — GPUI port of `AnalysisPage.tsx` + the three
//! `components/analysis/*` charts. The priority "donut" becomes a stacked
//! horizontal bar (a deliberate scope call — gpui's `Path` has no arc
//! primitive, so a true conic ring would mean hand-rolling bezier-approximated
//! arcs for one decorative chart).

use chrono::{Datelike, NaiveDate};
use gpui::{div, prelude::*, rgb, rgba, Context, MouseButton, MouseDownEvent, SharedString};
use rustedtask_core::{
    analysis::{all_time_year_bars, compute_analysis, last_7_days_bars, level_for_count, month_week_bars, year_month_bars, AnalysisResult, BarDatum},
    model::MonthData,
    storage,
};

use crate::settings::AppSettings;
use crate::theme::{mix_color, u, Palette};

#[derive(Clone, Copy, PartialEq)]
pub enum RangeKind {
    Weekly,
    Monthly,
    Yearly,
    AllTime,
}

impl RangeKind {
    const ALL: [RangeKind; 4] = [RangeKind::Weekly, RangeKind::Monthly, RangeKind::Yearly, RangeKind::AllTime];

    fn label(self) -> &'static str {
        match self {
            RangeKind::Weekly => "This Week",
            RangeKind::Monthly => "This Month",
            RangeKind::Yearly => "This Year",
            RangeKind::AllTime => "All Time",
        }
    }
}

/// Small hover tooltip for a heatmap day cell — completed/pending counts for
/// that specific day.
struct DayTooltip {
    text: String,
    bg: u32,
    text_color: u32,
    border: u32,
}

impl Render for DayTooltip {
    fn render(&mut self, _window: &mut gpui::Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(u(8.))
            .py(u(5.))
            .rounded(u(6.))
            .bg(rgb(self.bg))
            .border_1()
            .border_color(rgb(self.border))
            .text_size(u(11.))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(rgb(self.text_color))
            .child(self.text.clone())
    }
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let first_next = NaiveDate::from_ymd_opt(ny, nm, 1).unwrap();
    let first_this = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
    (first_next - first_this).num_days() as u32
}

/// Loads every month on disk plus the current month (even if it has no file
/// yet), same as the original page's `onMount`.
fn load_all_months() -> Vec<MonthData> {
    let today = chrono::Local::now().date_naive();
    let now_key = storage::month_key(today.year(), today.month());
    let mut keys = storage::list_months().unwrap_or_default();
    if !keys.contains(&now_key) {
        keys.push(now_key);
    }
    storage::load_months(&keys).unwrap_or_default()
}

pub struct AnalysisPageView {
    analysis: AnalysisResult,
    range: RangeKind,
    /// (year, month) the heatmap is currently browsing — independent of the
    /// range tabs below it, same as the original `MonthHeatmap`'s own state.
    heatmap_view: (i32, u32),
}

impl AnalysisPageView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe_global::<AppSettings>(|_, cx| cx.notify()).detach();
        let months = load_all_months();
        let analysis = compute_analysis(&months);
        let today = chrono::Local::now().date_naive();
        AnalysisPageView { analysis, range: RangeKind::Weekly, heatmap_view: (today.year(), today.month()) }
    }

    fn set_range(&mut self, r: RangeKind, cx: &mut Context<Self>) {
        self.range = r;
        cx.notify();
    }

    fn shift_heatmap(&mut self, delta: i32, cx: &mut Context<Self>) {
        let (year, month) = self.heatmap_view;
        let mut mi = month as i32 - 1 + delta;
        let mut y = year;
        while mi < 0 {
            mi += 12;
            y -= 1;
        }
        while mi > 11 {
            mi -= 12;
            y += 1;
        }
        self.heatmap_view = (y, (mi + 1) as u32);
        cx.notify();
    }

    fn bars(&self) -> Vec<BarDatum> {
        let today = chrono::Local::now().date_naive();
        match self.range {
            RangeKind::Weekly => last_7_days_bars(&self.analysis.done_tasks),
            RangeKind::Monthly => month_week_bars(&self.analysis.done_tasks, today.year(), today.month()),
            RangeKind::Yearly => year_month_bars(&self.analysis.done_tasks, today.year()),
            RangeKind::AllTime => all_time_year_bars(&self.analysis.done_tasks),
        }
    }

    // --- small UI helpers --------------------------------------------------

    fn panel(&self, palette: &Palette, title: &str) -> gpui::Div {
        palette
            .neo_raised(div())
            .flex()
            .flex_col()
            .p(u(10.))
            .gap(u(2.))
            .child(
                div()
                    .font_weight(gpui::FontWeight::EXTRA_BOLD)
                    .text_size(u(11.5))
                    .text_color(rgb(palette.text_muted))
                    .child(title.to_uppercase()),
            )
    }

    fn stat_tile(&self, value: String, label: &str, color: u32, palette: &Palette) -> gpui::Div {
        palette
            .neo_inset(div())
            .flex_1()
            .min_w(u(100.))
            .flex()
            .flex_col()
            .p(u(8.))
            .gap(u(2.))
            .child(div().font_weight(gpui::FontWeight::EXTRA_BOLD).text_size(u(19.)).text_color(rgb(color)).child(value))
            .child(div().text_size(u(10.)).font_weight(gpui::FontWeight::BOLD).text_color(rgb(palette.text_muted)).child(label.to_string()))
    }

    fn bar_row(&self, label: String, value: String, fraction: f32, fill: u32, palette: &Palette) -> gpui::Div {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(u(6.))
            .mb(u(5.))
            .child(div().w(u(66.)).flex_shrink_0().text_size(u(11.)).text_color(rgb(palette.text_muted)).child(label))
            .child(
                div()
                    .flex_1()
                    .h(u(9.))
                    .rounded_full()
                    .bg(rgb(palette.bg_sunken))
                    .border_1()
                    .border_color(rgba(palette.border_soft))
                    .overflow_hidden()
                    .child(div().h_full().rounded_full().bg(rgb(fill)).w(gpui::relative(fraction.clamp(0., 1.)))),
            )
            .child(div().w(u(22.)).flex_shrink_0().text_size(u(11.)).font_weight(gpui::FontWeight::BOLD).text_color(rgb(palette.text)).child(value))
    }

    fn render_heatmap(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let (year, month) = self.heatmap_view;
        const MONTHS_FULL: [&str; 12] = [
            "January", "February", "March", "April", "May", "June", "July", "August", "September", "October",
            "November", "December",
        ];
        const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        const LEVEL_FRACTION: [f32; 5] = [0.0, 0.3, 0.55, 0.78, 1.0];

        let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
        let start_offset = first.weekday().num_days_from_sunday();
        let days = days_in_month(year, month);

        let mut month_total: u32 = 0;
        let mut cells: Vec<Option<(u32, i32)>> = vec![None; start_offset as usize];
        for day in 1..=days {
            let d = NaiveDate::from_ymd_opt(year, month, day).unwrap();
            let count = self.analysis.per_day.get(&d).copied().unwrap_or(0);
            month_total += count;
            cells.push(Some((day, count as i32)));
        }
        while cells.len() % 7 != 0 {
            cells.push(None);
        }

        // Big, fixed-size hit targets, pinned to the true left/right edges via
        // a flex_1 spacer either side of the label — so clicking never shifts
        // them, even though the label's own width changes with the month name.
        let nav_button = |glyph: &'static str, delta: i32, palette: &Palette, cx: &mut Context<Self>| {
            div()
                .flex_shrink_0()
                .size(u(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(u(7.))
                .cursor_pointer()
                .border_1()
                .border_color(gpui::transparent_black())
                .text_size(u(15.))
                .text_color(rgb(palette.text_muted))
                .hover(move |s| s.bg(rgba(palette.border_soft)).text_color(rgb(palette.text)).border_color(rgb(palette.accent)))
                .child(glyph)
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, cx| this.shift_heatmap(delta, cx)))
        };

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .w_full()
            .mb(u(8.))
            .child(nav_button("‹", -1, palette, cx))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_baseline()
                    .justify_center()
                    .gap(u(6.))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::EXTRA_BOLD)
                            .text_size(u(13.5))
                            .text_color(rgb(palette.text))
                            .child(format!("{} {}", MONTHS_FULL[(month - 1) as usize], year)),
                    )
                    .child(div().text_size(u(10.5)).text_color(rgb(palette.text_muted)).child(format!("{month_total} completed"))),
            )
            .child(nav_button("›", 1, palette, cx));

        // Tasks originally scheduled for a given day that are still pending
        // (a different dimension than `per_day`, which tracks completions).
        let mut pending_by_date: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
        for t in &self.analysis.pending_tasks {
            *pending_by_date.entry(t.date.clone()).or_insert(0) += 1;
        }

        let mut weekday_row = div().flex().flex_row().gap(u(3.));
        for w in WEEKDAYS {
            weekday_row = weekday_row.child(
                div().w(u(30.)).flex().items_center().justify_center().text_size(u(10.)).font_weight(gpui::FontWeight::BOLD).text_color(rgb(palette.text_muted)).child(w),
            );
        }

        let mut grid = div().flex().flex_row().flex_wrap().gap(u(3.));
        for cell in cells {
            match cell {
                None => {
                    grid = grid.child(div().w(u(30.)).h(u(30.)));
                }
                Some((day, count)) => {
                    let level = level_for_count(count).max(0) as usize;
                    let bg = mix_color(palette.bg_sunken, palette.accent, LEVEL_FRACTION[level]);
                    let text_color = if level >= 3 { 0xffffff } else { palette.text_muted };

                    let date_key = format!("{year:04}-{month:02}-{day:02}");
                    let pending = pending_by_date.get(&date_key).copied().unwrap_or(0);
                    let tooltip_text = format!("{count} completed · {pending} pending");
                    let (tip_bg, tip_text, tip_border) = (palette.bg_elevated, palette.text, palette.border_contrast);

                    grid = grid.child(
                        div()
                            .id(SharedString::from(date_key.clone()))
                            .w(u(30.))
                            .h(u(30.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(u(6.))
                            .border_1()
                            .border_color(rgba(palette.border_soft))
                            .bg(rgb(bg))
                            .text_size(u(10.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(text_color))
                            .child(day.to_string())
                            .tooltip(move |_, cx| {
                                cx.new(|_| DayTooltip { text: tooltip_text.clone(), bg: tip_bg, text_color: tip_text, border: tip_border }).into()
                            }),
                    );
                }
            }
        }

        div()
            .flex()
            .flex_col()
            .child(header)
            .child(div().id("heatmap-scroll").overflow_x_scroll().flex().flex_col().gap(u(3.)).child(weekday_row).child(grid))
    }

    fn render_priority_breakdown(&self, palette: &Palette) -> impl IntoElement {
        let b = &self.analysis.priority_buckets;
        let low: u32 = b[0..3].iter().sum();
        let mid: u32 = b[3..7].iter().sum();
        let high: u32 = b[7..10].iter().sum();
        let total = (low + mid + high).max(1);

        let segment = |value: u32, color: u32| {
            div().h_full().bg(rgb(color)).w(gpui::relative(value as f32 / total as f32))
        };

        let bar = div()
            .flex()
            .flex_row()
            .h(u(22.))
            .w_full()
            .rounded_full()
            .overflow_hidden()
            .border_1()
            .border_color(rgba(palette.border_soft))
            .child(segment(low, palette.success))
            .child(segment(mid, 0xc98a1c))
            .child(segment(high, palette.danger));

        let legend_item = |color: u32, text: String, palette: &Palette| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(u(6.))
                .text_size(u(12.))
                .text_color(rgb(palette.text))
                .child(div().size(u(9.)).rounded(u(2.)).bg(rgb(color)))
                .child(text)
        };

        div()
            .flex()
            .flex_col()
            .gap(u(8.))
            .child(bar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(u(4.))
                    .child(legend_item(palette.success, format!("Low priority (1-3): {low}"), palette))
                    .child(legend_item(0xc98a1c, format!("Mid priority (4-7): {mid}"), palette))
                    .child(legend_item(palette.danger, format!("High priority (8-10): {high}"), palette)),
            )
    }
}

impl Render for AnalysisPageView {
    fn render(&mut self, _window: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::for_theme(cx.global::<AppSettings>().0.theme);
        let a = &self.analysis;

        let hero_stats = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(u(6.))
            .child(self.stat_tile(format!("🔥 {}", a.current_streak), "Current streak (days)", palette.accent, &palette))
            .child(self.stat_tile(a.longest_streak.to_string(), "Longest streak (days)", palette.text, &palette))
            .child(self.stat_tile(a.total_done.to_string(), "Tasks completed all-time", palette.success, &palette))
            .child(self.stat_tile(a.total_pending.to_string(), "Still pending", palette.danger, &palette))
            .child(self.stat_tile(format!("{}%", (a.completion_rate * 100.0).round()), "Completion rate", palette.text, &palette));

        let hero_section = palette.neo_raised(div()).flex().flex_col().p(u(10.)).gap(u(8.)).child(hero_stats).child(self.render_heatmap(&palette, cx));

        let mut range_tabs = div().flex().flex_row().gap(u(4.));
        for r in RangeKind::ALL {
            let selected = r == self.range;
            range_tabs = range_tabs.child(
                div()
                    .px(u(10.))
                    .py(u(5.))
                    .rounded(u(8.))
                    .cursor_pointer()
                    .text_size(u(12.5))
                    .font_weight(gpui::FontWeight::BOLD)
                    .bg(if selected { rgb(palette.accent) } else { rgb(palette.bg_elevated) })
                    .text_color(if selected { rgb(0xffffff) } else { rgb(palette.text) })
                    .border_1()
                    .border_color(rgba(palette.border_contrast))
                    .hover(move |s| s.border_color(rgb(if selected { palette.text } else { palette.accent })))
                    .child(r.label())
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, cx| this.set_range(r, cx))),
            );
        }

        let bars = self.bars();
        let range_total: u32 = bars.iter().map(|b| b.value).sum();
        let max_bar = bars.iter().map(|b| b.value).max().unwrap_or(0).max(1);
        let mut bar_chart = div().flex().flex_col();
        for bar in &bars {
            bar_chart = bar_chart.child(self.bar_row(bar.label.clone(), bar.value.to_string(), bar.value as f32 / max_bar as f32, palette.accent, &palette));
        }

        let charts_grid = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(u(6.))
            .child(
                self.panel(&palette, &format!("Tasks completed · {} ({range_total})", self.range.label()))
                    .flex_1()
                    .min_w(u(220.))
                    .child(bar_chart),
            )
            .child(
                self.panel(&palette, "Priority breakdown (all tasks)")
                    .flex_1()
                    .min_w(u(220.))
                    .child(self.render_priority_breakdown(&palette)),
            );

        let done_plus_pending = (a.total_done + a.total_pending).max(1) as f32;
        let snapshot = self
            .panel(&palette, "Snapshot")
            .child(self.bar_row("Avg priority".to_string(), format!("{:.1}", a.avg_priority), (a.avg_priority / 10.0) as f32, palette.accent, &palette))
            .child(self.bar_row("Done".to_string(), a.total_done.to_string(), a.total_done as f32 / done_plus_pending, palette.success, &palette))
            .child(self.bar_row("Pending".to_string(), a.total_pending.to_string(), a.total_pending as f32 / done_plus_pending, palette.danger, &palette));

        div()
            .id("analysis-page")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(u(6.))
            .p(u(4.))
            .bg(rgb(palette.bg))
            .child(hero_section)
            .child(range_tabs)
            .child(charts_grid)
            .child(snapshot)
    }
}
