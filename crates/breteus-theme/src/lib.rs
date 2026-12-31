//! Design tokens from `monolithos_design_system.md`, and the stylesheets generated from them.
use breteus_config::{Config, parse_hex};

pub const PRIMARY: &str = "#050505";
pub const ON_PRIMARY: &str = "#F5F5F4";
pub const SURFACE: &str = "#0B0A09";
pub const CONTAINER_LOW: &str = "#12110F";
pub const CONTAINER: &str = "#181614";
pub const CONTAINER_HIGH: &str = "#201D1A";
pub const CONTAINER_HIGHEST: &str = "#2A2622";
pub const ON_SURFACE: &str = "#F2EFE9";
pub const ON_SURFACE_VARIANT: &str = "#A8A095";
pub const OUTLINE: &str = "#5C554C";
pub const OUTLINE_VARIANT: &str = "#2C2823";
pub const TERTIARY: &str = "#38BDF8";
pub const SUCCESS: &str = "#10B981";
pub const WARNING: &str = "#F59E0B";
pub const ERROR: &str = "#F87171";

pub const ACCENT_PRESETS: [(&str, &str); 8] = [
    ("Amber phosphor", "#F59E0B"), ("Coral", "#F87171"), ("Rose", "#FB7185"), ("Violet", "#A78BFA"),
    ("Sky", "#38BDF8"), ("Teal", "#2DD4BF"), ("Emerald", "#10B981"), ("Bone", "#E7E2DC"),
];

/// Terminal colours, tuned to the same warm neutrals.
pub const ANSI: [&str; 16] = [
    "#201D1A", "#F87171", "#10B981", "#F59E0B", "#38BDF8", "#A78BFA", "#2DD4BF", "#E7E2DC",
    "#5C554C", "#FCA5A5", "#34D399", "#FCD34D", "#7DD3FC", "#C4B5FD", "#5EEAD4", "#F5F5F4",
];

fn rgb(hex: &str) -> [u8; 3] { parse_hex(hex).unwrap_or([0xF5, 0x9E, 0x0B]) }

pub fn mix(a: &str, b: &str, amount: f64) -> String {
    let (a, b) = (rgb(a), rgb(b));
    let c = |i: usize| (a[i] as f64 * (1.0 - amount) + b[i] as f64 * amount).round() as u8;
    format!("#{:02X}{:02X}{:02X}", c(0), c(1), c(2))
}

