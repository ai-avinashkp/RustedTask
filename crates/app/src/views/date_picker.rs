//! Calendar popover — GPUI port of `DatePicker.tsx`. Lives as a second
//! `impl TaskBoardView` block (state fields are declared on the struct in
//! `board.rs`) purely to keep that already-large file from growing further.

use std::collections::HashSet;

use chrono::{Datelike, Months, NaiveDate};
use gpui::{anchored, deferred, div, point, prelude::*, px, rgb, rgba, Context, Corner, MouseButton, MouseDownEvent};
use rustedtask_core::model::DateStep;

use crate::settings::AppSettings;
use crate::theme::{u, Palette};
use crate::views::board::TaskBoardView;

const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS_SHORT: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MONTHS_FULL: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];

/// Hover hint on the ‹ / › arrows naming the current step ("Next week").
struct StepTooltip {
    text: String,
    bg: u32,
    fg: u32,
    border: u32,
}

impl Render for StepTooltip {
    fn render(&mut self, _window: &mut gpui::Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(u(8.))
            .py(u(4.))
            .rounded(u(6.))
            .bg(rgb(self.bg))
            .border_1()
            .border_color(rgba(self.border))
            .text_size(u(11.))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(rgb(self.fg))
            .child(self.text.clone())
    }
}

struct DayCell {
    label: u32,
    key: String,
    muted: bool,
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let first_next = NaiveDate::from_ymd_opt(ny, nm, 1).unwrap();
    let first_this = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
    (first_next - first_this).num_days() as u32
}

fn today_key() -> String {
    chrono::Local::now().date_naive().format("%Y-%m-%d").to_string()
}

/// Leading days from the previous month, the month itself, then trailing
/// days from the next month padded out to a multiple of 7 — same shape as
/// the original `cells()` memo.
fn build_cells(year: i32, month: u32) -> Vec<DayCell> {
    let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
    let start_offset = first.weekday().num_days_from_sunday();
    let days = days_in_month(year, month);
    let (py, pm) = if month == 1 { (year - 1, 12) } else { (year, month - 1) };
    let prev_days = days_in_month(py, pm);

    let mut out = Vec::new();
    for i in (0..start_offset).rev() {
        let day = prev_days - i;
        let d = NaiveDate::from_ymd_opt(py, pm, day).unwrap();
        out.push(DayCell { label: day, key: d.format("%Y-%m-%d").to_string(), muted: true });
    }
    for day in 1..=days {
        let d = NaiveDate::from_ymd_opt(year, month, day).unwrap();
        out.push(DayCell { label: day, key: d.format("%Y-%m-%d").to_string(), muted: false });
    }
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let mut next_day = 1u32;
    while out.len() % 7 != 0 {
        let d = NaiveDate::from_ymd_opt(ny, nm, next_day).unwrap();
        out.push(DayCell { label: next_day, key: d.format("%Y-%m-%d").to_string(), muted: true });
        next_day += 1;
    }
    out
}

impl TaskBoardView {
    fn toggle_date_picker(&mut self, cx: &mut Context<Self>) {
        if self.date_picker_open {
            self.date_picker_open = false;
        } else {
            let selected = self.store.read(cx).selected_date.clone();
            if let Ok(d) = NaiveDate::parse_from_str(&selected, "%Y-%m-%d") {
                self.date_picker_view = (d.year(), d.month());
            }
            let (y, m) = self.date_picker_view;
            self.ensure_month_dots_loaded(y, m);
            self.date_picker_open = true;
        }
        cx.notify();
    }

    fn shift_picker_month(&mut self, delta: i32, cx: &mut Context<Self>) {
        let (year, month) = self.date_picker_view;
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
        self.date_picker_view = (y, (mi + 1) as u32);
        self.ensure_month_dots_loaded(y, (mi + 1) as u32);
        cx.notify();
    }

    /// Lazily fetches task-dot data for a month other than the one the board
    /// has already loaded live — mirrors the popover's own `createEffect`.
    fn ensure_month_dots_loaded(&mut self, year: i32, month: u32) {
        let key = rustedtask_core::storage::month_key(year, month);
        if self.month_dots_cache.contains_key(&key) {
            return;
        }
        if let Ok(data) = rustedtask_core::storage::load_month(year, month) {
            let set: HashSet<String> = data.tasks.into_iter().map(|t| t.date).collect();
            self.month_dots_cache.insert(key, set);
        }
    }

