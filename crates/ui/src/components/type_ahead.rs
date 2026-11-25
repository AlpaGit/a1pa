//! Type-ahead in a menu or a dropdown driven from the keyboard, as on Windows: a letter typed
//! takes the highlight to the next row that begins with it.

/// Where a letter typed in an open menu takes the highlight: the next row after `from` (round
/// the end) whose label begins with it, case and accents aside (`e` finds "Épingler"). `len`
/// rows; `label` gives a row's label, None for one the highlight does not stop at. The label's
/// first letter or digit counts (a quote before it does not).
pub fn typed_to<'a>(
    len: usize,
    from: Option<usize>,
    typed: char,
    label: impl Fn(usize) -> Option<&'a str>,
) -> Option<usize> {
    let want = letter(typed)?;
    let start = from.map_or(0, |k| k + 1);
    (0..len).map(|i| (start + i) % len).find(|&k| {
        label(k)
            .and_then(|l| l.chars().find(|c| c.is_alphanumeric()))
            .and_then(letter)
            .is_some_and(|c| c == want)
    })
}

/// A letter or digit as type-ahead compares it: lower case, without its accent.
fn letter(c: char) -> Option<char> {
    if !c.is_alphanumeric() {
        return None;
    }
    let lower = c.to_lowercase().next()?;
    Some(match lower {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'æ' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'œ' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        other => other,
    })
}

/// The letter a key typed in an open menu, if it types one: no Cmd, Ctrl or Alt held (Shift
/// may be), and a single letter or digit.
pub fn typed_letter(keystroke: &gpui::Keystroke) -> Option<char> {
    let m = &keystroke.modifiers;
    if m.control || m.alt || m.platform || m.function {
        return None;
    }
    let text = keystroke.key_char.as_deref().unwrap_or(&keystroke.key);
    let mut chars = text.chars();
    let c = chars.next()?;
    (chars.next().is_none() && c.is_alphanumeric()).then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: [Option<&str>; 6] = [
        Some("Épingler"),
        None,
        Some("Exporter"),
        Some("\u{ab} Renommer \u{bb}"),
        Some("Supprimer"),
        Some("éditer"),
    ];

    fn to(from: Option<usize>, typed: char) -> Option<usize> {
        typed_to(ROWS.len(), from, typed, |k| ROWS[k])
    }

    /// A letter goes to the next row that begins with it, round the end, case and accents aside;
    /// a row the highlight does not stop at is passed, a letter no row begins with goes nowhere.
    #[test]
    fn a_letter_goes_to_the_next_item_that_begins_with_it() {
        assert_eq!(to(None, 'e'), Some(0));
        assert_eq!(to(Some(0), 'E'), Some(2));
        assert_eq!(to(Some(2), 'e'), Some(5));
        assert_eq!(to(Some(5), 'é'), Some(0), "round the end");
        assert_eq!(to(Some(0), 'r'), Some(3), "past the quote before the word");
        assert_eq!(to(Some(4), 's'), Some(4), "the only one stays");
        assert_eq!(to(Some(0), 'z'), None);
        assert_eq!(to(Some(0), '-'), None);
    }

    /// A letter typed alone or with Shift counts; with Ctrl or Alt, or a named key, it does not.
    #[test]
    fn only_a_letter_typed_counts() {
        let key = |k: &str| gpui::Keystroke::parse(k).expect("a keystroke");
        assert_eq!(typed_letter(&key("a")), Some('a'));
        assert_eq!(typed_letter(&key("ctrl-a")), None);
        assert_eq!(typed_letter(&key("alt-a")), None);
        assert_eq!(typed_letter(&key("f3")), None);
        assert_eq!(typed_letter(&key("space")), None);
    }
}
