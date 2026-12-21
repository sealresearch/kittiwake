//! Embedded vector assets, generated at startup.
//!
//! Everything here is original artwork made for Kittiwake: a flat,
//! one-colour gull mark, a cobalt agent cursor, a line-icon set, and a
//! mock-app illustration for demos.
//!
//! `img()` rasterises SVGs at their intrinsic size, so full-colour art is
//! authored large (256px) and drawn smaller, which keeps it crisp at 150%+.
//! The mark is drawn with `svg()` instead, which tints it like an icon.

use std::{borrow::Cow, collections::HashMap};

use anyhow::Result;
use gpui::{AssetSource, SharedString};

pub struct Assets {
    files: HashMap<String, &'static [u8]>,
}

impl Assets {
    pub fn new() -> Self {
        let mut files: HashMap<String, &'static [u8]> = HashMap::new();
        let mut put = |name: &str, svg: String| {
            files.insert(name.to_string(), Box::leak(svg.into_bytes().into_boxed_slice()));
        };

        for (name, body) in ICONS {
            put(&format!("icons/{name}.svg"), icon_svg(body));
        }
        put("brand/glyph.svg", glyph_svg());
        put("brand/drop.svg", drop_svg());
        put("brand/app-icon.svg", app_icon_svg());
        put("brand/agent-cursor.svg", agent_cursor_svg());
        put("mock/blossoms.svg", blossoms_svg());
        Self { files }
    }
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(self.files.get(path).map(|b| Cow::Borrowed(*b)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(self
            .files
            .keys()
            .filter(|k| k.starts_with(path))
            .map(|k| SharedString::from(k.clone()))
            .collect())
    }
}

pub fn icon(name: &str) -> SharedString {
    format!("icons/{name}.svg").into()
}

// ---------------------------------------------------------------- icons

fn icon_svg(body: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"##
    )
}

