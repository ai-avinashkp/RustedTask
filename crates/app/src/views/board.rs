//! `TaskBoardView` — GPUI equivalent of `TaskBoard.tsx` + `TaskColumn.tsx`
//! + `TaskDialog.tsx` + `ConfirmDialog.tsx`. CRUD dialogs (add/edit/delete),
//! the non-drag mark-done/reopen confirms, and drag-and-drop reordering
//! (within a column, and across columns feeding the same confirm dialogs).

use chrono::{Datelike, NaiveDate};
use gpui::{
    anchored, deferred, div, point, prelude::*, px, rgb, rgba, Context, Corner, CursorStyle, DragMoveEvent, Entity,
    MouseButton, MouseDownEvent, SharedString, Window,
};
use rustedtask_core::model::{Task, TaskStatus, TaskTemplate, PRESET_COLORS};

use crate::settings::AppSettings;
use crate::state::TasksStore;
use crate::text_field::TextField;
use crate::theme::{hex_to_rgb, u, Palette, DIVIDER_PX};
use crate::views::date_picker::{date_label, shift_month, CalendarHandlers};
use crate::views::task_card::task_card;

gpui::actions!(board, [CloseOverlay, SubmitOnEnter]);

const MINUTES: [&str; 4] = ["00", "15", "30", "45"];

/// Mirrors `TaskDialog.tsx`'s `parseTimePill`: best-effort parse, falling
/// back to 9:00 AM on anything malformed.
fn parse_time_pill(pill: &str) -> (u8, usize, bool) {
    let pill = pill.trim();
    let mut parts = pill.split_whitespace();
    let hm = parts.next().unwrap_or("");
    let meridiem = parts.next().unwrap_or("AM").to_uppercase();
    let mut hm_parts = hm.split(':');
    let hour: u8 = hm_parts.next().and_then(|s| s.parse().ok()).unwrap_or(9).clamp(1, 12);
    let minute_str = hm_parts.next().unwrap_or("00");
    let minute_idx = MINUTES.iter().position(|m| *m == minute_str).unwrap_or(0);
    (hour, minute_idx, meridiem == "PM")
}

#[derive(Clone)]
struct DragPayload {
    task_id: String,
    source_status: TaskStatus,
}

/// The small floating chip that follows the cursor while a card is dragged.
struct DragPreview {
    title: String,
    color: u32,
}

impl Render for DragPreview {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(u(200.))
            .px(u(10.))
            .py(u(8.))
            .rounded(u(crate::theme::RADIUS_SM))
            .bg(rgb(0xffffff))
            .border_l(u(5.))
            .border_color(rgb(self.color))
            .text_size(u(13.))
            .text_color(rgb(0x232839))
            .opacity(0.92)
            .child(self.title.clone())
    }
}

/// Which of the two time-of-day pickers a dropdown/field belongs to.
#[derive(Clone, Copy, PartialEq)]
enum TimeSlot {
    Start,
    End,
}

/// One hour later than `(hour, is_pm)`, wrapping 11->12 (with an AM/PM flip)
/// and 12->1 (no flip) like a real 12-hour clock. Used to seed a sensible
/// default end time when a new task dialog opens.
fn bump_hour(hour: u8, is_pm: bool) -> (u8, bool) {
    if hour == 11 {
        (12, !is_pm)
    } else if hour == 12 {
        (1, is_pm)
    } else {
        (hour + 1, is_pm)
    }
}

struct TaskDialogState {
    editing_id: Option<String>,
    title_field: Entity<TextField>,
    hour: u8,
    minute_idx: usize,
    is_pm: bool,
    end_hour: u8,
    end_minute_idx: usize,
    end_is_pm: bool,
    priority: u8,
    color: String,
    hour_open: bool,
    minute_open: bool,
    meridiem_open: bool,
    end_hour_open: bool,
    end_minute_open: bool,
    end_meridiem_open: bool,
    /// Editing a default task (`TaskTemplate`) rather than a day's task:
    /// `editing_id` then names a template, and the "Repeat daily" toggle shows.
    is_template: bool,
    daily: bool,
    /// Day the task goes on (`YYYY-MM-DD`); unused for default tasks.
    date: String,
    /// The date field's calendar popover, and the month it is showing.
    date_open: bool,
    date_view: (i32, u32),
}

impl TaskDialogState {
    fn hour(&self, slot: TimeSlot) -> u8 {
        match slot {
            TimeSlot::Start => self.hour,
            TimeSlot::End => self.end_hour,
        }
    }

    fn minute_idx(&self, slot: TimeSlot) -> usize {
        match slot {
            TimeSlot::Start => self.minute_idx,
            TimeSlot::End => self.end_minute_idx,
        }
    }

    fn is_pm(&self, slot: TimeSlot) -> bool {
        match slot {
            TimeSlot::Start => self.is_pm,
            TimeSlot::End => self.end_is_pm,
        }
    }

    fn dropdown_open(&self, slot: TimeSlot) -> (bool, bool, bool) {
        match slot {
            TimeSlot::Start => (self.hour_open, self.minute_open, self.meridiem_open),
            TimeSlot::End => (self.end_hour_open, self.end_minute_open, self.end_meridiem_open),
        }
    }

    /// Closes every time dropdown (both slots) — called before opening one,
    /// so at most one popover is ever showing at a time.
    fn close_all_time_dropdowns(&mut self) {
        self.date_open = false;
        self.hour_open = false;
        self.minute_open = false;
        self.meridiem_open = false;
        self.end_hour_open = false;
        self.end_minute_open = false;
        self.end_meridiem_open = false;
    }

