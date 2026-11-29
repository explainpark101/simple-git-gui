//! UI sans font resolution.
//!
//! Paperlogy lists empty Hangul outlines in its cmap, so GPUI / DirectWrite
//! never fall through to Korean system fonts (same trap as CSS without
//! `unicode-range`). We ship cmap-trimmed faces as **Paperlogy SGG** and map
//! user prefs named Paperlogy* onto that family, with Hangul / emoji fallbacks.

use std::borrow::Cow;

use gpui_kit::{
    App, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, SharedString,
};

/// Bundled Paperlogy subset (real outlines only; see `assets/fonts/README.md`).
pub const PAPERLOGY_SGG_FAMILY: &str = "Paperlogy SGG";

/// Skill-aligned stack after Paperlogy: Hangul system faces, then emoji.
pub const DEFAULT_UI_FONT_FALLBACKS: &[&str] = &[
    "Malgun Gothic",
    "Apple SD Gothic Neo",
    "Noto Sans KR",
    "Segoe UI Symbol",
    "Segoe UI Emoji",
    "sans-serif",
];

/// Pref / picker names that should use the bundled cmap-trimmed faces.
pub fn is_paperlogy_family(name: &str) -> bool {
    let n = name.trim();
    n.eq_ignore_ascii_case("Paperlogy")
        || n.eq_ignore_ascii_case("PaperlogyVariable")
        || n.eq_ignore_ascii_case("Paperlogy Variable")
        || n.eq_ignore_ascii_case(PAPERLOGY_SGG_FAMILY)
        || n.to_ascii_lowercase().starts_with("paperlogy")
}

/// Resolve the GPUI family name for a stored UI font preference.
pub fn resolve_ui_font_family(pref: &str) -> SharedString {
    let trimmed = pref.trim();
    if trimmed.is_empty() {
        return SharedString::from("");
    }
    if is_paperlogy_family(trimmed) {
        return SharedString::from(PAPERLOGY_SGG_FAMILY);
    }
    SharedString::from(trimmed.to_string())
}

/// Primary + Hangul/emoji fallbacks (Zed-style), mirroring terminal font prefs.
pub fn ui_font(family_pref: &str) -> Font {
    let primary = resolve_ui_font_family(family_pref);
    let primary_str = primary.to_string();
    let mut fallbacks: Vec<String> = Vec::new();
    for name in DEFAULT_UI_FONT_FALLBACKS {
        if *name != primary_str.as_str() && !fallbacks.iter().any(|f| f == name) {
            fallbacks.push((*name).to_string());
        }
    }
    Font {
        family: primary,
        features: FontFeatures::default(),
        fallbacks: Some(FontFallbacks::from_fonts(fallbacks)),
        weight: FontWeight::default(),
        style: FontStyle::default(),
    }
}

/// Register cmap-trimmed Paperlogy faces before the first frame.
pub fn register_bundled_fonts(cx: &App) {
    let fonts: Vec<Cow<'static, [u8]>> = vec![
        Cow::Borrowed(include_bytes!("../../assets/fonts/PaperlogySGG-Regular.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../assets/fonts/PaperlogySGG-Medium.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../assets/fonts/PaperlogySGG-SemiBold.ttf").as_slice()),
        Cow::Borrowed(include_bytes!("../../assets/fonts/PaperlogySGG-Bold.ttf").as_slice()),
    ];
    if let Err(err) = cx.text_system().add_fonts(fonts) {
        eprintln!("sgg: failed to register Paperlogy SGG fonts: {err:#}");
    }
}
