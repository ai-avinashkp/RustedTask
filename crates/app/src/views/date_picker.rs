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

/// What a calendar popover's month arrows, day/Today clicks and ✕ do. Plain
/// fn pointers (they're `Copy`) so each listener can capture its own.
#[derive(Clone, Copy)]
pub(super) struct CalendarHandlers {
    pub shift: fn(&mut TaskBoardView, i32, &mut Context<TaskBoardView>),
    pub pick: fn(&mut TaskBoardView, String, &mut Context<TaskBoardView>),
    pub close: fn(&mut TaskBoardView, &mut Context<TaskBoardView>),
}

/// "Sat, Nov 28, 2026" for a `YYYY-MM-DD` key (the key itself if malformed).
pub(super) fn date_label(key: &str) -> String {
    NaiveDate::parse_from_str(key, "%Y-%m-%d")
        .map(|d| {
            format!(
                "{}, {} {}, {}",
                WEEKDAYS[d.weekday().num_days_from_sunday() as usize],
                MONTHS_SHORT[d.month0() as usize],
                d.day(),
                d.year()
            )
        })
        .unwrap_or_else(|_| key.to_string())
}

/// (year, month) one `delta` months away from `view`.
pub(super) fn shift_month(view: (i32, u32), delta: i32) -> (i32, u32) {
    let total = view.0 * 12 + view.1 as i32 - 1 + delta;
    (total.div_euclid(12), (total.rem_euclid(12) + 1) as u32)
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

pub(super) fn today_key() -> String {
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
        let (y, m) = shift_month(self.date_picker_view, delta);
        self.date_picker_view = (y, m);
        self.ensure_month_dots_loaded(y, m);
        cx.notify();
    }

    /// Lazily fetches task-dot data for a month other than the one the board
    /// has already loaded live — mirrors the popover's own `createEffect`.
    pub(super) fn ensure_month_dots_loaded(&mut self, year: i32, month: u32) {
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

    fn select_date(&mut self, key: String, cx: &mut Context<Self>) {
        self.date_picker_open = false;
        let store = self.store.clone();
        store.update(cx, |s, cx| s.set_selected_date(key, cx));
        cx.notify();
    }

    fn close_date_picker(&mut self, cx: &mut Context<Self>) {
        self.date_picker_open = false;
        cx.notify();
    }

    /// The month-grid popover, shared by the date bar and the task dialog's
    /// date field; `handlers` say what browsing, picking and ✕ do for each.
    pub(super) fn calendar_popover(
        &self,
        id: &'static str,
        view: (i32, u32),
        selected: &str,
        handlers: CalendarHandlers,
        offset_y: f32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (year, month) = view;
        let selected = selected.to_string();
        let today = today_key();
        let CalendarHandlers { shift, pick, close } = handlers;

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .mb(u(6.))
            .child(self.icon_btn("‹", palette.text, palette).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| shift(this, -1, cx)),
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
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| shift(this, 1, cx)),
                    ))
                    // The only way (besides the trigger, a pick, or Escape)
                    // to dismiss the popover — outside clicks leave it open.
                    .child(self.icon_btn("✕", palette.text_muted, palette).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| close(this, cx)),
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

        let mut grid = div().flex().flex_col();
        let mut row = div().flex().flex_row();
        for (i, cell) in build_cells(year, month).into_iter().enumerate() {
            let is_today = cell.key == today;
            let is_selected = cell.key == selected;
            let has_dot = self.has_task_on(&cell.key, cx);
            let key_for_click = cell.key.clone();

            let mut day_el = div()
                .w_full()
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
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    pick(this, key_for_click.clone(), cx)
                }),
            );

            // Explicit 7-cell week rows: seven `relative(1/7)` slots in one
            // wrapping row round to just over 100%, so the 7th wrapped and
            // every week shifted a column.
            row = row.child(div().flex_1().min_w(px(0.)).child(day_el));
            if i % 7 == 6 {
                grid = grid.child(row);
                row = div().flex().flex_row();
            }
        }

        let footer = div().flex().justify_center().mt(u(6.)).child(
            self.neo_btn("Today", false, palette)
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, cx| pick(this, today_key(), cx))),
        );

        let panel = palette
            .neo_raised(div())
            .id(id)
            .w(u(230.))
            .max_w(gpui::relative(0.92))
            .max_h(u(280.))
            .overflow_y_scroll()
            .p(u(10.))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(header)
            .child(weekday_row)
            .child(grid)
            .child(footer);

        deferred(anchored().anchor(Corner::TopLeft).snap_to_window().offset(point(px(0.), px(offset_y))).child(panel))
    }

    pub(super) fn render_date_picker(
        &self,
        palette: &Palette,
        selected_date: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let label = date_label(selected_date);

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

        // The arrows' step (Day / Week / Month / Year) is chosen in the top
        // bar (`root.rs`); the tooltip names it.
        let step_noun = match cx.global::<AppSettings>().0.date_step {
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
            let handlers = CalendarHandlers {
                shift: |this, delta, cx| this.shift_picker_month(delta, cx),
                pick: |this, key, cx| this.select_date(key, cx),
                close: |this, cx| this.close_date_picker(cx),
            };
            self.calendar_popover("date-picker-panel", self.date_picker_view, selected_date, handlers, 30., palette, cx)
        });

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(u(4.))
            .child(day_arrow("‹", -1, palette, cx))
            .child(div().relative().child(trigger).children(popover))
            .child(day_arrow("›", 1, palette, cx))
    }
}