    fn set_hour_open(&mut self, slot: TimeSlot, open: bool) {
        match slot {
            TimeSlot::Start => self.hour_open = open,
            TimeSlot::End => self.end_hour_open = open,
        }
    }

    fn set_minute_open(&mut self, slot: TimeSlot, open: bool) {
        match slot {
            TimeSlot::Start => self.minute_open = open,
            TimeSlot::End => self.end_minute_open = open,
        }
    }

    fn set_meridiem_open(&mut self, slot: TimeSlot, open: bool) {
        match slot {
            TimeSlot::Start => self.meridiem_open = open,
            TimeSlot::End => self.end_meridiem_open = open,
        }
    }

    fn set_hour(&mut self, slot: TimeSlot, hour: u8) {
        match slot {
            TimeSlot::Start => self.hour = hour,
            TimeSlot::End => self.end_hour = hour,
        }
    }

    fn set_minute_idx(&mut self, slot: TimeSlot, idx: usize) {
        match slot {
            TimeSlot::Start => self.minute_idx = idx,
            TimeSlot::End => self.end_minute_idx = idx,
        }
    }

    fn set_is_pm(&mut self, slot: TimeSlot, is_pm: bool) {
        match slot {
            TimeSlot::Start => self.is_pm = is_pm,
            TimeSlot::End => self.end_is_pm = is_pm,
        }
    }

    fn time_pill(&self, slot: TimeSlot) -> String {
        format!("{:02}:{} {}", self.hour(slot), MINUTES[self.minute_idx(slot)], if self.is_pm(slot) { "PM" } else { "AM" })
    }
}

pub struct TaskBoardView {
    pub(super) store: Entity<TasksStore>,
    dialog: Option<TaskDialogState>,
    confirm_delete: Option<Task>,
    /// (task_id, drop index within Done) awaiting the "mark done?" confirm.
    confirm_move: Option<(String, usize)>,
    /// (task_id, drop index within Pending) awaiting the "reopen?" confirm.
    confirm_reopen: Option<(String, usize)>,
    /// Column currently under a drag, and the index within it the card would
    /// land at if dropped now — updated continuously via `on_drag_move` on
    /// the column and each of its cards, read once at drop time.
    drag_over_status: Option<TaskStatus>,
    drag_hover_index: Option<usize>,
    // --- date picker (see `views::date_picker`) ---
    /// The "Default tasks" manager dialog.
    defaults_open: bool,
    pub(super) date_picker_open: bool,
    /// (year, month) currently displayed in the popover grid — independent of
    /// the selected date, since the user can browse without picking.
    pub(super) date_picker_view: (i32, u32),
    /// month-key -> set of date-keys with at least one task, lazily filled as
    /// the popover browses months other than the one the board has loaded.
    pub(super) month_dots_cache: std::collections::HashMap<String, std::collections::HashSet<String>>,
}

impl TaskBoardView {
    pub fn new(store: Entity<TasksStore>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<AppSettings>(|_, cx| cx.notify()).detach();
        let today = chrono::Local::now().date_naive();
        TaskBoardView {
            store,
            dialog: None,
            confirm_delete: None,
            confirm_move: None,
            confirm_reopen: None,
            drag_over_status: None,
            drag_hover_index: None,
            defaults_open: false,
            date_picker_open: false,
            date_picker_view: (today.year(), today.month()),
            month_dots_cache: std::collections::HashMap::new(),
        }
    }

    fn palette(&self, cx: &Context<Self>) -> Palette {
        Palette::for_theme(cx.global::<AppSettings>().0.theme)
    }

    // --- dialog lifecycle --------------------------------------------

    /// Shared by every way the task dialog opens: `editing_id` is None for a
    /// new item; `seed` is (title, start pill, end pill, priority, color, daily).
    fn open_dialog(
        &mut self,
        editing_id: Option<String>,
        is_template: bool,
        seed: Option<(&str, &str, &str, u8, &str, bool)>,
        date: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let palette = self.palette(cx);
        // New tasks default to the day the board is showing (today unless
        // you've navigated); edits keep the task's own day.
        let date = date.unwrap_or_else(|| self.store.read(cx).selected_date.clone());
        let date_view = NaiveDate::parse_from_str(&date, "%Y-%m-%d").map(|d| (d.year(), d.month())).unwrap_or(self.date_picker_view);
        let (title, start, end, priority, color, daily) =
            seed.unwrap_or(("", "09:00 AM", "", 5, PRESET_COLORS[0], false));
        let (hour, minute_idx, is_pm) = parse_time_pill(start);
        let (end_hour, end_minute_idx, end_is_pm) = if end.is_empty() {
            let (h, pm) = bump_hour(hour, is_pm);
            (h, minute_idx, pm)
        } else {
            parse_time_pill(end)
        };
        let title_field = cx.new(|cx| TextField::new(cx, "What needs to be done?", 140, palette));
        if !title.is_empty() {
            title_field.update(cx, |f, cx| f.set_text(title, cx));
        }
        cx.observe(&title_field, |_, _, cx| cx.notify()).detach();
        let focus_handle = title_field.read(cx).focus_handle.clone();
        self.dialog = Some(TaskDialogState {
            editing_id,
            title_field,
            hour,
            minute_idx,
            is_pm,
            end_hour,
            end_minute_idx,
            end_is_pm,
            priority,
            color: color.to_string(),
            hour_open: false,
            minute_open: false,
            meridiem_open: false,
            end_hour_open: false,
            end_minute_open: false,
            end_meridiem_open: false,
            is_template,
            daily,
            date,
            date_open: false,
            date_view,
        });
        // Opened from a mouse-down: without this the root view's focus
        // tracking runs afterwards in the same click and takes focus back, so
        // typing did nothing until the title field was clicked.
        window.prevent_default();
        window.focus(&focus_handle);
        cx.notify();
    }

