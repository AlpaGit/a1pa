//! The interface's language: the system's by default, the user's choice in the settings
//! otherwise (docs/DECISIONS.md). Each front end (the window, the terminal) writes its texts
//! with [`texts!`]: one function per text, answering in the language of the moment. The prompts
//! sent to models never change language (docs/MEMORY.md §10).

use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

/// A language the interface speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Fr,
    En,
}

/// What the user picked in the settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LanguageChoice {
    /// The system's language (French when the system speaks French, English otherwise).
    #[default]
    System,
    French,
    English,
}

static CURRENT: AtomicU8 = AtomicU8::new(LANG_EN);
const LANG_FR: u8 = 0;
const LANG_EN: u8 = 1;

thread_local! {
    /// Tests only (`tests_here`): the language of the texts this thread writes, over the
    /// process's, so tests that draw in both languages run side by side instead of in turn.
    /// Not behind `cfg(test)`: a front end's tests build the engine without it, and the engine's
    /// own texts must follow the test's language too (a feature would be a second feature set,
    /// AGENTS.md §5). A constant `Cell` read: a few loads per text.
    static HERE: std::cell::Cell<Option<Lang>> = const { std::cell::Cell::new(None) };
}

/// The language the texts answer in now.
pub fn current() -> Lang {
    if let Some(lang) = HERE.with(std::cell::Cell::get) {
        return lang;
    }
    match CURRENT.load(Ordering::Relaxed) {
        LANG_FR => Lang::Fr,
        _ => Lang::En,
    }
}

/// Tests only: the texts this thread writes answer in `lang` from now on, whatever the
/// process's (None: the process's again); answers what this thread said before, to put it back.
/// This thread only: a runtime's workers keep the process's.
#[doc(hidden)]
pub fn tests_here(lang: Option<Lang>) -> Option<Lang> {
    HERE.with(|h| h.replace(lang))
}

/// From now on, the texts answer in `lang` (the front end draws again). On a test's thread
/// that set its own language (`tests_here`), on that thread only: the tests beside it keep
/// theirs.
pub fn set(lang: Lang) {
    if HERE.with(|h| h.get().is_some()) {
        HERE.with(|h| h.set(Some(lang)));
        return;
    }
    let v = match lang {
        Lang::Fr => LANG_FR,
        Lang::En => LANG_EN,
    };
    CURRENT.store(v, Ordering::Relaxed);
}

/// The language a choice means on this machine.
pub fn resolve(choice: LanguageChoice) -> Lang {
    match choice {
        LanguageChoice::System => system(),
        LanguageChoice::French => Lang::Fr,
        LanguageChoice::English => Lang::En,
    }
}

/// The system's language, from its tag ("fr-FR", "fr_CA.UTF-8", "en-US"…).
pub fn system() -> Lang {
    platform::tag().map_or(Lang::En, |tag| from_tag(&tag))
}

/// French for any French tag, English for everything else (the only two the interface speaks).
pub fn from_tag(tag: &str) -> Lang {
    if tag.trim().to_ascii_lowercase().starts_with("fr") {
        Lang::Fr
    } else {
        Lang::En
    }
}

