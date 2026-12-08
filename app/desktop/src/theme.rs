//! Bridges the UI-agnostic `shared::theme` tokens into GPUI colors, and applies
//! the app's light theme customization.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

use note_core::NoteStatus;

/// Converts an 8-bit RGB token into a GPUI color.
pub fn rgb(color: shared::theme::Rgb) -> Hsla {
    rgb_to_hsla(color.hex())
}

/// Converts a `0xRRGGBB` integer into a GPUI color.
pub fn rgb_to_hsla(hex: u32) -> Hsla {
    let r = ((hex >> 16) & 0xff) as f32 / 255.0;
    let g = ((hex >> 8) & 0xff) as f32 / 255.0;
    let b = (hex & 0xff) as f32 / 255.0;
    rgbf(r, g, b)
}

/// sRGB → HSL conversion so the crate needs no color dependency to translate
/// design tokens.
fn rgbf(r: f32, g: f32, b: f32) -> Hsla {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let delta = max - min;

    if delta.abs() < f32::EPSILON {
        return Hsla {
            h: 0.0,
            s: 0.0,
            l,
            a: 1.0,
        };
    }

    let s = if l > 0.5 {
        delta / (2.0 - max - min)
    } else {
        delta / (max + min)
    };

    let h = if max == r {
        ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    } / 6.0;

    Hsla { h, s, l, a: 1.0 }
}

/// The status color used by pills, icons, and sidebar dots.
pub fn status_color(status: NoteStatus) -> Hsla {
    rgb(status.color())
}

/// A tag's assigned color.
pub fn tag_color(name: &str) -> Hsla {
    rgb(shared::theme::tag_color(name))
}

/// Colors for list markers, cycled by nesting depth.
///
/// A marker at depth 0 takes the first color, its children the second, and so
/// on, wrapping after the last. The hues are distinct enough to read nesting at
/// a glance in both light and dark themes.
pub fn marker_colors() -> [Hsla; 4] {
    [
        rgb_to_hsla(0x3b82f6), // blue
        rgb_to_hsla(0xf59e0b), // amber
        rgb_to_hsla(0x10b981), // green
        rgb_to_hsla(0xa855f7), // purple
    ]
}

/// Applies the light theme and typography the reference design assumes.
pub fn init(cx: &mut App) {
    Theme::change(ThemeMode::Light, None, cx);

    // Pick families that are actually installed. A theme font family set to a
    // name the platform does not have is used as-is with no fallback, so every
    // weight/style lookup (bold 700, italic) fails and those runs draw in the
    // regular face — text that should be bold or italic looks unchanged.
    let installed = cx.text_system().all_font_names();
    let ui_font = installed_family(&installed, &["Noto Sans", "Helvetica Neue", "Arial"]);
    let mono_font = installed_family(&installed, &["JetBrains Mono", "Menlo", "Monaco"]);

    Theme::update(cx, |theme| {
        theme.font_size = px(14.);
        theme.radius = px(6.);
        theme.radius_lg = px(10.);
        // `installed_family` only returns a name when it is present, so a
        // missing font never becomes an unresolvable explicit family.
        if let Some(font) = ui_font {
            theme.font_family = font;
        }
        if let Some(font) = mono_font {
            theme.mono_font_family = font;
        }
    });
}

/// The first of `candidates` that is installed, or `None` when none are.
///
/// Returns `None` so the caller leaves the theme's own default in place, which
/// the component resolves to an installed family on its own.
fn installed_family(installed: &[String], candidates: &[&str]) -> Option<gpui_kit::SharedString> {
    candidates
        .iter()
        .find(|name| installed.iter().any(|have| have.eq_ignore_ascii_case(name)))
        .map(|name| gpui_kit::SharedString::from(*name))
}

/// Convenience accessors so views read like the design instead of repeating
/// color lookups.
pub trait AppColors {
    fn page_bg(&self) -> Hsla;
    fn panel_bg(&self) -> Hsla;
    fn sidebar_bg(&self) -> Hsla;
    fn line(&self) -> Hsla;
    fn text(&self) -> Hsla;
    fn text_muted(&self) -> Hsla;
}

impl AppColors for Theme {
    fn page_bg(&self) -> Hsla {
        self.background
    }

    fn panel_bg(&self) -> Hsla {
        self.background
    }

    fn sidebar_bg(&self) -> Hsla {
        self.sidebar
    }

    fn line(&self) -> Hsla {
        self.border
    }

    fn text(&self) -> Hsla {
        self.foreground
    }

    fn text_muted(&self) -> Hsla {
        self.muted_foreground
    }
}
