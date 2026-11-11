//! What a TeX command stands for in a formula: the character the model asked for, and how it
//! spaces with its neighbours. The characters are the formula's own (an arrow in `x \to 0`, a dot
//! in `a \cdot b`), drawn as the model wrote them: they are spelled here as escapes, one table,
//! listed in `tools/sweep.ps1`.

use super::Class;

/// A command that stands for one character (or a few, drawn as one).
pub(super) fn symbol(name: &str) -> Option<(&'static str, Class)> {
    use Class::*;
    let found = match name {
        // Greek, small: italic like any variable.
        "alpha" => ("\u{3B1}", Var),
        "beta" => ("\u{3B2}", Var),
        "gamma" => ("\u{3B3}", Var),
        "delta" => ("\u{3B4}", Var),
        "epsilon" => ("\u{3F5}", Var),
        "varepsilon" => ("\u{3B5}", Var),
        "zeta" => ("\u{3B6}", Var),
        "eta" => ("\u{3B7}", Var),
        "theta" => ("\u{3B8}", Var),
        "vartheta" => ("\u{3D1}", Var),
        "iota" => ("\u{3B9}", Var),
        "kappa" => ("\u{3BA}", Var),
        "lambda" => ("\u{3BB}", Var),
        "mu" => ("\u{3BC}", Var),
        "nu" => ("\u{3BD}", Var),
        "xi" => ("\u{3BE}", Var),
        "omicron" => ("\u{3BF}", Var),
        "pi" => ("\u{3C0}", Var),
        "varpi" => ("\u{3D6}", Var),
        "rho" => ("\u{3C1}", Var),
        "varrho" => ("\u{3F1}", Var),
        "sigma" => ("\u{3C3}", Var),
        "varsigma" => ("\u{3C2}", Var),
        "tau" => ("\u{3C4}", Var),
        "upsilon" => ("\u{3C5}", Var),
        "phi" => ("\u{3D5}", Var),
        "varphi" => ("\u{3C6}", Var),
        "chi" => ("\u{3C7}", Var),
        "psi" => ("\u{3C8}", Var),
        "omega" => ("\u{3C9}", Var),
        // Greek, capital: upright, as TeX draws them.
        "Gamma" => ("\u{393}", Ord),
        "Delta" => ("\u{394}", Ord),
        "Theta" => ("\u{398}", Ord),
        "Lambda" => ("\u{39B}", Ord),
        "Xi" => ("\u{39E}", Ord),
        "Pi" => ("\u{3A0}", Ord),
        "Sigma" => ("\u{3A3}", Ord),
        "Upsilon" => ("\u{3A5}", Ord),
        "Phi" => ("\u{3A6}", Ord),
        "Psi" => ("\u{3A8}", Ord),
        "Omega" => ("\u{3A9}", Ord),
        // Letters and signs that stand alone.
        "infty" => ("\u{221E}", Ord),
        "partial" => ("\u{2202}", Ord),
        "nabla" => ("\u{2207}", Ord),
        "hbar" | "hslash" => ("\u{210F}", Ord),
        "ell" => ("\u{2113}", Ord),
        "Re" => ("\u{211C}", Ord),
        "Im" => ("\u{2111}", Ord),
        "aleph" => ("\u{2135}", Ord),
        "wp" => ("\u{2118}", Ord),
        "emptyset" | "varnothing" => ("\u{2205}", Ord),
        "forall" => ("\u{2200}", Ord),
        "exists" => ("\u{2203}", Ord),
        "nexists" => ("\u{2204}", Ord),
        "neg" | "lnot" => ("\u{AC}", Ord),
        "angle" => ("\u{2220}", Ord),
        "triangle" => ("\u{25B3}", Ord),
        "prime" => ("\u{2032}", Ord),
        "degree" => ("\u{B0}", Ord),
        "top" => ("\u{22A4}", Ord),
        "bot" => ("\u{22A5}", Ord),
        "dagger" => ("\u{2020}", Ord),
        "ddagger" => ("\u{2021}", Ord),
        "S" => ("\u{A7}", Ord),
        "P" => ("\u{B6}", Ord),
        "ldots" | "dots" | "dotsc" | "dotso" => ("\u{2026}", Inner),
        "cdots" | "dotsb" | "dotsm" => ("\u{22EF}", Inner),
        "vdots" => ("\u{22EE}", Ord),
        "ddots" => ("\u{22F1}", Inner),
        "backslash" => ("\\", Ord),
        "|" | "Vert" => ("\u{2016}", Ord),
        "vert" => ("|", Ord),
        "#" => ("#", Ord),
        "%" => ("%", Ord),
        "$" => ("$", Ord),
        "&" => ("&", Ord),
        "_" => ("_", Ord),
        "{" | "lbrace" => ("{", Open),
        "}" | "rbrace" => ("}", Close),
        "langle" => ("\u{27E8}", Open),
        "rangle" => ("\u{27E9}", Close),
        "lfloor" => ("\u{230A}", Open),
        "rfloor" => ("\u{230B}", Close),
        "lceil" => ("\u{2308}", Open),
        "rceil" => ("\u{2309}", Close),
        "lvert" => ("|", Open),
        "rvert" => ("|", Close),
        "lVert" => ("\u{2016}", Open),
        "rVert" => ("\u{2016}", Close),
        // Binary operators.
        "pm" => ("\u{B1}", Bin),
        "mp" => ("\u{2213}", Bin),
        "times" => ("\u{D7}", Bin),
        "div" => ("\u{F7}", Bin),
        "cdot" => ("\u{22C5}", Bin),
        "ast" => ("\u{2217}", Bin),
        "star" => ("\u{22C6}", Bin),
        "circ" => ("\u{2218}", Bin),
        "bullet" => ("\u{2219}", Bin),
        "oplus" => ("\u{2295}", Bin),
        "ominus" => ("\u{2296}", Bin),
        "otimes" => ("\u{2297}", Bin),
        "oslash" => ("\u{2298}", Bin),
        "odot" => ("\u{2299}", Bin),
        "cup" => ("\u{222A}", Bin),
        "cap" => ("\u{2229}", Bin),
        "sqcup" => ("\u{2294}", Bin),
        "sqcap" => ("\u{2293}", Bin),
        "vee" | "lor" => ("\u{2228}", Bin),
        "wedge" | "land" => ("\u{2227}", Bin),
        "setminus" => ("\u{2216}", Bin),
        "wr" => ("\u{2240}", Bin),
        "bmod" | "mod" => ("mod", Bin),
        "intercal" => ("\u{22BA}", Bin),
        // Relations.
        "leq" | "le" => ("\u{2264}", Rel),
        "geq" | "ge" => ("\u{2265}", Rel),
        "neq" | "ne" => ("\u{2260}", Rel),
        "leqslant" => ("\u{2A7D}", Rel),
        "geqslant" => ("\u{2A7E}", Rel),
        "approx" => ("\u{2248}", Rel),
        "equiv" => ("\u{2261}", Rel),
        "sim" => ("\u{223C}", Rel),
        "simeq" => ("\u{2243}", Rel),
        "cong" => ("\u{2245}", Rel),
        "propto" => ("\u{221D}", Rel),
        "ll" => ("\u{226A}", Rel),
        "gg" => ("\u{226B}", Rel),
        "lesssim" => ("\u{2272}", Rel),
        "gtrsim" => ("\u{2273}", Rel),
        "prec" => ("\u{227A}", Rel),
        "succ" => ("\u{227B}", Rel),
        "preceq" => ("\u{2AAF}", Rel),
        "succeq" => ("\u{2AB0}", Rel),
        "subset" => ("\u{2282}", Rel),
        "supset" => ("\u{2283}", Rel),
        "subseteq" => ("\u{2286}", Rel),
        "supseteq" => ("\u{2287}", Rel),
        "nsubseteq" => ("\u{2288}", Rel),
        "in" => ("\u{2208}", Rel),
        "notin" => ("\u{2209}", Rel),
        "ni" | "owns" => ("\u{220B}", Rel),
        "mid" => ("\u{2223}", Rel),
        "nmid" => ("\u{2224}", Rel),
        "parallel" => ("\u{2225}", Rel),
        "perp" => ("\u{22A5}", Rel),
        "vdash" => ("\u{22A2}", Rel),
        "dashv" => ("\u{22A3}", Rel),
        "models" => ("\u{22A8}", Rel),
        "doteq" => ("\u{2250}", Rel),
        "asymp" => ("\u{224D}", Rel),
        "coloneqq" => ("\u{2254}", Rel),
        "to" | "rightarrow" => ("\u{2192}", Rel),
        "gets" | "leftarrow" => ("\u{2190}", Rel),
        "leftrightarrow" => ("\u{2194}", Rel),
        "Rightarrow" => ("\u{21D2}", Rel),
        "Leftarrow" => ("\u{21D0}", Rel),
        "Leftrightarrow" => ("\u{21D4}", Rel),
        "implies" | "Longrightarrow" => ("\u{27F9}", Rel),
        "impliedby" | "Longleftarrow" => ("\u{27F8}", Rel),
        "iff" | "Longleftrightarrow" => ("\u{27FA}", Rel),
        "longrightarrow" => ("\u{27F6}", Rel),
        "longleftarrow" => ("\u{27F5}", Rel),
        "longleftrightarrow" => ("\u{27F7}", Rel),
        "mapsto" => ("\u{21A6}", Rel),
        "longmapsto" => ("\u{27FC}", Rel),
        "uparrow" => ("\u{2191}", Rel),
        "downarrow" => ("\u{2193}", Rel),
        "updownarrow" => ("\u{2195}", Rel),
        "Uparrow" => ("\u{21D1}", Rel),
        "Downarrow" => ("\u{21D3}", Rel),
        "nearrow" => ("\u{2197}", Rel),
        "searrow" => ("\u{2198}", Rel),
        "swarrow" => ("\u{2199}", Rel),
        "nwarrow" => ("\u{2196}", Rel),
        "hookrightarrow" => ("\u{21AA}", Rel),
        "hookleftarrow" => ("\u{21A9}", Rel),
        "rightleftharpoons" => ("\u{21CC}", Rel),
        "leadsto" => ("\u{21DD}", Rel),
        "colon" => (":", Punct),
        "lt" => ("<", Rel),
        "gt" => (">", Rel),
        "therefore" => ("\u{2234}", Rel),
        "because" => ("\u{2235}", Rel),
        _ => return None,
    };
    Some(found)
}