    fn has_task_on(&self, date_key: &str, cx: &Context<Self>) -> bool {
        let store = self.store.read(cx);
        let cell_month = &date_key[0..7];
        if cell_month == store.loaded_month_key {
            store.tasks.iter().any(|t| t.date == date_key)
        } else {
            self.month_dots_cache.get(cell_month).is_some_and(|s| s.contains(date_key))
        }
    }

    /// The ‹ / › arrows beside the trigger: step the selected date one unit
    /// (`direction` is -1 or 1) of the chosen `DateStep`. Month/year steps
    /// clamp to the last day of a shorter month (Jan 31 → Feb 28). If the
    /// popover is open its grid follows the new date's month.
    fn shift_selected_date(&mut self, direction: i32, cx: &mut Context<Self>) {
        let selected = self.store.read(cx).selected_date.clone();
        let Ok(d) = NaiveDate::parse_from_str(&selected, "%Y-%m-%d") else { return };
        let step = cx.global::<AppSettings>().0.date_step;
        let next = match step {
            DateStep::Day => d.checked_add_signed(chrono::Duration::days(direction as i64)),
            DateStep::Week => d.checked_add_signed(chrono::Duration::days(7 * direction as i64)),
            DateStep::Month | DateStep::Year => {
                let months = Months::new(if step == DateStep::Month { 1 } else { 12 });
                if direction < 0 { d.checked_sub_months(months) } else { d.checked_add_months(months) }
            }
        };
        let Some(next) = next else { return };
        if self.date_picker_open {
            self.date_picker_view = (next.year(), next.month());
            self.ensure_month_dots_loaded(next.year(), next.month());
        }
        let store = self.store.clone();
        store.update(cx, |s, cx| s.set_selected_date(next.format("%Y-%m-%d").to_string(), cx));
        cx.notify();
    }

    fn set_date_step(&mut self, step: DateStep, cx: &mut Context<Self>) {
        cx.update_global::<AppSettings, _>(|s, _| s.0.date_step = step);
        let _ = rustedtask_core::storage::save_settings(&cx.global::<AppSettings>().0);
        cx.notify();
    }

    fn select_date(&mut self, key: String, cx: &mut Context<Self>) {
        self.date_picker_open = false;
        let store = self.store.clone();
        store.update(cx, |s, cx| s.set_selected_date(key, cx));
        cx.notify();
    }