const ICONS: &[(&str, &str)] = &[
    ("mic", r##"<rect x="9" y="2.5" width="6" height="12" rx="3"/><path d="M5 11a7 7 0 0 0 14 0"/><path d="M12 18v3.5"/>"##),
    ("mic-off", r##"<rect x="9" y="2.5" width="6" height="12" rx="3"/><path d="M5 11a7 7 0 0 0 14 0"/><path d="M12 18v3.5"/><path d="M3.5 3.5l17 17"/>"##),
    ("stop", r##"<rect x="5.5" y="5.5" width="13" height="13" rx="3.4" fill="#000" stroke="none"/>"##),
    ("x", r##"<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>"##),
    ("chevron-down", r##"<path d="M6.5 9.5l5.5 5.5 5.5-5.5"/>"##),
    ("chevron-up", r##"<path d="M6.5 14.5l5.5-5.5 5.5 5.5"/>"##),
    ("chevron-left",r##"<path d="M14.5 6l-6 6 6 6"/>"##),
    ("chevron-right", r##"<path d="M9.5 6l6 6-6 6"/>"##),
    ("check", r##"<path d="M5 12.5l4.5 4.5L19 7.5"/>"##),
    ("shield", r##"<path d="M12 2.8l7.5 3v5.6c0 4.6-3.2 8.4-7.5 9.8-4.3-1.4-7.5-5.2-7.5-9.8V5.8z"/><path d="M8.8 9.6l2.4 2.2-2.4 2.2"/><path d="M12.8 14.4h2.6"/>"##),
    ("trash", r##"<path d="M4 6.5h16"/><path d="M9 6.5V4.2h6v2.3"/><path d="M6.2 6.5l.9 12.6a2 2 0 0 0 2 1.9h5.8a2 2 0 0 0 2-1.9l.9-12.6"/><path d="M10 10.5v6M14 10.5v6"/>"##),
    ("cpu", r##"<rect x="6" y="6" width="12" height="12" rx="2"/><rect x="9.5" y="9.5" width="5" height="5" rx="1"/><path d="M9 2.5v3M15 2.5v3M9 18.5v3M15 18.5v3M2.5 9h3M2.5 15h3M18.5 9h3M18.5 15h3"/>"##),
    ("gpu", r##"<rect x="2.5" y="6" width="19" height="11" rx="2"/><circle cx="9" cy="11.5" r="2.8"/><path d="M15 9.5h3.5M15 13.5h3.5M5 17v2.5M8 17v2.5"/>"##),
    ("memory", r##"<rect x="3" y="7" width="18" height="10" rx="1.5"/><path d="M7 10.5v3M11 10.5v3M15 10.5v3M6 17v2.5M10 17v2.5M14 17v2.5M18 17v2.5"/>"##),
    ("keyboard", r##"<rect x="2.5" y="5.5" width="19" height="13" rx="2.5"/><path d="M6.5 9.5h.01M10 9.5h.01M13.5 9.5h.01M17 9.5h.01M6.5 13h.01M17 13h.01M9.5 13h5"/>"##),
    ("waveform", r##"<path d="M4 10v4M8 7v10M12 4v16M16 8v8M20 10.5v3"/>"##),
    ("sparkle", r##"<path d="M12 3c.6 4.6 2.4 6.4 7 7-4.6.6-6.4 2.4-7 7-.6-4.6-2.4-6.4-7-7 4.6-.6 6.4-2.4 7-7z" fill="#000"/><path d="M19 15.5c.25 1.9 1 2.6 2.8 2.9-1.8.3-2.55 1-2.8 2.9-.3-1.9-1-2.6-2.9-2.9 1.9-.3 2.6-1 2.9-2.9z" fill="#000" stroke="none"/>"##),
    ("target", r##"<circle cx="12" cy="12" r="8"/><circle cx="12" cy="12" r="3"/><path d="M12 1.5v3M12 19.5v3M1.5 12h3M19.5 12h3"/>"##),
    ("pointer", r##"<path d="M6 3.5v14.6l3.9-3.7 2.6 6.1 2.7-1.2-2.6-6h5.2z"/>"##),
    ("camera", r##"<path d="M3.5 8V5.5a2 2 0 0 1 2-2H8M16 3.5h2.5a2 2 0 0 1 2 2V8M20.5 16v2.5a2 2 0 0 1-2 2H16M8 20.5H5.5a2 2 0 0 1-2-2V16"/><circle cx="12" cy="12" r="3.4"/>"##),
    ("monitor", r##"<rect x="2.5" y="4" width="19" height="13" rx="2"/><path d="M8.5 21h7M12 17v4"/>"##),
    ("lock", r##"<rect x="5" y="10.5" width="14" height="10" rx="2"/><path d="M8 10.5V7.5a4 4 0 0 1 8 0v3"/>"##),
    ("play", r##"<path d="M8 5.5v13l10.5-6.5z" fill="#000"/>"##),
    ("arrow-up", r##"<path d="M12 19V5.5M6.5 11l5.5-5.5 5.5 5.5"/>"##),
    ("arrow-right", r##"<path d="M5 12h14M13 6l6 6-6 6"/>"##),
    ("volume-off", r##"<path d="M11 5L6.5 9H3.5v6h3L11 19z"/><path d="M16 9.5l5 5M21 9.5l-5 5"/>"##),
    ("info", r##"<circle cx="12" cy="12" r="9"/><path d="M12 11v5.5M12 7.8h.01"/>"##),
    ("plug", r##"<path d="M9 2.5v5M15 2.5v5"/><path d="M6.5 7.5h11v3.5a5.5 5.5 0 0 1-11 0z"/><path d="M12 16.5v5"/>"##),
    ("bolt", r##"<path d="M13 2.5L4.5 13.5H12l-1 8 8.5-11H12z"/>"##),
    ("download", r##"<path d="M12 3.5v12M7 10.5l5 5 5-5M4.5 20.5h15"/>"##),
    ("sliders", r##"<path d="M4 6.5h10M18 6.5h2M4 12h3M11 12h9M4 17.5h12"/><circle cx="16" cy="6.5" r="2"/><circle cx="9" cy="12" r="2"/><circle cx="18" cy="17.5" r="2"/>"##),
    ("edit", r##"<path d="M4 20h4L19 9l-4-4L4 16z"/>"##),
    ("refresh", r##"<path d="M20 11a8 8 0 1 0-2.3 5.7"/><path d="M20 4.5V11h-6.5"/>"##),
    ("minus", r##"<path d="M6 12h12"/>"##),
    ("square", r##"<rect x="6" y="6" width="12" height="12" rx="1.5"/>"##),
    ("move", r##"<path d="M12 3v18M3 12h18M9.5 5.5L12 3l2.5 2.5M9.5 18.5L12 21l2.5-2.5M5.5 9.5L3 12l2.5 2.5M18.5 9.5L21 12l-2.5 2.5"/>"##),
    ("marquee", r##"<rect x="4" y="4" width="16" height="16" rx="1" stroke-dasharray="3 2.6"/>"##),
    ("lasso", r##"<path d="M7 15.5c-3-1.5-3.5-5.5 0-8s10-2.5 12 1-1.5 7-7 7.5"/><circle cx="7.5" cy="17" r="1.6"/><path d="M8 18.5c.5 1.5 0 2.5-1.5 3"/>"##),
    ("quick-select", r##"<circle cx="9.5" cy="9.5" r="5.5" stroke-dasharray="2.6 2"/><path d="M13.6 13.6l6.4 6.4"/>"##),
    ("brush", r##"<path d="M15 4l5 5-8.5 8.5-5-5z"/><path d="M6.5 12.5c-2 0-3 1.5-3 3.5 0 2-1 3-2 3.5 3 1 7 .5 7.5-3"/>"##),
    ("type", r##"<path d="M5 6.5V4.5h14v2M12 4.5v15M9 19.5h6"/>"##),
    ("layers", r##"<path d="M12 3.5l9 4.5-9 4.5-9-4.5z"/><path d="M3 12.5l9 4.5 9-4.5"/>"##),
    ("eye", r##"<path d="M2.5 12s3.5-6.5 9.5-6.5 9.5 6.5 9.5 6.5-3.5 6.5-9.5 6.5S2.5 12 2.5 12z"/><circle cx="12" cy="12" r="2.8"/>"##),
    ("globe", r##"<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c2.8 3 2.8 15 0 18M12 3c-2.8 3-2.8 15 0 18"/>"##),
    ("image", r##"<rect x="3" y="4.5" width="18" height="15" rx="2"/><circle cx="8.5" cy="9.5" r="1.8"/><path d="M21 16l-5.5-5.5L6 20"/>"##),
    ("cloud", r##"<path d="M7 18.5a4.5 4.5 0 0 1-.6-8.96A6 6 0 0 1 17.8 8.6 4.6 4.6 0 0 1 17.5 18.5z"/>"##),
    ("gear", r##"<circle cx="12" cy="12" r="3.2"/><path d="M12 2.5v3M12 18.5v3M2.5 12h3M18.5 12h3M5.3 5.3l2.1 2.1M16.6 16.6l2.1 2.1M5.3 18.7l2.1-2.1M16.6 7.4l2.1-2.1"/>"##),
    ("dot", r##"<circle cx="12" cy="12" r="5" fill="#000" stroke="none"/>"##),
];

// ---------------------------------------------------------------- brand

/// A kittiwake in flight: two wings that meet in a dip, in a 256 box.
const GULL: &str = "M8 122 C42 62 98 54 128 110 C158 54 214 62 248 122 C206 96 160 104 128 170 C96 104 50 96 8 122 Z";

/// Kittiwake's mark, one colour: the gull, centred in its box.
/// Drawn with `svg()`, so it takes the element's text colour.
fn glyph_svg() -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
<path transform="translate(0 16)" d="{GULL}" fill="#000"/>
</svg>"##
    )
}

/// The gull that flies from the tab to where the agent cursor appears:
/// cobalt with a white rim, like everything Kittiwake puts on screen.
fn drop_svg() -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
<g transform="translate(128 128) scale(0.86) translate(-128 -112)">
  <path d="{GULL}" fill="#FFFFFF" stroke="#FFFFFF" stroke-width="24" stroke-linejoin="round"/>
  <path d="{GULL}" fill="#2E5BFF"/>
</g>
</svg>"##
    )
}

/// The app's icon: the white gull on a cobalt square.
fn app_icon_svg() -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
<rect x="8" y="8" width="240" height="240" rx="56" fill="#2E5BFF"/>
<g transform="translate(128 128) scale(0.8) translate(-128 -112)">
  <path d="{GULL}" fill="#FFFFFF"/>
</g>
</svg>"##
    )
}

fn agent_cursor_svg() -> String {
    // 32-unit artboard drawn at 64px intrinsic size. Hotspot = tip (5,5).
    // Cobalt with a white keyline, like everything Kittiwake puts on screen.
    r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 32 32">
<defs><filter id="s" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="0.9"/></filter></defs>
<path d="M5.6 6.6 L27 14.8 L17 17.4 L14.4 27.6 Z" fill="#0C1A66" opacity="0.32" filter="url(#s)" stroke="#0C1A66" stroke-width="2.4" stroke-linejoin="round"/>
<path d="M5 5 L26.5 13.4 L16.3 16.3 L13.4 26.5 Z" fill="#FFFFFF" stroke="#FFFFFF" stroke-width="4.6" stroke-linejoin="round"/>
<path d="M5 5 L26.5 13.4 L16.3 16.3 L13.4 26.5 Z" fill="#2E5BFF" stroke="#2E5BFF" stroke-width="1.6" stroke-linejoin="round"/>
</svg>"##
        .to_string()
}

// ---------------------------------------------------------------- mock art

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f32) / (u32::MAX >> 1) as f32
    }
}

fn blossoms_svg() -> String {
    let mut rng = Lcg(7);
    let pinks = ["#F8C9DA", "#F4A9C4", "#FBE3EC", "#EC8FB4", "#F7B8CF"];
    let mut soft = String::new();
    for _ in 0..70 {
        let (x, y) = (rng.next() * 640.0, rng.next() * 400.0);
        let r = 10.0 + rng.next() * 26.0;
        let c = pinks[(rng.next() * 5.0) as usize % 5];
        soft.push_str(&format!(r#"<circle cx="{x:.0}" cy="{y:.0}" r="{r:.0}" fill="{c}" opacity="0.55"/>"#));
    }
    let clusters = [(170.0, 150.0), (300.0, 110.0), (420.0, 190.0), (250.0, 250.0), (520.0, 120.0)];
    let mut sharp = String::new();
    for (cx, cy) in clusters {
        for _ in 0..16 {
            let x = cx + (rng.next() - 0.5) * 120.0;
            let y = cy + (rng.next() - 0.5) * 80.0;
            let r = 7.0 + rng.next() * 9.0;
            let c = pinks[(rng.next() * 5.0) as usize % 5];
            sharp.push_str(&format!(
                r##"<g transform="translate({x:.0} {y:.0})"><circle r="{r:.1}" fill="{c}"/><circle r="{:.1}" fill="#C2557E" opacity="0.7"/></g>"##,
                r * 0.22
            ));
        }
    }
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="400" viewBox="0 0 640 400">
<defs>
  <linearGradient id="sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#6FAEE6"/><stop offset="1" stop-color="#D6EAF8"/></linearGradient>
  <filter id="blur" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="7"/></filter>
</defs>
<rect width="640" height="400" fill="url(#sky)"/>
<g filter="url(#blur)">{soft}</g>
<g stroke="#3E2A22" stroke-linecap="round" fill="none">
  <path d="M-10 330 C120 280 200 220 300 200 S500 150 660 90" stroke-width="13"/>
  <path d="M180 250 C200 200 230 170 270 150" stroke-width="7"/>
  <path d="M380 180 C420 220 470 230 520 236" stroke-width="6"/>
  <path d="M300 200 C320 150 340 120 330 80" stroke-width="5"/>
</g>
<g>{sharp}</g>
</svg>"##
    )
}
