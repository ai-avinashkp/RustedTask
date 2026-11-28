//! `RootView` — window root. Owns the workspace-level concerns from
//! `App.tsx` + `TopNav.tsx`: zoom (Ctrl +/-/0), theme toggle, and window-state
//! persistence. Hosts the task board (later: an Analysis page alongside it).

use gpui::{
    actions, div, prelude::*, px, rgb, rgba, Context, CursorStyle, Entity, FocusHandle, Focusable, MouseButton,
    MouseDownEvent, Window, WindowBounds,
};
use rustedtask_core::{
    model::{DateStep, Theme},
    storage,
};

use crate::settings::{clamp_zoom, AppSettings, BASE_REM_PX, ZOOM_STEP};
use crate::state::TasksStore;
use crate::theme::{u, Palette, DIVIDER_PX};
use crate::views::analysis::AnalysisPageView;
use crate::views::board::TaskBoardView;

actions!(workspace, [ZoomIn, ZoomOut, ZoomReset, ToggleTheme]);

struct PurgeTooltip;

impl Render for PurgeTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(u(8.))
            .py(u(5.))
            .rounded(u(6.))
            .bg(rgb(0x232323))
            .text_size(u(11.))
            .text_color(rgb(0xececec))
            .child("Delete all tasks…")
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Tasks,
    Analysis,
}

pub struct RootView {
    page: Page,
    board: Entity<TaskBoardView>,
    /// Recreated fresh each time the user switches to this page, so it always
    /// reflects the latest task data — mirrors the original Solid app
    /// re-mounting `<AnalysisPage>` (and re-running its `onMount` fetch) every
    /// time the tab switches, rather than a persistent cached component.
    analysis: Option<Entity<AnalysisPageView>>,
    focus_handle: FocusHandle,
    /// Kept in sync via `observe_window_bounds` so it reflects the latest
    /// size/position even after the window itself has closed (by which point
    /// the window's own state is gone, but this entity survives to persist).
    pub window_bounds: WindowBounds,
    confirm_purge: bool,
}