    pub(super) fn render_date_picker(
        &self,
        palette: &Palette,
        selected_date: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let label = NaiveDate::parse_from_str(selected_date, "%Y-%m-%d")
            .map(|d| {
                format!(
                    "{}, {} {}, {}",
                    WEEKDAYS[d.weekday().num_days_from_sunday() as usize],
                    MONTHS_SHORT[d.month0() as usize],
                    d.day(),
                    d.year()
                )
            })
            .unwrap_or_else(|_| selected_date.to_string());

        let raised_btn = |palette: &Palette| {
            palette.hover_outline(
                palette
                    .neo_raised_sm(div())
                    .py(u(6.))
                    .cursor_pointer()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_size(u(13.))
                    .text_color(rgb(palette.text)),
                palette.accent,
            )
        };

        let current_step = cx.global::<AppSettings>().0.date_step;
        let step_noun = match current_step {
            DateStep::Day => "day",
            DateStep::Week => "week",
            DateStep::Month => "month",
            DateStep::Year => "year",
        };

        let day_arrow = |glyph: &'static str, direction: i32, palette: &Palette, cx: &mut Context<Self>| {
            raised_btn(palette)
                .id(if direction < 0 { "date-prev" } else { "date-next" })
                .px(u(9.))
                .child(glyph)
                .tooltip({
                    let text = format!("{} {step_noun}", if direction < 0 { "Previous" } else { "Next" });
                    let (bg, fg, border) = (palette.bg_elevated, palette.text, palette.border_contrast);
                    move |_, cx| cx.new(|_| StepTooltip { text: text.clone(), bg, fg, border }).into()
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.shift_selected_date(direction, cx);
                    }),
                )
        };

        // Segmented Day / Week / Month / Year control choosing what the
        // arrows step by. Persisted in settings.json.
        let mut step_picker = div()
            .flex()
            .flex_row()
            .items_center()
            .p(u(2.))
            .gap(u(2.))
            .rounded(u(8.))
            .bg(rgb(palette.bg_sunken))
            .border_1()
            .border_color(rgba(palette.border_soft));
        for (label, step) in [("Day", DateStep::Day), ("Week", DateStep::Week), ("Month", DateStep::Month), ("Year", DateStep::Year)] {
            let selected = step == current_step;
            let seg = div()
                .px(u(7.))
                .py(u(3.))
                .rounded(u(6.))
                .cursor_pointer()
                .border_1()
                .border_color(gpui::transparent_black())
                .text_size(u(11.5))
                .font_weight(gpui::FontWeight::BOLD)
                .when(selected, |d| d.bg(rgb(palette.accent)).text_color(rgb(0xffffff)))
                .when(!selected, |d| d.text_color(rgb(palette.text_muted)))
                .child(label);
            step_picker = step_picker.child(
                palette
                    .hover_outline(seg, if selected { palette.text } else { palette.accent })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.set_date_step(step, cx);
                        }),
                    ),
            );
        }

        let trigger = raised_btn(palette)
            .px(u(10.))
            .border_color(if self.date_picker_open { rgb(palette.accent) } else { rgba(palette.border_contrast) })
            .child(label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.toggle_date_picker(cx);
                    cx.stop_propagation();
                }),
            );

        let popover = self.date_picker_open.then(|| {
            let (year, month) = self.date_picker_view;
            let selected = selected_date.to_string();
            let today = today_key();

            let header = div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .mb(u(6.))
                .child(self.icon_btn("‹", palette.text, palette).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| this.shift_picker_month(-1, cx)),
                ))
                .child(
                    div()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_size(u(12.5))
                        .text_color(rgb(palette.text))
                        .child(format!("{} {}", MONTHS_FULL[(month - 1) as usize], year)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(u(4.))
                        .child(self.icon_btn("›", palette.text, palette).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _: &MouseDownEvent, _, cx| this.shift_picker_month(1, cx)),
                        ))
                        // The only way (besides the trigger, a pick, or Escape)
                        // to dismiss the popover — outside clicks leave it open.
                        .child(self.icon_btn("✕", palette.text_muted, palette).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                                this.date_picker_open = false;
                                cx.notify();
                            }),
                        )),
                );

            let mut weekday_row = div().flex().flex_row();
            for w in WEEKDAYS {
                weekday_row = weekday_row.child(
                    div()
                        .w(gpui::relative(1. / 7.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(u(10.))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(palette.text_muted))
                        .child(w),
                );
            }

            let mut grid = div().flex().flex_row().flex_wrap();
            for cell in build_cells(year, month) {
                let is_today = cell.key == today;
                let is_selected = cell.key == selected;
                let has_dot = self.has_task_on(&cell.key, cx);
                let key_for_click = cell.key.clone();

                let mut day_el = div()
                    .w(gpui::relative(1. / 7.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(u(2.))
                    .py(u(4.))
                    .cursor_pointer()
                    .rounded(u(6.))
                    .text_size(u(11.5))
                    .when(cell.muted, |d| d.opacity(0.4))
                    .border_1()
                    .border_color(if is_today && !is_selected { rgb(palette.accent).into() } else { gpui::transparent_black() })
                    .text_color(if is_selected { rgb(0xffffff) } else { rgb(palette.text) });
                if is_selected {
                    day_el = palette.hover_outline(day_el.bg(rgb(palette.accent)), palette.text);
                } else {
                    day_el = palette.hover_fill_outline(day_el, palette.border_soft, palette.accent);
                }
                day_el = day_el.child(cell.label.to_string()).when(has_dot, |d| {
                    d.child(div().size(u(4.)).rounded_full().bg(if is_selected { rgb(0xffffff) } else { rgb(palette.accent) }))
                });
                day_el = day_el.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| this.select_date(key_for_click.clone(), cx)),
                );

                grid = grid.child(day_el);
            }

            let footer = div().flex().justify_center().mt(u(6.)).child(
                self.neo_btn("Today", false, palette)
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| this.select_date(today_key(), cx))),
            );

            let panel = palette
                .neo_raised(div())
                .id("date-picker-panel")
                .w(u(230.)).max_w(gpui::relative(0.92))
                .max_h(u(280.))
                .overflow_y_scroll()
                .p(u(10.))
                .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.stop_propagation()))
                .child(header)
                .child(weekday_row)
                .child(grid)
                .child(footer);

            deferred(anchored().anchor(Corner::TopLeft).snap_to_window().offset(point(px(0.), px(30.))).child(panel))
        });

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(u(4.))
            .child(day_arrow("‹", -1, palette, cx))
            .child(div().relative().child(trigger).children(popover))
            .child(day_arrow("›", 1, palette, cx))
            .child(step_picker)
    }
}