    fn open_new_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_dialog(None, false, None, None, window, cx);
    }

    fn open_edit_task(&mut self, task: &Task, window: &mut Window, cx: &mut Context<Self>) {
        let seed = (task.title.as_str(), task.time_pill.as_str(), task.end_time_pill.as_str(), task.priority, task.color.as_str(), false);
        self.open_dialog(Some(task.id.clone()), false, Some(seed), Some(task.date.clone()), window, cx);
    }

    fn open_new_template(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_dialog(None, true, None, None, window, cx);
    }

    fn open_edit_template(&mut self, t: &TaskTemplate, window: &mut Window, cx: &mut Context<Self>) {
        let seed = (t.title.as_str(), t.time_pill.as_str(), t.end_time_pill.as_str(), t.priority, t.color.as_str(), t.daily);
        self.open_dialog(Some(t.id.clone()), true, Some(seed), None, window, cx);
    }

    // --- the dialog's date field --------------------------------------------

    fn toggle_dialog_calendar(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &mut self.dialog else { return };
        let open = !d.date_open;
        d.close_all_time_dropdowns();
        d.date_open = open;
        let (y, m) = d.date_view;
        self.ensure_month_dots_loaded(y, m);
        cx.notify();
    }

    fn shift_dialog_month(&mut self, delta: i32, cx: &mut Context<Self>) {
        let Some(d) = &mut self.dialog else { return };
        d.date_view = shift_month(d.date_view, delta);
        let (y, m) = d.date_view;
        self.ensure_month_dots_loaded(y, m);
        cx.notify();
    }

    fn pick_dialog_date(&mut self, key: String, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.dialog {
            d.date = key;
            d.date_open = false;
        }
        cx.notify();
    }

    fn close_dialog_calendar(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.dialog {
            d.date_open = false;
        }
        cx.notify();
    }

    fn close_dialog(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        cx.notify();
    }

    fn submit_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.take() else { return };
        let title = dialog.title_field.read(cx).text().trim().to_string();
        if title.is_empty() {
            self.dialog = Some(dialog);
            return;
        }
        let time_pill = dialog.time_pill(TimeSlot::Start);
        let end_time_pill = dialog.time_pill(TimeSlot::End);
        let store = self.store.clone();
        let (priority, color, daily, date) = (dialog.priority, dialog.color, dialog.daily, dialog.date);
        // The task may land in a month the date-bar calendar has cached dots for.
        self.month_dots_cache.clear();
        match (dialog.is_template, dialog.editing_id) {
            (false, Some(id)) => store.update(cx, |s, cx| s.update_task(&id, date, title, time_pill, end_time_pill, priority, color, cx)),
            (false, None) => store.update(cx, |s, cx| s.add_task(date, title, time_pill, end_time_pill, priority, color, cx)),
            (true, Some(id)) => store.update(cx, |s, cx| s.update_template(&id, title, time_pill, end_time_pill, color, daily, cx)),
            (true, None) => store.update(cx, |s, cx| s.add_template(title, time_pill, end_time_pill, priority, color, daily, cx)),
        }
        cx.notify();
    }

    // --- confirm dialogs ------------------------------------------------

    /// Non-drag path: the card's own ✓/✕ button. Always appends to the end
    /// of the target column, same as the original `quickToggleDone`.
    fn quick_toggle_done(&mut self, task: &Task, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        match task.status {
            TaskStatus::Pending => self.confirm_move = Some((task.id.clone(), store.done().len())),
            TaskStatus::Done => self.confirm_reopen = Some((task.id.clone(), store.pending().len())),
        }
        cx.notify();
    }

    fn confirm_mark_done(&mut self, cx: &mut Context<Self>) {
        if let Some((id, index)) = self.confirm_move.take() {
            let store = self.store.clone();
            store.update(cx, |s, cx| s.move_task(&id, TaskStatus::Done, index, cx));
        }
        cx.notify();
    }

    fn confirm_reopen_task(&mut self, cx: &mut Context<Self>) {
        if let Some((id, index)) = self.confirm_reopen.take() {
            let store = self.store.clone();
            store.update(cx, |s, cx| s.move_task(&id, TaskStatus::Pending, index, cx));
        }
        cx.notify();
    }

    fn confirm_delete_task(&mut self, cx: &mut Context<Self>) {
        if let Some(t) = self.confirm_delete.take() {
            let store = self.store.clone();
            store.update(cx, |s, cx| s.delete_task(&t.id, cx));
        }
        cx.notify();
    }

    fn cancel_confirms(&mut self, cx: &mut Context<Self>) {
        self.confirm_move = None;
        self.confirm_reopen = None;
        self.confirm_delete = None;
        cx.notify();
    }

    // --- keyboard polish ---------------------------------------------------

    /// Escape backs out one layer at a time: an open time-dropdown first, then
    /// the task dialog / whichever confirm is showing, then the date picker.
    fn handle_close_overlay(&mut self, _: &CloseOverlay, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.dialog {
            if d.date_open || d.hour_open || d.minute_open || d.meridiem_open || d.end_hour_open || d.end_minute_open || d.end_meridiem_open {
                d.close_all_time_dropdowns();
                cx.notify();
                return;
            }
        }
        if self.dialog.is_some() {
            self.close_dialog(cx);
        } else if self.confirm_move.is_some() || self.confirm_reopen.is_some() || self.confirm_delete.is_some() {
            self.cancel_confirms(cx);
        } else if self.defaults_open {
            self.defaults_open = false;
            cx.notify();
        } else if self.date_picker_open {
            self.date_picker_open = false;
            cx.notify();
        }
    }

    /// Enter in the title field submits the task dialog, same as the
    /// original's plain HTML `<form onSubmit>`.
    fn handle_submit_on_enter(&mut self, _: &SubmitOnEnter, _window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() {
            self.submit_dialog(cx);
        }
    }

    // --- drag and drop ----------------------------------------------------

    /// Drop handler shared by both columns. A same-column drop reorders
    /// immediately (mirrors `handleDropColumn`'s `from === targetStatus`
    /// branch); a cross-column drop goes through the same confirm dialogs the
    /// quick-toggle button uses, carrying the precise drop index along.
    fn handle_drop(&mut self, target_status: TaskStatus, payload: &DragPayload, cx: &mut Context<Self>) {
        let index = self.drag_hover_index.take().unwrap_or(usize::MAX);
        self.drag_over_status = None;

        if payload.source_status == target_status {
            let store = self.store.clone();
            store.update(cx, |s, cx| s.move_task(&payload.task_id, target_status, index, cx));
        } else if target_status == TaskStatus::Done {
            self.confirm_move = Some((payload.task_id.clone(), index));
        } else {
            self.confirm_reopen = Some((payload.task_id.clone(), index));
        }
        cx.notify();
    }

    // --- small UI helpers ------------------------------------------------

    pub(super) fn icon_btn(&self, glyph: &str, color: u32, palette: &Palette) -> gpui::Div {
        let accent = palette.accent;
        let btn = div()
            .flex()
            .items_center()
            .justify_center()
            .size(u(17.))
            .rounded(u(5.))
            .cursor_pointer()
            .border_1()
            .border_color(gpui::transparent_black())
            .text_size(u(11.))
            .text_color(rgb(color))
            .child(glyph.to_string());
        palette.hover_fill_outline(btn, palette.border_soft, accent)
    }

    pub(super) fn neo_btn(&self, label: &str, primary: bool, palette: &Palette) -> gpui::Div {
        let base = div()
            .px(u(12.))
            .py(u(6.))
            .rounded(u(8.))
            .cursor_pointer()
            .text_size(u(13.))
            .font_weight(gpui::FontWeight::BOLD)
            .child(label.to_string());
        if primary {
            // Accent-on-accent wouldn't show, so primary buttons outline in
            // the text color instead.
            let btn = base.bg(rgb(palette.accent)).text_color(rgb(0xffffff)).border_1().border_color(gpui::transparent_black());
            palette.hover_outline(btn, palette.text)
        } else {
            palette.hover_outline(palette.neo_raised_sm(base).text_color(rgb(palette.text)), palette.accent)
        }
    }

    fn checkbox(&self, checked: bool, palette: &Palette) -> gpui::Div {
        let mut b = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .size(u(16.))
            .rounded(u(4.))
            .border_1()
            .text_size(u(11.))
            .font_weight(gpui::FontWeight::EXTRA_BOLD)
            .text_color(rgb(0xffffff));
        b = if checked {
            b.bg(rgb(palette.accent)).border_color(rgb(palette.accent)).child("✓")
        } else {
            b.bg(rgb(palette.bg_sunken)).border_color(rgba(palette.border_contrast))
        };
        palette.hover_outline(b, palette.accent)
    }

    // --- default tasks dialog ----------------------------------------------

    fn render_defaults_dialog(&self, palette: &Palette, cx: &mut Context<Self>) -> gpui::Div {
        let templates = self.store.read(cx).templates.clone();

        let mut list = div().flex().flex_col().gap(u(5.));
        if templates.is_empty() {
            list = list.child(
                div()
                    .py(u(10.))
                    .text_size(u(12.5))
                    .text_color(rgb(palette.text_muted))
                    .child("No default tasks yet. Add the ones you do often; tick Daily to have them added to Today's task every day."),
            );
        }
        for t in templates {
            let time_label =
                if t.end_time_pill.is_empty() { t.time_pill.clone() } else { format!("{} – {}", t.time_pill, t.end_time_pill) };
            let (id_add, id_daily, id_del) = (t.id.clone(), t.id.clone(), t.id.clone());
            let daily = t.daily;
            let edit_t = t.clone();

            let daily_toggle = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(u(4.))
                .cursor_pointer()
                .text_size(u(11.5))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(if daily { palette.text } else { palette.text_muted }))
                .child(self.checkbox(daily, palette))
                .child("Daily")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        this.store.update(cx, |s, cx| s.set_template_daily(&id_daily, !daily, cx));
                    }),
                );

            let row = palette
                .neo_raised_sm(div())
                .flex()
                .flex_row()
                .items_center()
                .gap(u(8.))
                .px(u(8.))
                .py(u(6.))
                .border_l(u(4.))
                .border_color(rgb(hex_to_rgb(&t.color)))
                .child(
                    div()
                        .flex_1()
                        .min_w(u(0.))
                        .flex()
                        .flex_col()
                        .gap(u(2.))
                        .child(div().text_size(u(13.)).font_weight(gpui::FontWeight::BOLD).text_color(rgb(palette.text)).child(t.title.clone()))
                        .child(div().text_size(u(11.)).text_color(rgb(palette.text_muted)).child(time_label)),
                )
                .child(daily_toggle)
                .child(self.neo_btn("+ Add", false, palette).px(u(8.)).py(u(3.)).text_size(u(12.)).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        this.store.update(cx, |s, cx| s.add_template_to_selected_date(&id_add, cx));
                    }),
                ))
                .child(self.icon_btn("✎", palette.text_muted, palette).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, window, cx| this.open_edit_template(&edit_t, window, cx)),
                ))
                .child(self.icon_btn("🗑", palette.text_muted, palette).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        this.store.update(cx, |s, cx| s.delete_template(&id_del, cx));
                    }),
                ));
            list = list.child(row);
        }

        let dialog_box = palette
            .neo_raised(div())
            .w(u(460.))
            .max_w(gpui::relative(0.94))
            .p(u(12.))
            .flex()
            .flex_col()
            .gap(u(8.))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_size(u(16.)).font_weight(gpui::FontWeight::EXTRA_BOLD).text_color(rgb(palette.text)).child("Default tasks"))
                            .child(
                                div()
                                    .text_size(u(11.5))
                                    .text_color(rgb(palette.text_muted))
                                    .child("+ Add puts a copy on the selected day."),
                            ),
                    )
                    .child(self.icon_btn("✕", palette.text_muted, palette).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            this.defaults_open = false;
                            cx.notify();
                        }),
                    )),
            )
            .child(div().id("defaults-list").max_h(u(320.)).overflow_y_scroll().child(list))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .mt(u(2.))
                    .child(self.neo_btn("+ New default task", true, palette).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| this.open_new_template(window, cx)),
                    ))
                    .child(self.neo_btn("Close", false, palette).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            this.defaults_open = false;
                            cx.notify();
                        }),
                    )),
            );

        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .cursor(CursorStyle::Arrow)
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x0a0c1073))
            .child(dialog_box)
    }

    fn column(
        &self,
        id: &'static str,
        title: &str,
        status: TaskStatus,
        dot_color: u32,
        tasks: Vec<&Task>,
        empty_message: &str,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let count = tasks.len();
        let is_drag_over = self.drag_over_status == Some(status);
        let hover_index = if is_drag_over { self.drag_hover_index } else { None };

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(u(5.))
                    .text_size(u(12.5))
                    .font_weight(gpui::FontWeight::EXTRA_BOLD)
                    .text_color(rgb(palette.text))
                    .child(div().size(u(8.)).rounded_full().bg(rgb(dot_color)))
                    .child(title.to_string().to_uppercase()),
            )
            .child(
                div()
                    .px(u(6.))
                    .py(u(1.))
                    .rounded_full()
                    .bg(rgb(palette.bg))
                    .border_1()
                    .border_color(rgba(palette.border_soft))
                    .text_size(u(11.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(palette.text_muted))
                    .child(count.to_string()),
            );

        let insertion_line = || div().h(u(3.)).mx(u(4.)).rounded_full().bg(rgb(palette.accent));

        let body: gpui::Div = if tasks.is_empty() {
            div().m_auto().text_size(u(12.5)).text_color(rgb(palette.text_muted)).child(empty_message.to_string())
        } else {
            let task_count = tasks.len();
            let mut list = div().flex().flex_col().gap(u(4.));
            for (index, task) in tasks.into_iter().enumerate() {
                if hover_index == Some(index) {
                    list = list.child(insertion_line());
                }

                let edit_task = task.clone();
                let delete_task = task.clone();
                let toggle_task = task.clone();
                let is_done = task.status == TaskStatus::Done;
                let toggle_glyph = if is_done { "✕" } else { "✓" };
                let toggle_color = if is_done { palette.danger } else { palette.success };

                let actions = div()
                    .flex()
                    .flex_row()
                    .gap(u(2.))
                    .flex_shrink_0()
                    .child(self.icon_btn(toggle_glyph, toggle_color, palette).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.quick_toggle_done(&toggle_task, cx);
                        }),
                    ))
                    .child(self.icon_btn("✎", palette.text_muted, palette).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.open_edit_task(&edit_task, window, cx);
                        }),
                    ))
                    .child(self.icon_btn("🗑", palette.text_muted, palette).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.confirm_delete = Some(delete_task.clone());
                            cx.notify();
                        }),
                    ));

                let payload = DragPayload { task_id: task.id.clone(), source_status: task.status };
                let preview_color = hex_to_rgb(&task.color);
                let preview_title = task.title.clone();

                let card = task_card(task, palette, actions)
                    .id(SharedString::from(task.id.clone()))
                    .cursor(CursorStyle::OpenHand)
                    .on_drag(payload, move |_payload, _offset, _window, cx| {
                        cx.new(|_| DragPreview { title: preview_title.clone(), color: preview_color })
                    })
                    .on_drag_move(cx.listener(move |this, ev: &DragMoveEvent<DragPayload>, _, cx| {
                        if this.drag_over_status != Some(status) {
                            return;
                        }
                        let mid_y = ev.bounds.top() + ev.bounds.size.height / 2.0;
                        if ev.event.position.y < mid_y {
                            this.drag_hover_index = Some(this.drag_hover_index.map_or(index, |h| h.min(index)));
                            cx.notify();
                        }
                    }));

                list = list.child(card);
            }
            if hover_index == Some(task_count) {
                list = list.child(insertion_line());
            }
            list
        };

        // Borderless and flush: the 3px divider between the columns is the
        // parent's background showing through the gap. The transparent 2px
        // border only lights up (accent) while a card is dragged over it.
        div()
            .bg(rgb(palette.bg_elevated))
            .id(id)
            .flex_1()
            .min_w(u(0.))
            .min_h(u(0.))
            .flex()
            .flex_col()
            .p(u(7.))
            .gap(u(5.))
            .border_2()
            .border_color(if is_drag_over { rgb(palette.accent).into() } else { gpui::transparent_black() })
            .on_drag_move(cx.listener(move |this, ev: &DragMoveEvent<DragPayload>, _, cx| {
                if ev.bounds.contains(&ev.event.position) {
                    if this.drag_over_status != Some(status) {
                        this.drag_over_status = Some(status);
                        this.drag_hover_index = None;
                        cx.notify();
                    }
                } else if this.drag_over_status == Some(status) {
                    this.drag_over_status = None;
                    this.drag_hover_index = None;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(move |this, payload: &DragPayload, _, cx| {
                this.handle_drop(status, payload, cx);
            }))
            .child(header)
            .child(div().id((id, 1usize)).flex_1().min_h(u(0.)).overflow_y_scroll().child(body))
    }

    // --- task dialog -------------------------------------------------------

    fn stepper_trigger(&self, label: String, open: bool, palette: &Palette) -> gpui::Div {
        let trigger = div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .px(u(6.))
            .py(u(5.))
            .rounded(u(crate::theme::RADIUS_SM))
            .cursor_pointer()
            .bg(rgb(palette.bg_sunken))
            .border_1()
            .border_color(if open { rgb(palette.accent) } else { rgba(palette.border_contrast) })
            .text_size(u(13.))
            .text_color(rgb(palette.text))
            .child(label);
        palette.hover_outline(trigger, palette.accent)
    }

    fn popover_panel(&self, id: impl Into<SharedString>, palette: &Palette) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id.into())
            .flex()
            .flex_col()
            .gap(u(1.))
            .p(u(3.))
            .w(u(68.))
            .max_h(u(160.))
            .overflow_y_scroll()
            .rounded(u(8.))
            .bg(rgb(palette.bg_elevated))
            .border_1()
            .border_color(rgba(palette.border_contrast))
    }

    fn popover_option(&self, label: String, selected: bool, palette: &Palette) -> gpui::Div {
        let option = div()
            .px(u(6.))
            .py(u(3.))
            .rounded(u(5.))
            .cursor_pointer()
            .border_1()
            .border_color(gpui::transparent_black())
            .text_size(u(12.5))
            .text_color(if selected { rgb(0xffffff) } else { rgb(palette.text) })
            .when(selected, |d| d.bg(rgb(palette.accent)))
            .child(label);
        if selected {
            palette.hover_outline(option, palette.text)
        } else {
            palette.hover_fill_outline(option, palette.border_soft, palette.accent)
        }
    }

    /// Renders one hour/minute/AM-PM trio — used for both the start-time and
    /// end-time fields, distinguished only by `slot`.
    fn render_time_field(&self, dialog: &TaskDialogState, slot: TimeSlot, id_prefix: &'static str, palette: &Palette, cx: &mut Context<Self>) -> gpui::Div {
        let (hour_open, minute_open, meridiem_open) = dialog.dropdown_open(slot);

        // Hour dropdown (1-12).
        let hour = dialog.hour(slot);
        let hour_trigger = self.stepper_trigger(format!("{hour:02}"), hour_open, palette).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if let Some(d) = &mut this.dialog {
                    let was = d.dropdown_open(slot).0;
                    d.close_all_time_dropdowns();
                    d.set_hour_open(slot, !was);
                }
                cx.notify();
            }),
        );
        let hour_popover = hour_open.then(|| {
            let mut panel = self.popover_panel(format!("{id_prefix}-hour"), palette);
            for h in 1..=12u8 {
                panel = panel.child(self.popover_option(format!("{h:02}"), h == hour, palette).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if let Some(d) = &mut this.dialog {
                            d.set_hour(slot, h);
                            d.set_hour_open(slot, false);
                        }
                        cx.notify();
                    }),
                ));
            }
            deferred(anchored().anchor(Corner::TopLeft).snap_to_window().offset(point(px(0.), px(24.))).child(panel))
        });

        // Minute dropdown.
        let minute_idx = dialog.minute_idx(slot);
        let minute_trigger = self.stepper_trigger(MINUTES[minute_idx].to_string(), minute_open, palette).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if let Some(d) = &mut this.dialog {
                    let was = d.dropdown_open(slot).1;
                    d.close_all_time_dropdowns();
                    d.set_minute_open(slot, !was);
                }
                cx.notify();
            }),
        );
        let minute_popover = minute_open.then(|| {
            let mut panel = self.popover_panel(format!("{id_prefix}-minute"), palette);
            for (idx, m) in MINUTES.iter().enumerate() {
                panel = panel.child(self.popover_option(m.to_string(), idx == minute_idx, palette).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if let Some(d) = &mut this.dialog {
                            d.set_minute_idx(slot, idx);
                            d.set_minute_open(slot, false);
                        }
                        cx.notify();
                    }),
                ));
            }
            deferred(anchored().anchor(Corner::TopLeft).snap_to_window().offset(point(px(0.), px(24.))).child(panel))
        });

        // AM/PM dropdown.
        let is_pm = dialog.is_pm(slot);
        let meridiem_trigger = self.stepper_trigger(if is_pm { "PM" } else { "AM" }.to_string(), meridiem_open, palette).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if let Some(d) = &mut this.dialog {
                    let was = d.dropdown_open(slot).2;
                    d.close_all_time_dropdowns();
                    d.set_meridiem_open(slot, !was);
                }
                cx.notify();
            }),
        );
        let meridiem_popover = meridiem_open.then(|| {
            let mut panel = self.popover_panel(format!("{id_prefix}-meridiem"), palette);
            for (label, pm) in [("AM", false), ("PM", true)] {
                panel = panel.child(self.popover_option(label.to_string(), pm == is_pm, palette).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        if let Some(d) = &mut this.dialog {
                            d.set_is_pm(slot, pm);
                            d.set_meridiem_open(slot, false);
                        }
                        cx.notify();
                    }),
                ));
            }
            deferred(anchored().anchor(Corner::TopLeft).snap_to_window().offset(point(px(0.), px(24.))).child(panel))
        });

        div()
            .flex()
            .flex_row()
            .gap(u(6.))
            .child(div().flex_1().relative().child(hour_trigger).children(hour_popover))
            .child(div().flex_1().relative().child(minute_trigger).children(minute_popover))
            .child(div().flex_1().relative().child(meridiem_trigger).children(meridiem_popover))
    }

    fn render_color_field(&self, dialog: &TaskDialogState, palette: &Palette, cx: &mut Context<Self>) -> gpui::Div {
        let mut row = div().flex().flex_row().flex_wrap().gap(u(5.)).items_center();
        for c in PRESET_COLORS {
            let selected = dialog.color == c;
            let c_owned = c.to_string();
            let swatch = div()
                .size(u(20.))
                .rounded_full()
                .cursor_pointer()
                .bg(rgb(hex_to_rgb(c)))
                .border_2()
                .border_color(if selected { rgb(palette.accent) } else { rgba(palette.border_contrast) });
            row = row.child(
                palette
                    .hover_outline(swatch, palette.accent)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            if let Some(d) = &mut this.dialog {
                                d.color = c_owned.clone();
                            }
                            cx.notify();
                        }),
                    ),
            );
        }
        row
    }

    fn render_task_dialog(&mut self, palette: &Palette, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let dialog = self.dialog.as_ref()?;
        let is_edit = dialog.editing_id.is_some();
        let is_template = dialog.is_template;
        let title_field = dialog.title_field.clone();
        let heading = match (is_template, is_edit) {
            (false, false) => "New task",
            (false, true) => "Edit task",
            (true, false) => "New default task",
            (true, true) => "Edit default task",
        };
        let submit_label = match (is_template, is_edit) {
            (false, false) => "Add task",
            (true, false) => "Add default",
            (_, true) => "Save changes",
        };
        // Which day the task goes on: a trigger showing the date, opening the
        // same calendar the date bar uses. Default tasks have no date.
        let date_field = (!is_template).then(|| {
            let trigger = self
                .stepper_trigger(date_label(&dialog.date), dialog.date_open, palette)
                .justify_start()
                .px(u(10.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.toggle_dialog_calendar(cx);
                    }),
                );
            let popover = dialog.date_open.then(|| {
                let handlers = CalendarHandlers {
                    shift: |this, delta, cx| this.shift_dialog_month(delta, cx),
                    pick: |this, key, cx| this.pick_dialog_date(key, cx),
                    close: |this, cx| this.close_dialog_calendar(cx),
                };
                self.calendar_popover("dialog-date-panel", dialog.date_view, &dialog.date, handlers, 32., palette, cx)
            });
            div()
                .flex()
                .flex_col()
                .child(div().text_size(u(11.5)).font_weight(gpui::FontWeight::BOLD).text_color(rgb(palette.text_muted)).mb(u(3.)).child("DATE"))
                .child(div().relative().flex().child(trigger).children(popover))
        });
        let daily_row = is_template.then(|| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(u(8.))
                .cursor_pointer()
                .child(self.checkbox(dialog.daily, palette))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(div().text_size(u(13.)).font_weight(gpui::FontWeight::BOLD).text_color(rgb(palette.text)).child("Repeat daily"))
                        .child(
                            div()
                                .text_size(u(11.5))
                                .text_color(rgb(palette.text_muted))
                                .child("Added to Today's task automatically every day."),
                        ),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        if let Some(d) = &mut this.dialog {
                            d.daily = !d.daily;
                        }
                        cx.notify();
                    }),
                )
        });

        let field_label = |text: &str, palette: &Palette| {
            div()
                .text_size(u(11.5))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(palette.text_muted))
                .mb(u(3.))
                .child(text.to_uppercase())
        };

        let box_el = palette.neo_raised(div());
        let dialog_box = box_el
            .w(u(380.)).max_w(gpui::relative(0.92))
            .p(u(12.))
            .flex()
            .flex_col()
            .gap(u(7.))
            // Swallow clicks so they never reach the backdrop. Time dropdowns
            // deliberately stay open on outside clicks — they close only via
            // their own trigger, picking an option, or Escape.
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(u(16.))
                            .font_weight(gpui::FontWeight::EXTRA_BOLD)
                            .text_color(rgb(palette.text))
                            .child(heading),
                    )
                    .child(self.icon_btn("✕", palette.text_muted, palette).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_dialog(cx)),
                    )),
            )
            .child(div().flex().flex_col().child(field_label("Title", palette)).child(title_field))
            .children(date_field)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(field_label("Start time", palette))
                    .child(self.render_time_field(dialog, TimeSlot::Start, "start-time", palette, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(field_label("End time", palette))
                    .child(self.render_time_field(dialog, TimeSlot::End, "end-time", palette, cx)),
            )
            .child(div().flex().flex_col().child(field_label("Card color", palette)).child(self.render_color_field(dialog, palette, cx)))
            .children(daily_row)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap(u(8.))
                    .mt(u(4.))
                    .child(self.neo_btn("Cancel", false, palette).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_dialog(cx)),
                    ))
                    .child(
                        self.neo_btn(submit_label, true, palette).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _: &MouseDownEvent, _, cx| this.submit_dialog(cx)),
                        ),
                    ),
            );

        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .cursor(CursorStyle::Arrow)
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(0x0a0c1073))
                .child(dialog_box),
        )
    }

    // --- confirm dialog -----------------------------------------------

    fn render_confirm_dialog(
        &mut self,
        title: &str,
        message: String,
        confirm_label: &str,
        tone_color: u32,
        palette: &Palette,
        on_confirm: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        on_cancel: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let box_el = palette.neo_raised(div());
        let dialog_box = box_el
            .w(u(340.)).max_w(gpui::relative(0.92))
            .p(u(12.))
            .flex()
            .flex_col()
            .gap(u(4.))
            .items_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.stop_propagation()))
            .child(
                div()
                    .text_size(u(16.))
                    .font_weight(gpui::FontWeight::EXTRA_BOLD)
                    .text_color(rgb(palette.text))
                    .child(title.to_string()),
            )
            .child(div().text_size(u(13.5)).text_color(rgb(palette.text_muted)).child(message))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_center()
                    .gap(u(6.))
                    .mt(u(10.))
                    .child({
                        let on_cancel = std::rc::Rc::new(on_cancel);
                        self.neo_btn("Cancel", false, palette).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, _, cx| on_cancel(this, cx)),
                        )
                    })
                    .child({
                        let on_confirm = std::rc::Rc::new(on_confirm);
                        let mut btn = self.neo_btn(confirm_label, true, palette);
                        btn = btn.bg(rgb(tone_color));
                        btn.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, _, cx| on_confirm(this, cx)),
                        )
                    }),
            );

        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .cursor(CursorStyle::Arrow)
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x0a0c1073))
            .child(dialog_box)
    }
}