impl RootView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let tasks_store = cx.new(|cx| TasksStore::load_today(cx));
        let board = cx.new(|cx| TaskBoardView::new(tasks_store, cx));

        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle);

        let window_bounds = window.window_bounds();
        cx.observe_window_bounds(window, |this, window, _cx| {
            this.window_bounds = window.window_bounds();
        })
        .detach();

        cx.observe_global::<AppSettings>(|_, cx| cx.notify()).detach();

        let this = RootView { page: Page::Tasks, board, analysis: None, focus_handle, window_bounds, confirm_purge: false };
        this.apply_rem_size(window, cx);
        this
    }

    fn request_purge(&mut self, cx: &mut Context<Self>) {
        self.confirm_purge = true;
        cx.notify();
    }

    fn cancel_purge(&mut self, cx: &mut Context<Self>) {
        self.confirm_purge = false;
        cx.notify();
    }

    /// Deletes every task file on disk, then rebuilds the board (and drops
    /// any cached Analysis page) so the UI reflects the now-empty storage
    /// immediately, with no restart needed.
    fn confirm_purge_data(&mut self, cx: &mut Context<Self>) {
        self.confirm_purge = false;
        let _ = storage::purge_all_tasks();
        let tasks_store = cx.new(|cx| TasksStore::load_today(cx));
        self.board = cx.new(|cx| TaskBoardView::new(tasks_store, cx));
        self.analysis = None;
        cx.notify();
    }

    fn go_to_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if page == Page::Analysis {
            self.analysis = Some(cx.new(|cx| AnalysisPageView::new(cx)));
        }
        self.page = page;
        cx.notify();
    }

    fn apply_rem_size(&self, window: &mut Window, cx: &mut Context<Self>) {
        let zoom = cx.global::<AppSettings>().0.zoom;
        window.set_rem_size(px(BASE_REM_PX * zoom as f32));
    }

    fn persist(&self, cx: &mut Context<Self>) {
        let settings = cx.global::<AppSettings>().0;
        let _ = storage::save_settings(&settings);
    }

    fn bump_zoom(&mut self, delta: f64, window: &mut Window, cx: &mut Context<Self>) {
        cx.update_global::<AppSettings, _>(|s, _| s.0.zoom = clamp_zoom(s.0.zoom + delta));
        self.apply_rem_size(window, cx);
        self.persist(cx);
        cx.notify();
    }

    fn zoom_in(&mut self, _: &ZoomIn, window: &mut Window, cx: &mut Context<Self>) {
        self.bump_zoom(ZOOM_STEP, window, cx);
    }

    fn zoom_out(&mut self, _: &ZoomOut, window: &mut Window, cx: &mut Context<Self>) {
        self.bump_zoom(-ZOOM_STEP, window, cx);
    }

    fn zoom_reset(&mut self, _: &ZoomReset, window: &mut Window, cx: &mut Context<Self>) {
        cx.update_global::<AppSettings, _>(|s, _| s.0.zoom = 1.0);
        self.apply_rem_size(window, cx);
        self.persist(cx);
        cx.notify();
    }

    fn set_date_step(&mut self, step: DateStep, cx: &mut Context<Self>) {
        cx.update_global::<AppSettings, _>(|s, _| s.0.date_step = step);
        self.persist(cx);
        cx.notify();
    }

    fn toggle_theme(&mut self, _: &ToggleTheme, _window: &mut Window, cx: &mut Context<Self>) {
        cx.update_global::<AppSettings, _>(|s, _| {
            s.0.theme = match s.0.theme {
                Theme::Light => Theme::Dark,
                Theme::Dark => Theme::Light,
            };
        });
        self.persist(cx);
        cx.notify();
    }

    fn zoom_btn(&self, label: &str, palette: &Palette) -> gpui::Div {
        let btn = div()
            .flex()
            .items_center()
            .justify_center()
            .size(u(22.))
            .rounded(u(6.))
            .cursor_pointer()
            .border_1()
            .border_color(gpui::transparent_black())
            .text_size(u(13.))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(rgb(palette.text))
            .child(label.to_string());
        palette.hover_fill_outline(btn, palette.border_soft, palette.accent)
    }

    fn top_bar(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let zoom_pct = (cx.global::<AppSettings>().0.zoom * 100.0).round() as i64;
        let is_dark = cx.global::<AppSettings>().0.theme == Theme::Dark;

        let nav_tab = |label: &'static str, page: Page, current: Page, palette: &Palette, cx: &mut Context<Self>| {
            let selected = page == current;
            let tab = div()
                .px(u(10.))
                .py(u(5.))
                .rounded(u(8.))
                .cursor_pointer()
                .border_1()
                .border_color(gpui::transparent_black())
                .text_size(u(12.5))
                .font_weight(gpui::FontWeight::BOLD)
                .bg(if selected { rgb(palette.accent) } else { rgb(palette.bg) })
                .text_color(if selected { rgb(0xffffff) } else { rgb(palette.text) })
                .child(label);
            palette
                .hover_outline(tab, if selected { palette.text } else { palette.accent })
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, cx| this.go_to_page(page, cx)))
        };
        let nav_tabs = div()
            .flex()
            .flex_row()
            .gap(u(4.))
            .child(nav_tab("Tasks", Page::Tasks, self.page, palette, cx))
            .child(nav_tab("Analysis", Page::Analysis, self.page, palette, cx));

        // Segmented Day / Week / Month / Year control choosing how far the
        // board's ‹ / › date arrows step. Only meaningful on the Tasks page.
        let step_picker = (self.page == Page::Tasks).then(|| {
            let current = cx.global::<AppSettings>().0.date_step;
            let mut picker = div()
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
                let selected = step == current;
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
                picker = picker.child(
                    palette
                        .hover_outline(seg, if selected { palette.text } else { palette.accent })
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, cx| this.set_date_step(step, cx))),
                );
            }
            picker
        });

        let zoom_indicator = div()
            .min_w(u(34.))
            .text_size(u(11.))
            .text_color(rgb(palette.text_muted))
            .cursor_pointer()
            .child(format!("{zoom_pct}%"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    if ev.click_count >= 2 {
                        this.zoom_reset(&ZoomReset, window, cx);
                    }
                }),
            );

        let controls = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(u(4.))
            .child(self.zoom_btn("–", palette).on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| this.zoom_out(&ZoomOut, window, cx)),
            ))
            .child(zoom_indicator)
            .child(self.zoom_btn("+", palette).on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| this.zoom_in(&ZoomIn, window, cx)),
            ))
            .child(self.zoom_btn(if is_dark { "☀" } else { "🌙" }, palette).on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| this.toggle_theme(&ToggleTheme, window, cx)),
            ))
            .child(
                self.zoom_btn("🗑", palette)
                    .id("purge-data-btn")
                    .tooltip(|_, cx| cx.new(|_| PurgeTooltip).into())
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| this.request_purge(cx))),
            );

        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px(u(8.))
            .py(u(5.))
            .bg(rgb(palette.bg_elevated))
            .border_b(px(DIVIDER_PX))
            .border_color(rgb(palette.divider))
            // The app name lives in the native title bar (see main.rs).
            .child(div().flex().flex_row().items_center().gap(u(10.)).child(nav_tabs).children(step_picker))
            .child(controls)
    }

    fn render_purge_confirm(&self, palette: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let dialog_box = palette
            .neo_raised(div())
            .w(u(340.))
            .max_w(gpui::relative(0.92))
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
                    .child("Delete all tasks?"),
            )
            .child(
                div()
                    .text_size(u(13.5))
                    .text_color(rgb(palette.text_muted))
                    .child("Every task in every month will be permanently removed. This cannot be undone."),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_center()
                    .gap(u(6.))
                    .mt(u(10.))
                    .child(
                        palette
                            .hover_outline(palette.neo_raised_sm(div()), palette.accent)
                            .px(u(12.))
                            .py(u(6.))
                            .rounded(u(8.))
                            .cursor_pointer()
                            .text_size(u(13.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(palette.text))
                            .child("Cancel")
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| this.cancel_purge(cx))),
                    )
                    .child(
                        palette
                            .hover_outline(div().border_1().border_color(gpui::transparent_black()), palette.text)
                            .px(u(12.))
                            .py(u(6.))
                            .rounded(u(8.))
                            .cursor_pointer()
                            .text_size(u(13.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .bg(rgb(palette.danger))
                            .text_color(rgb(0xffffff))
                            .child("Delete everything")
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| this.confirm_purge_data(cx))),
                    ),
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

impl Focusable for RootView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for RootView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::for_theme(cx.global::<AppSettings>().0.theme);

        let body: gpui::AnyElement = match self.page {
            Page::Tasks => self.board.clone().into_any_element(),
            Page::Analysis => self
                .analysis
                .clone()
                .map(|a| a.into_any_element())
                .unwrap_or_else(|| div().into_any_element()),
        };

        let mut root = div()
            .key_context("Workspace")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::zoom_in))
            .on_action(cx.listener(Self::zoom_out))
            .on_action(cx.listener(Self::zoom_reset))
            .on_action(cx.listener(Self::toggle_theme))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(palette.bg))
            .child(self.top_bar(&palette, cx))
            .child(div().flex_1().min_h(u(0.)).child(body));

        if self.confirm_purge {
            root = root.child(self.render_purge_confirm(&palette, cx));
        }

        root
    }
}