/// One function per text, in each language:
///
/// ```ignore
/// texts! {
///     /// The main button.
///     send { fr: "Envoyer", en: "Send" }
/// }
/// ```
///
/// Under test, `ALL` lists every text by name, so a test can check that both languages carry
/// the same placeholders.
#[macro_export]
macro_rules! texts {
    ($($(#[$meta:meta])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
        $(
            $(#[$meta])*
            pub fn $name() -> &'static str {
                match $crate::lang::current() {
                    $crate::lang::Lang::Fr => $fr,
                    $crate::lang::Lang::En => $en,
                }
            }
        )*
        /// Every text by name, in French and in English.
        #[cfg(test)]
        pub(crate) const ALL: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

#[cfg(windows)]
mod platform {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }

    /// The display language Windows shows its own interface in.
    pub fn tag() -> Option<String> {
        // SAFETY: the function takes no argument and only reads the user's setting.
        let id = unsafe { GetUserDefaultUILanguage() };
        // The primary language is the low 10 bits; 0x0c is French, 0x09 English.
        Some(match id & 0x3ff {
            0x0c => "fr".to_string(),
            0x09 => "en".to_string(),
            _ => "other".to_string(),
        })
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::{CStr, c_char, c_void};

    type CfRef = *const c_void;
    const UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFLocaleCopyPreferredLanguages() -> CfRef;
        fn CFArrayGetCount(array: CfRef) -> isize;
        fn CFArrayGetValueAtIndex(array: CfRef, index: isize) -> CfRef;
        fn CFStringGetCString(string: CfRef, buffer: *mut c_char, size: isize, encoding: u32)
        -> u8;
        fn CFRelease(object: CfRef);
    }

    /// The first of the user's preferred languages ("fr-FR").
    pub fn tag() -> Option<String> {
        // SAFETY: the array is a new reference we own and release once read; its first value
        // is a CFString it keeps alive meanwhile; the buffer is ours, its size given, and
        // CFStringGetCString writes a NUL-terminated string within it or returns 0.
        unsafe {
            let langs = CFLocaleCopyPreferredLanguages();
            if langs.is_null() {
                return env_tag();
            }
            let mut out = None;
            if CFArrayGetCount(langs) > 0 {
                let first = CFArrayGetValueAtIndex(langs, 0);
                let mut buf = [0 as c_char; 64];
                if !first.is_null()
                    && CFStringGetCString(first, buf.as_mut_ptr(), buf.len() as isize, UTF8) != 0
                {
                    out = Some(CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned());
                }
            }
            CFRelease(langs);
            out.or_else(env_tag)
        }
    }

    fn env_tag() -> Option<String> {
        super::env_tag()
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    pub fn tag() -> Option<String> {
        super::env_tag()
    }
}

/// The locale the environment gives (Linux, and macOS run from a terminal).
#[cfg_attr(windows, allow(dead_code))]
fn env_tag() -> Option<String> {
    tag_in(|k| std::env::var(k).ok())
}

/// The language in variables `var` reads, in gettext's order: `LANGUAGE` first (its first entry),
/// unless the locale (`LC_ALL`, else `LC_MESSAGES`, else `LANG`) is the plain C one; then that
/// locale. A locale set to C or POSIX says no language.
#[cfg_attr(windows, allow(dead_code))]
fn tag_in(var: impl Fn(&str) -> Option<String>) -> Option<String> {
    let set = |k: &str| var(k).filter(|v| !v.is_empty());
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set);
    let plain = locale.as_deref().is_some_and(|v| v == "C" || v == "POSIX");
    if plain {
        return None;
    }
    // Owned: the first entry of the list, out of the variable read.
    let first =
        set("LANGUAGE").and_then(|l| l.split(':').find(|t| !t.is_empty()).map(str::to_string));
    first.or(locale)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `LANGUAGE` comes before the locale, as gettext reads them, unless the locale is C.
    #[test]
    fn the_environment_is_read_in_gettexts_order() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(name, _)| *name == k)
                    .map(|(_, v)| v.to_string())
            }
        };
        let both = env(&[("LANG", "en_US.UTF-8"), ("LANGUAGE", "fr:en")]);
        assert_eq!(tag_in(both).as_deref(), Some("fr"));
        let plain = env(&[("LC_ALL", "C"), ("LANGUAGE", "fr")]);
        assert_eq!(tag_in(plain), None);
        let locale = env(&[("LC_MESSAGES", "fr_FR.UTF-8"), ("LANG", "en_US")]);
        assert_eq!(tag_in(locale).as_deref(), Some("fr_FR.UTF-8"));
    }

    #[test]
    fn french_tags_are_french_and_the_rest_english() {
        for tag in ["fr", "fr-FR", "fr_CA.UTF-8", "FR-be"] {
            assert_eq!(from_tag(tag), Lang::Fr, "{tag}");
        }
        for tag in ["en-US", "de-DE", "", "C", "other"] {
            assert_eq!(from_tag(tag), Lang::En, "{tag}");
        }
        assert_eq!(resolve(LanguageChoice::French), Lang::Fr);
        assert_eq!(resolve(LanguageChoice::English), Lang::En);
    }
}
