//! RustedTask — a portable kanban task tracker built with GPUI.
//!
//! Phase 1: window scaffold — opens at the persisted (or default) size,
//! respects the 360x560 floor, loads/saves through `rustedtask-core`.

#![windows_subsystem = "windows"]

mod root;
mod settings;
mod state;
mod text_field;
mod theme;
mod views;

use gpui::{prelude::*, px, size, App, Application, Bounds, KeyBinding, TitlebarOptions, WindowBounds, WindowOptions};
use rustedtask_core::{model::WindowState, storage};

use root::{RootView, ToggleTheme, ZoomIn, ZoomOut, ZoomReset};
use settings::AppSettings;
use text_field::{TfBackspace, TfDelete, TfEnd, TfHome, TfLeft, TfRight};
use views::board::{CloseOverlay, SubmitOnEnter};

/// Ctrl on Windows/Linux, Cmd on macOS.
#[cfg(target_os = "macos")]
const MOD: &str = "cmd";
#[cfg(not(target_os = "macos"))]
const MOD: &str = "ctrl";

fn text_field_keybindings() -> Vec<KeyBinding> {
    let ctx = Some("TextField");
    vec![
        KeyBinding::new("backspace", TfBackspace, ctx),
        KeyBinding::new("delete", TfDelete, ctx),
        KeyBinding::new("left", TfLeft, ctx),
        KeyBinding::new("right", TfRight, ctx),
        KeyBinding::new("home", TfHome, ctx),
        KeyBinding::new("end", TfEnd, ctx),
        // Enter submits the task dialog while its title field has focus.
        KeyBinding::new("enter", SubmitOnEnter, ctx),
    ]
}

fn workspace_keybindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new(&format!("{MOD}-="), ZoomIn, None),
        KeyBinding::new(&format!("{MOD}-+"), ZoomIn, None),
        KeyBinding::new(&format!("{MOD}--"), ZoomOut, None),
        KeyBinding::new(&format!("{MOD}-0"), ZoomReset, None),
        KeyBinding::new(&format!("{MOD}-shift-t"), ToggleTheme, None),
        // Global (no key_context) so Escape backs out of whatever overlay is
        // open regardless of what currently has focus.
        KeyBinding::new("escape", CloseOverlay, None),
    ]
}

const MIN_WIDTH: f32 = 360.0;
const MIN_HEIGHT: f32 = 560.0;
const DEFAULT_WIDTH: f32 = 900.0;
const DEFAULT_HEIGHT: f32 = 640.0;

fn initial_bounds(cx: &mut App) -> Bounds<gpui::Pixels> {
    if let Some(state) = storage::load_window_state() {
        if state.width > 0 && state.height > 0 {
            let size = size(px(state.width as f32), px(state.height as f32));
            return match (state.x, state.y) {
                (Some(x), Some(y)) => Bounds::new(gpui::point(px(x as f32), px(y as f32)), size),
                _ => Bounds::centered(None, size, cx),
            };
        }
    }
    Bounds::centered(None, size(px(DEFAULT_WIDTH), px(DEFAULT_HEIGHT)), cx)
}

fn main() {
    Application::new().run(|cx: &mut App| {
        cx.bind_keys(text_field_keybindings());
        cx.bind_keys(workspace_keybindings());

        let mut settings = storage::load_settings().unwrap_or_default();
        // Re-clamp in case this file was saved under a wider zoom range in a
        // previous version of the app.
        settings.zoom = settings::clamp_zoom(settings.zoom);
        cx.set_global(AppSettings(settings));

        let bounds = initial_bounds(cx);

        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(MIN_WIDTH), px(MIN_HEIGHT))),
                    // Shown in the native title bar, next to the app icon.
                    titlebar: Some(TitlebarOptions { title: Some("RustedTask".into()), ..Default::default() }),
                    ..Default::default()
                },
                |window, cx| cx.new(|cx| RootView::new(window, cx)),
            )
            .expect("failed to open window");

        // Grab the entity (not the window handle) so we can still read the
        // last-known bounds after the window itself has closed.
        let root_entity = window.update(cx, |_, _, cx| cx.entity()).ok();

        if let Some(root_entity) = root_entity {
            cx.on_window_closed(move |cx| {
                let (windowed_bounds, maximized) = match root_entity.read(cx).window_bounds {
                    WindowBounds::Windowed(b) => (b, false),
                    WindowBounds::Maximized(b) => (b, true),
                    WindowBounds::Fullscreen(b) => (b, false),
                };
                storage::save_window_state(&WindowState {
                    width: f32::from(windowed_bounds.size.width) as u32,
                    height: f32::from(windowed_bounds.size.height) as u32,
                    x: Some(f32::from(windowed_bounds.origin.x) as i32),
                    y: Some(f32::from(windowed_bounds.origin.y) as i32),
                    maximized,
                });
            })
            .detach();
        }

        cx.activate(true);
    });
}
