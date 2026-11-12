//! `task_card` — stateless render fn (no entity needed; driven entirely by
//! the `Task` passed in), the GPUI equivalent of `TaskCard.tsx`.

use gpui::{div, prelude::*, rgb, rgba, Div};
use rustedtask_core::model::{Task, TaskStatus};

use crate::theme::{hex_to_rgb, u, Palette};

pub fn task_card(task: &Task, palette: &Palette, actions: impl IntoElement) -> Div {
    let is_done = task.status == TaskStatus::Done;

    let title = div()
        .flex_1()
        .min_w(u(0.))
        .text_size(u(13.5))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(rgb(palette.text))
        .when(is_done, |d| d.text_color(rgb(palette.text_muted)).line_through())
        .child(task.title.clone());

    let time_label = if task.end_time_pill.is_empty() {
        task.time_pill.clone()
    } else {
        format!("{} – {}", task.time_pill, task.end_time_pill)
    };
    let time_pill = div()
        .flex()
        .items_center()
        .gap(u(3.))
        .px(u(7.))
        .py(u(1.))
        .rounded_full()
        .bg(rgb(palette.pill_bg))
        .border_1()
        .border_color(rgba(palette.border_soft))
        .text_size(u(11.))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(rgb(palette.text_muted))
        .child(time_label);

    let card = palette.neo_raised_sm(div());
    card.w_full()
        .flex()
        .flex_col()
        .px(u(8.))
        .py(u(6.))
        .gap(u(4.))
        .border_l(u(4.))
        .border_color(rgb(hex_to_rgb(&task.color)))
        .when(is_done, |d| d.opacity(0.85))
        .child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .justify_between()
                .gap(u(6.))
                .child(title)
                .child(actions),
        )
        .child(div().flex().flex_row().items_center().gap(u(5.)).child(time_pill))
}
