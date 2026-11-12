//! App-wide settings (theme + zoom), stored as a GPUI `Global` so every view
//! can read the live value at render time instead of a copy frozen at
//! construction. `AppSettings` is a local newtype wrapping the core
//! `Settings` struct purely to satisfy the orphan rule — `Global` and
//! `Settings` are both foreign to this crate.

use gpui::Global;
use rustedtask_core::model::Settings;

pub struct AppSettings(pub Settings);

impl Global for AppSettings {}

/// Narrower than the original web app's 0.6-1.8 — this range stays legible
/// and layout-safe across the board's fixed two-column min-widths.
pub const MIN_ZOOM: f64 = 0.8;
pub const MAX_ZOOM: f64 = 1.5;
pub const ZOOM_STEP: f64 = 0.1;

/// 1.0 zoom == 16px per rem, the usual web default; every zoomable size in
/// the UI is expressed in rems via `theme::u`, so scaling this one number
/// (through `Window::set_rem_size`) scales the whole board.
pub const BASE_REM_PX: f32 = 16.0;

/// Clamps to `[MIN_ZOOM, MAX_ZOOM]` and rounds to 2 decimals, same as the
/// original store's `clamp`.
pub fn clamp_zoom(z: f64) -> f64 {
    (z.clamp(MIN_ZOOM, MAX_ZOOM) * 100.0).round() / 100.0
}