impl Render for TaskBoardView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.palette(cx);
        let (pending, done, selected_date) = {
            let store = self.store.read(cx);
            (store.pending().into_iter().cloned().collect::<Vec<_>>(), store.done().into_iter().cloned().collect::<Vec<_>>(), store.selected_date.clone())
        };
        let pending_refs: Vec<&Task> = pending.iter().collect();
        let done_refs: Vec<&Task> = done.iter().collect();

        // Flush with the window edges and borderless: it reads as a strip
        // under the top bar rather than a floating card.
        let toolbar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(u(6.))
            .px(u(8.))
            .py(u(6.))
            .bg(rgb(palette.bg_elevated))
            .child(self.render_date_picker(&palette, &selected_date, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(u(6.))
                    .child(self.neo_btn("☰ Default tasks", false, &palette).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, cx| {
                            this.defaults_open = true;
                            cx.notify();
                        }),
                    ))
                    .child(self.neo_btn("+ New task", true, &palette).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, window, cx| this.open_new_task(window, cx)),
                    )),
            );

        let mut root = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .gap(px(DIVIDER_PX))
            .bg(rgb(palette.divider))
            .on_action(cx.listener(Self::handle_close_overlay))
            .on_action(cx.listener(Self::handle_submit_on_enter))
            .child(toolbar)
            .child(
                div()
                    .flex_1()
                    .min_h(u(0.))
                    .flex()
                    .flex_row()
                    .gap(px(DIVIDER_PX))
                    .child(self.column("pending-col", "Today's task", TaskStatus::Pending, palette.accent, pending_refs, "No pending tasks. Add one to get started.", &palette, cx))
                    .child(self.column("done-col", "Done", TaskStatus::Done, palette.success, done_refs, "Nothing done yet this month.", &palette, cx)),
            );

        // The defaults manager stays underneath while its own "new / edit
        // default task" dialog is open on top of it.
        if self.defaults_open {
            root = root.child(self.render_defaults_dialog(&palette, cx));
        }
        if let Some(dialog_overlay) = self.render_task_dialog(&palette, cx) {
            root = root.child(dialog_overlay);
        } else if self.confirm_move.is_some() {
            root = root.child(self.render_confirm_dialog(
                "Mark task as done?",
                "This will move the task to the Done column and record today as the completion date.".to_string(),
                "Mark done",
                palette.success,
                &palette,
                |this, cx| this.confirm_mark_done(cx),
                |this, cx| this.cancel_confirms(cx),
                cx,
            ));
        } else if self.confirm_reopen.is_some() {
            root = root.child(self.render_confirm_dialog(
                "Reopen task?",
                "This will move the task back to Today's task.".to_string(),
                "Reopen",
                palette.accent,
                &palette,
                |this, cx| this.confirm_reopen_task(cx),
                |this, cx| this.cancel_confirms(cx),
                cx,
            ));
        } else if let Some(task) = self.confirm_delete.clone() {
            let message = format!("\"{}\" will be permanently removed.", task.title);
            root = root.child(self.render_confirm_dialog(
                "Delete task?",
                message,
                "Delete",
                palette.danger,
                &palette,
                |this, cx| this.confirm_delete_task(cx),
                |this, cx| this.cancel_confirms(cx),
                cx,
            ));
        }

        root
    }
}
