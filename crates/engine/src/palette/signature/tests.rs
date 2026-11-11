use super::*;
use crate::palette::{DARK, LIGHT};

fn hue_distance(a: Rgba, b: Rgba) -> f32 {
    let d = (hsl(a).0 - hsl(b).0).abs();
    d.min(360.0 - d)
}

/// Every preset stands out by 3:1 from every surface it is drawn on, dark and light, as it is
/// (fitting leaves it alone).
#[test]
fn every_preset_stands_out_from_its_surfaces() {
    for p in Preset::ALL {
        let (dark, light) = p.values();
        for (color, palette, is_dark) in [(dark, &DARK, true), (light, &LIGHT, false)] {
            for s in surfaces(palette) {
                let c = contrast(color, s);
                assert!(c >= MIN_CONTRAST, "{p:?} dark {is_dark}: {c:.2} on {s:?}");
            }
            assert_eq!(fit(color, &surfaces(palette), is_dark), color, "{p:?}");
            assert_eq!(Signature::Preset(p).color(is_dark), Some(color));
        }
    }
}

/// The red never reads as the error: a crimson, its hue on the other side of the error's red
/// (a plain red, or a coral leaning toward orange), and clearly deeper than it on both palettes.
#[test]
fn the_red_is_not_the_error() {
    let (dark, light) = Preset::Red.values();
    for (red, danger) in [(dark, DARK.danger), (light, LIGHT.danger)] {
        assert!(hue_distance(red, danger) >= 10.0, "{red:?} near {danger:?}");
        assert!(hsl(red).0 > 340.0 && hsl(danger).0 < 20.0);
        assert!(hsl(red).2 + 0.1 < hsl(danger).2, "{red:?}: deeper");
    }
}

/// Surfaces of middle lightness, where neither end reaches 3:1 one way: the other way is
/// tried, and else the end that stands out most is taken.
#[test]
fn fitting_finds_room_on_middle_surfaces() {
    for gray in [0x777777, 0x8a8a8a, 0x6a6a6a] {
        let under = [opaque(gray)];
        for dark in [true, false] {
            let red = Signature::default()
                .color_on(dark, &under)
                .expect("a color");
            let best = contrast(opaque(0xffffff), under[0]).max(contrast(opaque(0), under[0]));
            let got = contrast(red, under[0]);
            assert!(
                got >= MIN_CONTRAST.min(best) - 0.01,
                "{gray:06x} dark {dark}: {got:.2}"
            );
        }
    }
}

/// A color of the user's own keeps its hue and moves its lightness only as far as it takes.
#[test]
fn a_color_of_ones_own_is_fitted_to_each_palette() {
    for (rgb, dark) in [
        (0x000080, true),  // navy on near-black: raised
        (0x3a0a0a, true),  // a dark maroon: raised
        (0xffff00, false), // yellow on white: deepened
        (0x7fffd4, false), // aquamarine on white: deepened
    ] {
        let palette = if dark { &DARK } else { &LIGHT };
        let under = surfaces(palette);
        let own = Signature::Own(rgb).color(dark).expect("a color");
        let given = opaque(rgb);
        assert!(under.iter().all(|s| contrast(own, *s) >= MIN_CONTRAST));
        assert!(hue_distance(own, given) < 3.0, "{rgb:06x}: hue kept");
        if dark {
            assert!(luminance(own) > luminance(given));
        } else {
            assert!(luminance(own) < luminance(given));
        }
        // As little as it takes: a step back stands out no more.
        let (h, s, l) = hsl(own);
        let back = from_hsl(h, s, if dark { l - 0.02 } else { l + 0.02 });
        assert!(under.iter().any(|u| contrast(back, *u) < MIN_CONTRAST));
    }
    // A color that stands out already is left as it is.
    assert_eq!(Signature::Own(0x4c8dff).color(true), Some(opaque(0x4c8dff)));
    // On a terminal's own surfaces too.
    let terminal = [opaque(0x282c34)];
    let red = Signature::default()
        .color_on(true, &terminal)
        .expect("a color");
    assert!(contrast(red, terminal[0]) >= MIN_CONTRAST);
    assert_eq!(Signature::Off.color_on(true, &terminal), None);
}

#[test]
fn the_files_value_reads_and_writes_back() {
    for p in Preset::ALL {
        assert_eq!(Signature::parse(p.key()), Signature::Preset(p));
        assert_eq!(Signature::Preset(p).key(), p.key());
    }
    assert_eq!(Signature::parse("none"), Signature::Off);
    assert_eq!(Signature::parse(" Teal "), Signature::Preset(Preset::Teal));
    assert_eq!(Signature::parse("#AbCdEf"), Signature::Own(0xabcdef));
    assert_eq!(Signature::Own(0xabcdef).key(), "#abcdef");
    assert_eq!(Signature::parse("f0a"), Signature::Own(0xff00aa));
    assert_eq!(parse_hex("#12345"), None);
    assert_eq!(parse_hex("#ggg"), None);
    // What a newer version wrote is kept as it is, and drawn as the default.
    let later = Signature::parse("aurora");
    assert_eq!(
        later,
        Signature::Other(toml::Value::String("aurora".into()))
    );
    assert_eq!(later.key(), "aurora");
    assert_eq!(later.color(true), Signature::default().color(true));
    assert_eq!(later.label(), Signature::default().label());
    assert_eq!(Signature::Off.color(false), None);
    // Through the host's wire (JSON) as well.
    for s in [
        Signature::Preset(Preset::Blue),
        Signature::Own(0x123456),
        Signature::Off,
        later,
    ] {
        let wire = serde_json::to_string(&s).unwrap();
        assert_eq!(
            serde_json::from_str::<Signature>(&wire).unwrap(),
            s,
            "{wire}"
        );
    }
}

/// Both languages say every name (the repository's own test keeps out the banned separator).
#[test]
fn the_names_are_in_both_languages() {
    for (name, fr, en) in names::ALL {
        assert!(!fr.is_empty() && !en.is_empty(), "{name}");
    }
}
