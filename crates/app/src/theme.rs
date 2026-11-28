//! Design tokens ported from `src/styles/theme.css`. Colors are stored as
//! raw `0xRRGGBB` (or `0xRRGGBBAA`) values so this module stays free of any
//! GPUI types; views convert to `gpui::rgb`/`rgba` at render time.

use gpui::{point, px, rgba, BoxShadow, Div, Hsla, Rems};
use gpui::prelude::*;
use rustedtask_core::model::Theme;

/// One "unit" = 1/16th of a rem. Every zoomable size in the UI is expressed
/// through this instead of a raw `px()`, so a single `window.set_rem_size`
/// call (driven by the user's zoom level) scales the whole board — the GPUI
/// equivalent of the original app's CSS `--app-zoom` transform trick. Hairline
/// borders and shadow offsets stay in fixed `px()` on purpose: they're meant
/// to stay crisp rather than blur at odd zoom levels.
pub fn u(n: f32) -> Rems {
    gpui::rems(n / 16.0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub bg: u32,
    pub bg_elevated: u32,
    pub bg_sunken: u32,
    pub text: u32,
    pub text_muted: u32,
    /// rgba, shadow cast toward the light source.
    pub shadow_light: u32,
    /// rgba, shadow cast away from the light source.
    pub shadow_dark: u32,
    /// rgba border used on raised/inset "neomorphic" surfaces.
    pub border_contrast: u32,
    /// rgba border used on flat surfaces.
    pub border_soft: u32,
    pub accent: u32,
    pub accent_2: u32,
    pub danger: u32,
    pub success: u32,
    pub pill_bg: u32,
    /// The 3px lines between the big borderless panels (board columns,
    /// analysis sections). Shown as the parent's background through a gap.
    pub divider: u32,
}

pub const RADIUS_LG: f32 = 22.0;
pub const RADIUS_MD: f32 = 16.0;
pub const RADIUS_SM: f32 = 10.0;
/// Width of the divider lines between big panels.
pub const DIVIDER_PX: f32 = 3.0;

fn double_shadow(light: u32, dark: u32, offset: f32, blur: f32) -> Vec<BoxShadow> {
    let light: Hsla = rgba(light).into();
    let dark: Hsla = rgba(dark).into();
    vec![
        BoxShadow { color: dark, offset: point(px(offset), px(offset)), blur_radius: px(blur), spread_radius: px(0.) },
        BoxShadow {
            color: light,
            offset: point(px(-offset), px(-offset)),
            blur_radius: px(blur),
            spread_radius: px(0.),
        },
    ]
}

impl Palette {
    /// `.neo-raised` from theme.css: elevated surface, big dual-tone shadow.
    pub fn neo_raised(&self, el: Div) -> Div {
        el.bg(gpui::rgb(self.bg_elevated))
            .rounded(u(RADIUS_MD))
            .border_1()
            .border_color(rgba(self.border_contrast))
            .shadow(double_shadow(self.shadow_light, self.shadow_dark, 7., 15.))
    }

    /// `.neo-raised-sm` — the task-card surface.
    pub fn neo_raised_sm(&self, el: Div) -> Div {
        el.bg(gpui::rgb(self.bg_elevated))
            .rounded(u(RADIUS_SM))
            .border_1()
            .border_color(rgba(self.border_contrast))
            .shadow(double_shadow(self.shadow_light, self.shadow_dark, 4., 9.))
    }

    /// Hover affordance for anything clickable: the border lights up in
    /// `color`. Callers must give the element a border first (a transparent
    /// `border_1()` if it has none) so hovering never shifts the layout.
    pub fn hover_outline(&self, el: Div, color: u32) -> Div {
        el.hover(move |s| s.border_color(gpui::rgb(color)))
    }

    /// `hover_outline` plus a hover background tint. GPUI allows only one
    /// `.hover()` per element (a second one panics in debug builds and
    /// silently replaces the first in release), so elements that want both
    /// must set them together here rather than chaining two calls.
    pub fn hover_fill_outline(&self, el: Div, fill: u32, color: u32) -> Div {
        el.hover(move |s| s.bg(rgba(fill)).border_color(gpui::rgb(color)))
    }

    /// `.neo-inset` — sunken surface (hero stat tiles). GPUI's `BoxShadow` has
    /// no CSS `inset` flag, so this drops the shadow entirely rather than
    /// faking one; the sunken background + border still reads as recessed.
    pub fn neo_inset(&self, el: Div) -> Div {
        el.bg(gpui::rgb(self.bg_sunken)).rounded(u(RADIUS_MD)).border_1().border_color(rgba(self.border_contrast))
    }
}

/// Linearly blends `tint` into `base` by `t` (0.0 = pure `base`, 1.0 = pure
/// `tint`) — the equivalent of the heatmap's `color-mix(in srgb, ...)`.
pub fn mix_color(base: u32, tint: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |b: u32, s: u32, shift: u32| -> u32 {
        let b = ((b >> shift) & 0xff) as f32;
        let s = ((s >> shift) & 0xff) as f32;
        ((b + (s - b) * t).round() as u32).clamp(0, 255) << shift
    };
    lerp(base, tint, 16) | lerp(base, tint, 8) | lerp(base, tint, 0)
}

/// Parses a `"#rrggbb"` hex string (as stored on `Task::color`) into a
/// `0xRRGGBB` value for `gpui::rgb`. Falls back to mid-gray on anything
/// malformed rather than failing — a hand-edited storage file shouldn't
/// crash the board.
pub fn hex_to_rgb(hex: &str) -> u32 {
    u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x888888)
}

impl Palette {
    pub fn for_theme(theme: Theme) -> Palette {
        match theme {
            Theme::Light => Palette {
                bg: 0xe4e9f2,
                bg_elevated: 0xeef2f8,
                bg_sunken: 0xdde3ee,
                text: 0x232839,
                text_muted: 0x5b6478,
                shadow_light: 0xffffffd9, // rgba(255,255,255,0.85)
                shadow_dark: 0xa3b1c6a6,  // rgba(163,177,198,0.65)
                border_contrast: 0x1c202ec7, // rgba(28,32,46,0.78)
                border_soft: 0x1c202e24,  // rgba(28,32,46,0.14)
                accent: 0x6f7bf7,
                accent_2: 0x2bb6a3,
                danger: 0xe0466a,
                success: 0x2fac6c,
                pill_bg: 0xd7dded,
                divider: 0xc3cbda,
            },
            Theme::Dark => Palette {
                bg: 0x1b1b1b,
                bg_elevated: 0x232323,
                bg_sunken: 0x161616,
                text: 0xececec,
                text_muted: 0x9a9a9a,
                shadow_light: 0xffffff0d, // rgba(255,255,255,0.05)
                shadow_dark: 0x000000bf,  // rgba(0,0,0,0.75)
                border_contrast: 0xebebeb8c, // rgba(235,235,235,0.55)
                border_soft: 0xebebeb1f,  // rgba(235,235,235,0.12)
                accent: 0x8b93ff,
                accent_2: 0x45d9c2,
                danger: 0xff7d97,
                success: 0x5fe3a0,
                pill_bg: 0x2c2c2c,
                divider: 0x3a3a3a,
            },
        }
    }
}
