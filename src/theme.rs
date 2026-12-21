//! Design tokens.
//!
//! Identity: Kittiwake hangs from the top edge of the screen as a flat cobalt
//! tab, and everything it puts on screen (ink, its cursor, the pen dot) is
//! that one colour. Surfaces are opaque paper; no glass, no gradients.

use gpui::{BoxShadow, Hsla, Rgba, point, px, rgb};

/// Working title. Change it here and every window follows.
pub const APP_NAME: &str = "Kittiwake";

/// Brand face: Windows' DIN-style instrument font, used on the tab and headings.
pub const FONT_BRAND: &str = "Bahnschrift";
/// Reading face: notes, rows, body text.
pub const FONT: &str = "Segoe UI";

pub fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

pub fn ca(hex: u32, alpha: f32) -> Hsla {
    let mut h: Hsla = rgb(hex).into();
    h.a = alpha;
    h
}

/// Blend two colours, so a restyle sweeps across instead of blinking.
pub fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b, t) = (Rgba::from(a), Rgba::from(b), clamp01(t));
    Rgba { r: lerp(a.r, b.r, t), g: lerp(a.g, b.g, t), b: lerp(a.b, b.b, t), a: lerp(a.a, b.a, t) }.into()
}

// Core palette
pub const COBALT: u32 = 0x2E5BFF; // Kittiwake's colour: tab, ink, cursor, primary actions
pub const COBALT_DEEP: u32 = 0x2247E0; // pressed / hover
pub const PAPER: u32 = 0xFFFFFF; // notes, windows
pub const INK: u32 = 0x1B2550; // text
pub const INK_2: u32 = 0x5A6383; // secondary text
pub const INK_3: u32 = 0x8C93AE; // hints
pub const MIST: u32 = 0xF1F4FB; // quiet surfaces, hover
pub const LINE: u32 = 0xE1E6F2; // dividers
pub const SIGNAL: u32 = 0xFF6B2C; // approvals only

// Conversation-restyled notes (demo)
pub const NOTE_GREEN: u32 = 0x3EDE5A;
pub const NOTE_RED: u32 = 0xFF3B30;

// Ink colours a user can ask for
pub const INK_COBALT: u32 = COBALT;
pub const INK_GREEN: u32 = 0x22C55E;

fn shadow(color: Hsla, y: f32, blur: f32) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }
}

/// Notes and sheets lying on top of other apps.
pub fn paper_shadow() -> Vec<BoxShadow> {
    vec![shadow(ca(INK, 0.16), 6., 18.), shadow(ca(INK, 0.10), 0., 1.)]
}

pub fn menu_shadow() -> Vec<BoxShadow> {
    vec![shadow(ca(INK, 0.18), 10., 28.), shadow(ca(INK, 0.08), 0., 1.)]
}

// ---------- easing

pub fn clamp01(t: f32) -> f32 {
    t.clamp(0.0, 1.0)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let t = clamp01(t);
    1.0 - (1.0 - t).powi(3)
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = clamp01(t);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

/// A press: squash to .84, overshoot 1.045, settle at 1.
pub fn press_curve(t: f32) -> f32 {
    let t = clamp01(t);
    if t < 0.35 {
        1.0 - 0.16 * (t / 0.35)
    } else if t < 0.7 {
        0.84 + (1.045 - 0.84) * ease_out_cubic((t - 0.35) / 0.35)
    } else {
        1.045 - 0.045 * ease_out_cubic((t - 0.7) / 0.3)
    }
}

/// Voice level bars: 1 → 2.25 → 1.2 → 1.64 → 1.
pub fn breathe(t: f32) -> f32 {
    let t = t.rem_euclid(1.0);
    let keys = [(0.0, 1.0), (0.25, 2.25), (0.5, 1.2), (0.75, 1.64), (1.0, 1.0)];
    for w in keys.windows(2) {
        let (t0, v0) = w[0];
        let (t1, v1) = w[1];
        if t >= t0 && t <= t1 {
            return v0 + (v1 - v0) * ease_in_out((t - t0) / (t1 - t0));
        }
    }
    1.0
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
