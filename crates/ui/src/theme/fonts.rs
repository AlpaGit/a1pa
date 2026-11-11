//! Font family selection.
//!
//! GPUI 0.2.2 does not fall back from one family to the next: on Windows an unknown family is
//! silently replaced by the system UI font (`Font::fallbacks` only covers missing glyphs). So the
//! mono family must be picked here, from the fonts actually installed, or code would render in
//! Segoe UI when Cascadia Code is missing.

use gpui::{App, SharedString};

/// Candidate families per platform, best first. The last entry is the one used when none of the
/// candidates is installed.
mod platform {
    use gpui::App;

    #[cfg(target_os = "windows")]
    pub const UI: &[&str] = &["Segoe UI Variable Text", "Segoe UI"];
    #[cfg(target_os = "windows")]
    pub const MONO: &[&str] = &["Cascadia Code", "Cascadia Mono", "Consolas"];
    #[cfg(target_os = "windows")]
    pub const MATH: &[&str] = &["Cambria Math", "Cambria", "Times New Roman"];

    #[cfg(target_os = "macos")]
    pub const UI: &[&str] = &[".SystemUIFont"];
    #[cfg(target_os = "macos")]
    pub const MONO: &[&str] = &["SF Mono", "Menlo"];
    #[cfg(target_os = "macos")]
    pub const MATH: &[&str] = &["STIX Two Math", "STIXGeneral", "Times New Roman"];

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    pub const UI: &[&str] = &["Inter", "Cantarell", "Noto Sans", "DejaVu Sans"];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    pub const MONO: &[&str] = &[
        "JetBrains Mono",
        "Cascadia Code",
        "Noto Sans Mono",
        "DejaVu Sans Mono",
    ];
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    pub const MATH: &[&str] = &[
        "STIX Two Math",
        "Latin Modern Math",
        "Noto Serif",
        "DejaVu Serif",
    ];

    /// DirectWrite and Core Text draw every weight of a variable font, and make a bold for a
    /// family that has none.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    pub fn whole(_: &'static str, _: bool, _: &App) -> bool {
        true
    }

    /// Whether the family has a bold of its own, and an italic if `italic`. GPUI's text system
    /// here takes a variable font for one face of one weight and makes neither: a family that
    /// comes only as variable fonts (Cantarell on GNOME, Ubuntu Sans) would draw bold and italic
    /// text as regular. The last candidate is taken anyway when none is whole.
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    pub fn whole(family: &'static str, italic: bool, cx: &App) -> bool {
        let text = cx.text_system();
        // Built for this look only, at the start, for the first few candidates.
        let regular = text.resolve_font(&gpui::font(family));
        regular != text.resolve_font(&gpui::font(family).bold())
            && (!italic || regular != text.resolve_font(&gpui::font(family).italic()))
    }
}

/// The UI, mono and math families to use on this machine. Text wants a bold and an italic; code
/// a bold (many mono families have no italic, and code is rarely emphasized); a formula a serif
/// with the signs of mathematics, its italic made by the system where it has none.
pub(crate) fn resolve(cx: &App) -> (SharedString, SharedString, SharedString) {
    // Every family's name, as the text system lists them: once, at the start.
    let names = cx.text_system().all_font_names();
    let installed = names.as_slice();
    // Installed and whole, or virtual (`.SystemUIFont`). It only borrows: a copy for each pick.
    let usable = |italic: bool| {
        move |family: &'static str| {
            family.starts_with('.')
                || (installed.iter().any(|name| name == family)
                    && platform::whole(family, italic, cx))
        }
    };
    (
        pick(platform::UI, usable(true)).into(),
        pick(platform::MONO, usable(false)).into(),
        pick(platform::MATH, usable(false)).into(),
    )
}

/// The first usable candidate, else the last one.
fn pick(candidates: &[&'static str], usable: impl Fn(&'static str) -> bool) -> &'static str {
    candidates
        .iter()
        .copied()
        .find(|family| usable(family))
        .or_else(|| candidates.last().copied())
        .unwrap_or(".SystemUIFont")
}

#[cfg(test)]
mod tests {
    use super::pick;

    #[test]
    fn picks_the_first_usable_candidate() {
        let usable = ["Consolas", "Cascadia Mono"];
        assert_eq!(
            pick(&["Cascadia Code", "Cascadia Mono", "Consolas"], |f| usable
                .contains(&f)),
            "Cascadia Mono"
        );
    }

    #[test]
    fn falls_back_to_the_last_candidate() {
        assert_eq!(pick(&["A", "B"], |_| false), "B");
    }
}
