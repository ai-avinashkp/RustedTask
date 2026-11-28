//! `AnalysisPageView` — GPUI port of `AnalysisPage.tsx`: a flush strip of
//! headline stats, the monthly heatmap card, then per-range completed /
//! pending / total cards with a pie chart (drawn on a `canvas` as polygon
//! fans), and the priority breakdown as a stacked bar.

use chrono::{Datelike, NaiveDate};
use gpui::{canvas, div, point, prelude::*, px, rgb, rgba, Context, Hsla, MouseButton, MouseDownEvent, PathBuilder, SharedString};
use rustedtask_core::{
    analysis::{compute_analysis_until, level_for_count, status_counts_between, AnalysisResult},
    model::MonthData,
    storage,
};

use crate::settings::AppSettings;
use crate::theme::{mix_color, u, Palette, DIVIDER_PX};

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
            .border_color(rgba(self.border))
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

/// A filled pie of `(value, color)` slices, clockwise from 12 o'clock. Each
/// slice is a polygon fan (one vertex per 2°), which stays smooth at any zoom
/// without fiddling with SVG-style arc flags. All-zero data draws one solid
/// `empty_color` disc.
fn pie_chart(slices: &[(u32, u32)], empty_color: u32) -> gpui::Canvas<()> {
    let slices = slices.to_vec();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let total: u32 = slices.iter().map(|s| s.0).sum();
            let r = f32::from(bounds.size.width.min(bounds.size.height)) / 2.0;
            let c = bounds.center();
            let wedge = |start: f32, end: f32| {
                let mut b = PathBuilder::fill();
                b.move_to(c);
                let steps = (((end - start).to_degrees() / 2.0).ceil() as usize).max(1);
                for i in 0..=steps {
                    let a = start + (end - start) * i as f32 / steps as f32;
                    b.line_to(point(c.x + px(r * a.cos()), c.y + px(r * a.sin())));
                }
                b.close();
                b.build().ok()
            };
            let top = -std::f32::consts::FRAC_PI_2;
            if total == 0 {
                if let Some(p) = wedge(top, top + std::f32::consts::TAU) {
                    window.paint_path(p, Hsla::from(rgb(empty_color)));
                }
                return;
            }
            let mut angle = top;
            for &(value, color) in &slices {
                if value == 0 {
                    continue;
                }
                let sweep = std::f32::consts::TAU * value as f32 / total as f32;
                if let Some(p) = wedge(angle, angle + sweep) {
                    window.paint_path(p, Hsla::from(rgb(color)));
                }
                angle += sweep;
            }
        },
    )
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
        let today = chrono::Local::now().date_naive();
        // Tasks planned for future days don't count (as pending or otherwise)
        // until their day arrives.
        let analysis = compute_analysis_until(&months, today);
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

    // --- small UI helpers --------------------------------------------------

    /// A borderless section panel; big cards have no border (see `render`).
    fn panel(&self, palette: &Palette, title: &str) -> gpui::Div {
        div()
            .bg(rgb(palette.bg_elevated))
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

    fn render_heatmap(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let (year, month) = self.heatmap_view;
        const MONTHS_FULL: [&str; 12] = [
            "January", "February", "March", "April", "May", "June", "July", "August", "September", "October",
            "November", "December",
        ];
        const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        const LEVEL_FRACTION: [f32; 5] = [0.0, 0.3, 0.55, 0.78, 1.0];
        /// Heatmap cell size and gap, in `u` units (cells were 30 before 0.3).
        const CELL: f32 = 40.;
        const GAP: f32 = 3.;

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

        // Exactly 7 cells (+ 6 gaps) wide, so the grid always wraps into weeks
        // under the weekday labels instead of filling the card's width.
        let grid_w = u(7. * CELL + 6. * GAP);
        let mut weekday_row = div().flex().flex_row().gap(u(GAP)).w(grid_w);
        for w in WEEKDAYS {
            weekday_row = weekday_row.child(
                div().w(u(CELL)).flex().items_center().justify_center().text_size(u(10.)).font_weight(gpui::FontWeight::BOLD).text_color(rgb(palette.text_muted)).child(w),
            );
        }

        let mut grid = div().flex().flex_row().flex_wrap().gap(u(GAP)).w(grid_w);
        for cell in cells {
            match cell {
                None => {
                    grid = grid.child(div().w(u(CELL)).h(u(CELL)));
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
                            .w(u(CELL))
                            .h(u(CELL))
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
            .child(div().id("heatmap-scroll").overflow_x_scroll().flex().flex_col().items_center().gap(u(GAP)).child(weekday_row).child(grid))
    }

    /// Inclusive `Task::date` window for the selected range tab ("This Week"
    /// is the last 7 days, ending today). `None` = open-ended.
    fn range_bounds(&self) -> (Option<NaiveDate>, Option<NaiveDate>) {
        let today = chrono::Local::now().date_naive();
        match self.range {
            RangeKind::Weekly => (Some(today - chrono::Duration::days(6)), Some(today)),
            RangeKind::Monthly => {
                let first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap();
                let last = NaiveDate::from_ymd_opt(today.year(), today.month(), days_in_month(today.year(), today.month())).unwrap();
                (Some(first), Some(last))
            }
            RangeKind::Yearly => (NaiveDate::from_ymd_opt(today.year(), 1, 1), NaiveDate::from_ymd_opt(today.year(), 12, 31)),
            RangeKind::AllTime => (None, None),
        }
    }

    /// Completed / pending / total cards plus a completed-vs-pending pie, for
    /// the tasks scheduled within the selected range.
    fn render_range_summary(&self, palette: &Palette) -> impl IntoElement {
        let (from, to) = self.range_bounds();
        let (done, pending) = status_counts_between(&self.analysis.all_tasks, from, to);
        let total = done + pending;
        let pct = |n: u32| if total == 0 { 0 } else { ((n as f32 / total as f32) * 100.0).round() as u32 };

        let cards = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(u(6.))
            .child(self.stat_tile(done.to_string(), "Completed", palette.success, palette))
            .child(self.stat_tile(pending.to_string(), "Pending", palette.danger, palette))
            .child(self.stat_tile(total.to_string(), "Total", palette.text, palette));

        let legend_item = |color: u32, text: String, palette: &Palette| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(u(6.))
                .text_size(u(12.))
                .text_color(rgb(palette.text))
                .child(div().size(u(10.)).rounded_full().bg(rgb(color)))
                .child(text)
        };
        let legend = if total == 0 {
            div().text_size(u(12.)).text_color(rgb(palette.text_muted)).child("No tasks scheduled in this period.")
        } else {
            div()
                .flex()
                .flex_col()
                .gap(u(5.))
                .child(legend_item(palette.success, format!("Completed: {done} ({}%)", pct(done)), palette))
                .child(legend_item(palette.danger, format!("Pending: {pending} ({}%)", pct(pending)), palette))
        };

        div()
            .flex()
            .flex_col()
            .gap(u(10.))
            .child(cards)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(u(16.))
                    .child(pie_chart(&[(done, palette.success), (pending, palette.danger)], palette.bg_sunken).size(u(120.)).flex_shrink_0())
                    .child(legend),
            )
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

        // Flush with the window edges and borderless, like the board's date
        // bar; the heatmap gets its own card below it.
        let hero_strip = div().px(u(8.)).py(u(8.)).bg(rgb(palette.bg_elevated)).child(hero_stats);
        let heatmap_card = div().bg(rgb(palette.bg_elevated)).flex().flex_col().p(u(10.)).child(self.render_heatmap(&palette, cx));

        let mut range_tabs = div().flex().flex_row().flex_wrap().gap(u(4.)).px(u(8.)).py(u(6.)).bg(rgb(palette.bg_elevated));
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

        let charts_grid = div()
            .flex()
            .flex_row()
            .flex_wrap()
            // Grows to fill the window when the page is shorter than it.
            .flex_grow()
            .gap(px(DIVIDER_PX))
            .child(
                self.panel(&palette, &format!("Tasks · {}", self.range.label()))
                    .flex_1()
                    .min_w(u(260.))
                    .child(div().mt(u(6.)).child(self.render_range_summary(&palette))),
            )
            .child(
                self.panel(&palette, "Priority breakdown (all tasks)")
                    .flex_1()
                    .min_w(u(220.))
                    .child(self.render_priority_breakdown(&palette)),
            );

        // Every section is a borderless, edge-to-edge panel; the 3px dividers
        // between them are this container's background showing through.
        div()
            .id("analysis-page")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(DIVIDER_PX))
            .bg(rgb(palette.divider))
            .child(hero_strip)
            .child(heatmap_card)
            .child(range_tabs)
            .child(charts_grid)
    }
}