fn luminance(hex: &str) -> f64 {
    let [r, g, b] = rgb(hex).map(|c| {
        let c = c as f64 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub fn contrast(a: &str, b: &str) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Text colour to put on top of the accent.
pub fn on_accent(accent: &str) -> &'static str {
    if contrast(accent, PRIMARY) >= contrast(accent, ON_PRIMARY) { PRIMARY } else { ON_PRIMARY }
}

/// The accent as text or a thin line on the dark canvas: lightened until it reaches 4.5:1.
pub fn accent_ink(accent: &str) -> String {
    (0..=10).map(|step| mix(accent, ON_PRIMARY, step as f64 / 10.0))
        .find(|c| contrast(c, CONTAINER) >= 4.5).unwrap_or_else(|| ON_PRIMARY.into())
}

pub fn gtk_css(config: &Config) -> String {
    let a = &config.appearance;
    let px = |size: f64| format!("{}px", (size * a.text_scale * 10.0).round() / 10.0);
    let defs = [
        ("accent", a.accent.clone()), ("accent_ink", accent_ink(&a.accent)), ("on_accent", on_accent(&a.accent).into()),
        ("accent_container", mix(PRIMARY, &a.accent, 0.23)), ("primary", PRIMARY.into()), ("on_primary", ON_PRIMARY.into()),
        ("surface", SURFACE.into()), ("low", CONTAINER_LOW.into()), ("container", CONTAINER.into()), ("high", CONTAINER_HIGH.into()),
        ("highest", CONTAINER_HIGHEST.into()), ("text", ON_SURFACE.into()), ("muted", ON_SURFACE_VARIANT.into()),
        ("outline", OUTLINE.into()), ("line", OUTLINE_VARIANT.into()), ("info", TERTIARY.into()), ("success", SUCCESS.into()),
        ("warning", WARNING.into()), ("error", ERROR.into()),
    ];
    let mut css: String = defs.iter().map(|(n, v)| format!("@define-color {n} {v};\n")).collect();
    css += &include_str!("style.css")
        .replace("$UI", &format!("\"{}\", sans-serif", a.ui_font)).replace("$MONO", &format!("\"{}\", monospace", a.mono_font))
        .replace("$BAR_ALPHA", &config.taskbar.opacity.to_string())
        .replace("$F64", &px(64.0)).replace("$F28", &px(28.0)).replace("$F20", &px(20.0)).replace("$F16", &px(16.0))
        .replace("$F14", &px(14.0)).replace("$F13", &px(13.0)).replace("$F12", &px(12.0));
    if !a.animations { css += "* { transition: none; animation: none; }\n"; }
    css
}

/// labwc `themerc-override`: square 40px title bars with 1px borders.
pub fn labwc_theme(config: &Config) -> String {
    let accent = &config.appearance.accent;
    format!("border.width: 1\nwindow.active.border.color: {OUTLINE}\nwindow.inactive.border.color: {OUTLINE_VARIANT}\n\
window.active.title.bg.color: {PRIMARY}\nwindow.inactive.title.bg.color: {CONTAINER_LOW}\n\
window.active.label.text.color: {ON_PRIMARY}\nwindow.inactive.label.text.color: {ON_SURFACE_VARIANT}\nwindow.label.text.justify: center\n\
window.titlebar.padding.width: 12\nwindow.titlebar.padding.height: 12\nwindow.button.width: 12\nwindow.button.height: 12\nwindow.button.spacing: 8\n\
window.button.hover.bg.color: {PRIMARY} 0\nwindow.active.shadow.size: 0\nwindow.inactive.shadow.size: 0\n\
menu.items.bg.color: {CONTAINER_LOW}\nmenu.items.text.color: {ON_SURFACE}\nmenu.items.active.bg.color: {CONTAINER_HIGH}\nmenu.items.active.text.color: {ON_PRIMARY}\n\
menu.border.color: {OUTLINE_VARIANT}\nmenu.separator.color: {OUTLINE_VARIANT}\n\
magnifier.border.color: {accent}\nosd.bg.color: {CONTAINER_LOW}\nosd.border.color: {accent}\nosd.border.width: 1\nosd.label.text.color: {ON_SURFACE}\n\
snapping.overlay.region.bg.enabled: yes\nsnapping.overlay.edge.bg.enabled: yes\nsnapping.overlay.region.bg.color: {accent} 20\nsnapping.overlay.edge.bg.color: {accent} 20\n")
}

/// Window control as SVG: a 12px circle, with its glyph when hovered.
pub fn window_button(color: &str, glyph: Option<&str>) -> String {
    let glyph = glyph.map(|d| format!("<path d=\"{d}\" stroke=\"{PRIMARY}\" stroke-width=\"1.3\" fill=\"none\" stroke-linecap=\"square\"/>")).unwrap_or_default();
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"12\" height=\"12\" viewBox=\"0 0 12 12\"><circle cx=\"6\" cy=\"6\" r=\"6\" fill=\"{color}\"/>{glyph}</svg>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_text_pairs_are_readable() {
        for bg in [PRIMARY, SURFACE, CONTAINER_LOW, CONTAINER, CONTAINER_HIGH] {
            assert!(contrast(ON_SURFACE, bg) >= 7.0);
            assert!(contrast(ON_SURFACE_VARIANT, bg) >= 4.5);
        }
    }

    #[test]
    fn any_accent_stays_readable() {
        for accent in ["#000000", "#FFFFFF", "#0000FF", "#7F7F7F", "#F59E0B"] {
            assert!(contrast(accent, on_accent(accent)) >= 4.5, "{accent}");
            assert!(contrast(&accent_ink(accent), CONTAINER) >= 4.5, "{accent}");
        }
        assert_eq!(accent_ink("#F59E0B"), "#F59E0B");
    }

    #[test]
    fn css_has_no_unfilled_placeholders() {
        assert!(!gtk_css(&Config::default()).contains('$'));
    }
}