/// A big operator: its character, and whether its limits go above and below it in a display
/// (an integral keeps them at its side).
pub(super) fn big_operator(name: &str) -> Option<(&'static str, bool)> {
    let found = match name {
        "sum" => ("\u{2211}", true),
        "prod" => ("\u{220F}", true),
        "coprod" => ("\u{2210}", true),
        "bigcup" => ("\u{22C3}", true),
        "bigcap" => ("\u{22C2}", true),
        "bigvee" => ("\u{22C1}", true),
        "bigwedge" => ("\u{22C0}", true),
        "bigoplus" => ("\u{2A01}", true),
        "bigotimes" => ("\u{2A02}", true),
        "bigodot" => ("\u{2A00}", true),
        "bigsqcup" => ("\u{2A06}", true),
        "int" => ("\u{222B}", false),
        "iint" => ("\u{222C}", false),
        "iiint" => ("\u{222D}", false),
        "oint" => ("\u{222E}", false),
        _ => return None,
    };
    Some(found)
}

/// A function's name, set upright; whether its limits go under it in a display (`lim`).
pub(super) fn function(name: &str) -> Option<bool> {
    let limits = match name {
        "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos" | "arctan" | "sinh"
        | "cosh" | "tanh" | "coth" | "log" | "ln" | "lg" | "exp" | "dim" | "ker" | "hom"
        | "arg" | "deg" => false,
        "lim" | "liminf" | "limsup" | "min" | "max" | "sup" | "inf" | "det" | "Pr" | "gcd"
        | "argmin" | "argmax" => true,
        _ => return None,
    };
    Some(limits)
}

/// How a function's name reads (`liminf` as "lim inf").
pub(super) fn function_text(name: &str) -> &str {
    match name {
        "liminf" => "lim inf",
        "limsup" => "lim sup",
        "argmin" => "arg min",
        "argmax" => "arg max",
        other => other,
    }
}

/// An accent over a part of a formula.
pub(super) fn accent(name: &str) -> Option<super::Accent> {
    use super::Accent::*;
    let found = match name {
        "hat" | "widehat" => Mark("\u{2C6}"),
        "tilde" | "widetilde" => Mark("\u{2DC}"),
        "dot" => Mark("\u{2D9}"),
        "ddot" => Mark("\u{A8}"),
        "acute" => Mark("\u{B4}"),
        "grave" => Mark("`"),
        "breve" => Mark("\u{2D8}"),
        "check" => Mark("\u{2C7}"),
        "bar" | "overline" => Over,
        "underline" => Under,
        "vec" | "overrightarrow" => Arrow,
        _ => return None,
    };
    Some(found)
}

/// A letter in one of the alphabets of mathematics (`\mathbb{R}`, `\mathcal{L}`), where it has
/// one; the letter itself otherwise.
pub(super) fn alphabet(style: super::Alphabet, c: char) -> char {
    use super::Alphabet::*;
    let (base, holes): (u32, &[(char, char)]) = match style {
        DoubleStruck => (
            0x1D538,
            &[
                ('C', '\u{2102}'),
                ('H', '\u{210D}'),
                ('N', '\u{2115}'),
                ('P', '\u{2119}'),
                ('Q', '\u{211A}'),
                ('R', '\u{211D}'),
                ('Z', '\u{2124}'),
            ],
        ),
        Script => (
            0x1D49C,
            &[
                ('B', '\u{212C}'),
                ('E', '\u{2130}'),
                ('F', '\u{2131}'),
                ('H', '\u{210B}'),
                ('I', '\u{2110}'),
                ('L', '\u{2112}'),
                ('M', '\u{2133}'),
                ('R', '\u{211B}'),
            ],
        ),
        Fraktur => (
            0x1D504,
            &[
                ('C', '\u{212D}'),
                ('H', '\u{210C}'),
                ('I', '\u{2111}'),
                ('R', '\u{211C}'),
                ('Z', '\u{2128}'),
            ],
        ),
    };
    if let Some((_, hole)) = holes.iter().find(|(letter, _)| *letter == c) {
        return *hole;
    }
    if c.is_ascii_uppercase() {
        return char::from_u32(base + (c as u32 - 'A' as u32)).unwrap_or(c);
    }
    // Double-struck digits have their own block; the other alphabets keep small letters plain.
    if style == DoubleStruck && c.is_ascii_digit() {
        return char::from_u32(0x1D7D8 + (c as u32 - '0' as u32)).unwrap_or(c);
    }
    c
}

/// A delimiter after `\left`, `\right`, `\big` and the like.
pub(super) fn delimiter(token: &str) -> Option<super::Delim> {
    use super::Delim::*;
    let found = match token {
        "(" => Paren(true),
        ")" => Paren(false),
        "[" | "lbrack" => Bracket(true),
        "]" | "rbrack" => Bracket(false),
        "{" | "lbrace" => Brace(true),
        "}" | "rbrace" => Brace(false),
        "langle" | "<" => Angle(true),
        "rangle" | ">" => Angle(false),
        "lfloor" => Floor(true),
        "rfloor" => Floor(false),
        "lceil" => Ceil(true),
        "rceil" => Ceil(false),
        "|" | "vert" | "lvert" | "rvert" => Bar,
        "Vert" | "lVert" | "rVert" => DoubleBar,
        "/" => Slash,
        "." => Nothing,
        _ => return None,
    };
    Some(found)
}
