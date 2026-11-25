//! The phone's web app (docs/MOBILE.md §2): its files, built into the engine so that the version
//! a phone runs is always the PC's, and the ones the engine writes itself: the theme's tokens as
//! CSS custom properties (`theme.css`, from `palette`), the build and the texts in both
//! languages (`boot.js`), and the page, whose every script and stylesheet carries its hash
//! (`index.html`, Subresource Integrity).
//!
//! Together they are one bundle (`alpaa_relay::app`), the same bytes whoever serves it: the PC
//! on its local network, or the relay's host at `/app/<id>/` (docs/MOBILE.md §2.1). Its id
//! names this build's app; the pairing QR code and the `Phone` line carry it, and the phone
//! takes no other. What differs between users (the signature color) travels in the `Phone`
//! line, never in a file.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::sync::OnceLock;

use alpaa_relay::app;

use crate::palette::{self, Palette, Rgba, Signature};

/// A file as served: its media type, its bytes and its entity tag (from its hash).
pub struct WebFile {
    pub kind: &'static str,
    pub bytes: Cow<'static, [u8]>,
    pub tag: &'static str,
}

/// The app's own files, by name, as `crates/engine/web` holds them. `index.html` is the page's
/// template: the bundle adds the hashes to it.
const FILES: &[(&str, &[u8])] = &[
    ("index.html", include_bytes!("../../web/index.html")),
    ("look.js", include_bytes!("../../web/look.js")),
    ("app.css", include_bytes!("../../web/app.css")),
    (
        "nacl-fast.min.js",
        include_bytes!("../../web/nacl-fast.min.js"),
    ),
    ("crypto.js", include_bytes!("../../web/crypto.js")),
    ("stream.js", include_bytes!("../../web/stream.js")),
    ("sections.js", include_bytes!("../../web/sections.js")),
    ("link.js", include_bytes!("../../web/link.js")),
    ("app.js", include_bytes!("../../web/app.js")),
    ("state.js", include_bytes!("../../web/state.js")),
    ("drafts.js", include_bytes!("../../web/drafts.js")),
    ("store.js", include_bytes!("../../web/store.js")),
    ("ui.js", include_bytes!("../../web/ui.js")),
    ("md.js", include_bytes!("../../web/md.js")),
    ("list.js", include_bytes!("../../web/list.js")),
    ("thread.js", include_bytes!("../../web/thread.js")),
    ("waiting.js", include_bytes!("../../web/waiting.js")),
    ("sent.js", include_bytes!("../../web/sent.js")),
    ("slash.js", include_bytes!("../../web/slash.js")),
    ("fold.js", include_bytes!("../../web/fold.js")),
    ("mention.js", include_bytes!("../../web/mention.js")),
    (
        "mention-list.js",
        include_bytes!("../../web/mention-list.js"),
    ),
    ("composer.js", include_bytes!("../../web/composer.js")),
    ("sheet.js", include_bytes!("../../web/sheet.js")),
    ("panel.js", include_bytes!("../../web/panel.js")),
    ("context.js", include_bytes!("../../web/context.js")),
    ("add.js", include_bytes!("../../web/add.js")),
    ("browser.js", include_bytes!("../../web/browser.js")),
    (
        "browser-import.js",
        include_bytes!("../../web/browser-import.js"),
    ),
    ("bench.js", include_bytes!("../../web/bench.js")),
    ("copies.js", include_bytes!("../../web/copies.js")),
    ("goal.js", include_bytes!("../../web/goal.js")),
    ("track.js", include_bytes!("../../web/track.js")),
    ("wake.js", include_bytes!("../../web/wake.js")),
    ("jobs.js", include_bytes!("../../web/jobs.js")),
    ("todos.js", include_bytes!("../../web/todos.js")),
    ("worklists.js", include_bytes!("../../web/worklists.js")),
    ("scripts.js", include_bytes!("../../web/scripts.js")),
    ("decisions.js", include_bytes!("../../web/decisions.js")),
    ("usage.js", include_bytes!("../../web/usage.js")),
    ("ready.js", include_bytes!("../../web/ready.js")),
    ("python.js", include_bytes!("../../web/python.js")),
    (
        "subagent_limits.js",
        include_bytes!("../../web/subagent_limits.js"),
    ),
    (
        "subagent_limits.css",
        include_bytes!("../../web/subagent_limits.css"),
    ),
    ("hosted.js", include_bytes!("../../web/hosted.js")),
    ("sw.js", include_bytes!("../../web/sw.js")),
    ("bundle.js", include_bytes!("../../web/bundle.js")),
    (
        "manifest.webmanifest",
        include_bytes!("../../web/manifest.webmanifest"),
    ),
    // The logo (tools/logo.sh): the tab's, the manifest's, the launcher's own shape, iOS's.
    ("icon.svg", include_bytes!("../../web/icon.svg")),
    ("icon-192.png", include_bytes!("../../web/icon-192.png")),
    ("icon-512.png", include_bytes!("../../web/icon-512.png")),
    (
        "icon-maskable-512.png",
        include_bytes!("../../web/icon-maskable-512.png"),
    ),
    (
        "apple-touch-icon.png",
        include_bytes!("../../web/apple-touch-icon.png"),
    ),
];

/// This build's web app, made once.
pub struct Bundle {
    /// Its id (`alpaa_relay::app::bundle_id`): where the relay's host serves it, `/app/<id>/`.
    pub id: String,
    /// `bundle.txt`: each file and its hash.
    pub manifest: String,
    files: Vec<(&'static str, Cow<'static, [u8]>)>,
    /// Each file's tag, in `files`' order, and the manifest's.
    tags: Vec<String>,
    manifest_tag: String,
}

impl Bundle {
    /// The file at `path` (`/` is the page, `bundle.txt` the manifest), a query or a fragment
    /// ignored.
    pub fn get(&'static self, path: &str) -> Option<WebFile> {
        let path = path.split(['?', '#']).next().unwrap_or_default();
        let path = path.trim_start_matches('/');
        let path = if path.is_empty() { app::INDEX } else { path };
        if path == app::MANIFEST {
            return Some(WebFile {
                kind: "text/plain; charset=utf-8",
                bytes: Cow::Borrowed(self.manifest.as_bytes()),
                tag: &self.manifest_tag,
            });
        }
        let at = self.files.iter().position(|(n, _)| *n == path)?;
        let (name, bytes) = &self.files[at];
        Some(WebFile {
            kind: app::media_type(name)?,
            bytes: Cow::Borrowed(bytes.as_ref()),
            tag: &self.tags[at],
        })
    }

    /// Every file but the manifest, by name.
    pub fn files(&self) -> impl Iterator<Item = (&'static str, &[u8])> {
        self.files.iter().map(|(n, b)| (*n, b.as_ref()))
    }
}

/// This build's bundle (made at its first use, a few hundred KiB hashed once).
pub fn bundle() -> &'static Bundle {
    static BUNDLE: OnceLock<Bundle> = OnceLock::new();
    BUNDLE.get_or_init(make)
}

fn make() -> Bundle {
    // Every file once, kept for the engine's life; the generated ones owned.
    let mut files: Vec<(&'static str, Cow<'static, [u8]>)> = Vec::with_capacity(FILES.len() + 2);
    files.push(("theme.css", Cow::Owned(theme_css().into_bytes())));
    files.push(("boot.js", Cow::Owned(boot_js().into_bytes())));
    for (name, bytes) in FILES {
        if *name != app::INDEX {
            files.push((name, Cow::Borrowed(*bytes)));
        }
    }
    let page = page(&files);
    files.push((app::INDEX, Cow::Owned(page.into_bytes())));
    // INVARIANT: the names are this file's own, each a valid name with a media type, once
    // (`tests::the_bundle_is_whole_and_self_checked`).
    let manifest = app::manifest(files.iter().map(|(n, b)| (*n, b.as_ref()))).unwrap_or_default();
    let id = app::bundle_id(manifest.as_bytes());
    // A tag per file (two dozen), made once.
    let tags = files
        .iter()
        .map(|(_, b)| app::etag(&app::integrity(b)))
        .collect();
    let manifest_tag = app::etag(&app::integrity(manifest.as_bytes()));
    Bundle {
        id,
        manifest,
        files,
        tags,
        manifest_tag,
    }
}

/// The page from its template: each script and stylesheet it names gets its hash, so that the
/// browser refuses one that is not this bundle's, even on a first load (docs/MOBILE.md §2.1).
fn page(files: &[(&'static str, Cow<'static, [u8]>)]) -> String {
    let template = FILES
        .iter()
        .find(|(n, _)| *n == app::INDEX)
        .map(|(_, b)| String::from_utf8_lossy(b))
        .unwrap_or_default();
    // The page, rewritten once per engine.
    let mut out = template.into_owned();
    for (name, bytes) in files {
        if !(name.ends_with(".js") || name.ends_with(".css")) {
            continue;
        }
        let hash = app::integrity(bytes);
        for attr in ["src", "href"] {
            let from = format!("{attr}=\"{name}\"");
            let to = format!("{from} integrity=\"{hash}\"");
            out = out.replace(&from, &to);
        }
    }
    out
}

/// The signature color as the `Phone` line gives it, `[dark, light]`: `#rrggbb`, or
/// `transparent` when the user turned it off (the page draws nothing in its place).
pub fn signature_colors(signature: &Signature) -> [String; 2] {
    // Two short strings, once per connection of a phone (the line is serialized later).
    [true, false].map(|dark| match signature.color(dark) {
        Some(c) => format!("#{:06x}", c.0 >> 8),
        None => "transparent".to_string(),
    })
}

/// The theme's tokens (AGENTS.md §4): dark by default, light when the page says
/// `data-theme="light"`, or `"system"` with a light system. Colors from `palette`, kept equal
/// to the window's by the app's tests; sizes on the window's scale. The signature color is the
/// default one until the `Phone` line gives the user's (`--sig-dark`, `--sig-light`).
fn theme_css() -> String {
    let signature = Signature::default();
    // One buffer of about the stylesheet's size (3 KiB), written into once per engine.
    let mut css = String::with_capacity(4096);
    css.push_str(":root{color-scheme:dark;");
    colors(
        &mut css,
        &palette::DARK,
        ("sig-dark", signature.color(true)),
    );
    css.push_str(SIZES);
    css.push_str("}\n:root[data-theme=\"light\"]{color-scheme:light;");
    colors(
        &mut css,
        &palette::LIGHT,
        ("sig-light", signature.color(false)),
    );
    css.push_str(
        "}\n@media (prefers-color-scheme: light){:root[data-theme=\"system\"]{color-scheme:light;",
    );
    colors(
        &mut css,
        &palette::LIGHT,
        ("sig-light", signature.color(false)),
    );
    css.push_str("}}\n");
    css
}

/// Spacing (multiples of 4), radii, touch targets (44 px on a phone), the reading width and
/// the type scale (inputs at 16 px: phones zoom into smaller ones).
const SIZES: &str = "--s1:4px;--s2:8px;--s3:12px;--s4:16px;--s6:24px;--s8:32px;--s12:48px;--s16:64px;\
--radius-sm:6px;--radius-md:10px;--radius-lg:16px;--hit:44px;--reading:736px;\
--text-sm:13px;--text-ui:15px;--text-body:16px;--text-lg:20px;--line-body:1.6;\
--motion:160ms;\
--font-ui:system-ui,-apple-system,\"Segoe UI\",Roboto,\"Noto Sans\",sans-serif;\
--font-mono:ui-monospace,\"SF Mono\",\"Cascadia Code\",Menlo,Consolas,monospace;";

/// The palette's colors, then the signature: the user's (`var(--<user>)`, set by the page from
/// the `Phone` line) over the default one.
fn colors(css: &mut String, p: &Palette, (user, signature): (&str, Option<Rgba>)) {
    let named = [
        ("bg-app", p.bg_app),
        ("bg-sidebar", p.bg_sidebar),
        ("bg-surface", p.bg_surface),
        ("bg-raised", p.bg_raised),
        ("bg-hover", p.bg_hover),
        ("bg-active", p.bg_active),
        ("bg-pressed", p.bg_pressed),
        ("text", p.text),
        ("text-muted", p.text_muted),
        ("text-faint", p.text_faint),
        ("text-on-accent", p.text_on_accent),
        ("accent", p.accent),
        ("accent-hover", p.accent_hover),
        ("danger", p.danger),
        ("border", p.border),
        ("focus-ring", p.focus_ring),
        ("scrollbar-thumb", p.scrollbar_thumb),
        ("code-bg", p.code_bg),
        ("code-inline-bg", p.code_inline_bg),
        ("selection", p.selection),
        ("search-match", p.search_match),
        ("shadow", p.shadow),
        ("warning", p.warning),
        ("success", p.success),
        ("knob", p.knob),
        ("knob-edge", p.knob_edge),
    ];
    for (name, c) in named {
        color(css, name, c);
    }
    // The shades of a quantity (Analytics' year): nothing, then four steps of one hue.
    for (name, c) in ["heat-0", "heat-1", "heat-2", "heat-3", "heat-4"]
        .into_iter()
        .zip(p.heat)
    {
        color(css, name, c);
    }
    // The parts of an agent's time (Analytics), in `timing::Part::ALL`'s order.
    for (name, c) in ["part-0", "part-1", "part-2", "part-3", "part-4"]
        .into_iter()
        .zip(p.parts)
    {
        color(css, name, c);
    }
    // A short color, once per stylesheet.
    let fallback = signature.map_or_else(
        || "transparent".to_string(),
        |c| format!("#{:06x}", c.0 >> 8),
    );
    let _ = write!(css, "--signature:var(--{user},{fallback});");
    // The one text in the signature (the model panel's level) and the slider's fill: the text's
    // color when there is none (`--{user}-text`, set by the page with the user's color).
    let signed = signature.map_or_else(
        || "var(--text)".to_string(),
        |c| format!("#{:06x}", c.0 >> 8),
    );
    let _ = write!(css, "--signed:var(--{user}-text,{signed});");
}

/// `--name:#rrggbb;`, or `#rrggbbaa` for a translucent overlay, written in place.
fn color(css: &mut String, name: &str, c: Rgba) {
    let _ = match c.alpha() {
        0xff => write!(css, "--{name}:#{:06x};", c.0 >> 8),
        _ => write!(css, "--{name}:#{:08x};", c.0),
    };
}

/// The build a phone must match to speak with this engine (`host::BUILD`), and every text in
/// both languages (`texts`), as a script the page loads before its own.
fn boot_js() -> String {
    // The table as JSON objects, built once per engine.
    let mut fr = serde_json::Map::new();
    let mut en = serde_json::Map::new();
    // The phone's own texts, the quiet line a turn cut by a closing app shows as, the list's
    // words and the waiting line's verbs: the window's and the terminal's own words, never
    // written twice.
    let shared = crate::activity::said::CUT_LINES
        .iter()
        .chain(crate::sections::said::WORDS)
        .chain(crate::slash::said::WORDS)
        .chain(crate::plus::said::WORDS)
        .chain(crate::goal::said::WORDS)
        .chain(crate::subchats::said::WORDS)
        .chain(crate::subchats::track::WORDS)
        .chain(crate::subchats::track::agents::WORDS)
        .chain(crate::presets::WORDS)
        .chain(crate::wake::said::WORDS)
        .chain(crate::questions::said::WORDS)
        .chain(crate::approval::WORDS)
        .chain(crate::rooms::said::WORDS)
        .chain(crate::fresh::said::WORDS)
        .chain(crate::waiting::WORDS)
        .chain(&crate::waiting::VERBS);
    for (name, f, e) in super::texts::ALL.iter().chain(shared) {
        fr.insert((*name).into(), (*f).into());
        en.insert((*name).into(), (*e).into());
    }
    // The Usage and Analytics pages, their windows' names, the months and weekdays of the
    // year: the window's and the terminal's words too, under their module's name (their short
    // names would meet the phone's own).
    let named = [
        ("usage.", crate::usage::said::TEXTS),
        ("window.", crate::usage::said::WINDOWS),
        ("analytics.", crate::tally::said::TEXTS),
        ("analytics.", crate::tally::said::WORDS),
        ("timing.", crate::timing::said::TEXTS),
        ("context.", crate::context::said::TEXTS),
        ("jobs.", crate::jobs::said::WORDS),
        ("bang.", crate::bang::said::WORDS),
        ("todos.", crate::todos::said::WORDS),
        ("worklists.", crate::worklists::said::WORDS),
        ("copies.", crate::copies::said::WORDS),
        ("scripts.", crate::scripts::said::WORDS),
        ("cutover.", crate::cutover::said::WORDS),
        ("ready.", crate::ready::said::WORDS),
        ("browser.", crate::browser::said::WORDS),
        ("bench.", crate::bench::said::WORDS),
        ("subagents.", crate::subchats::limits::said::WORDS),
        ("python.", crate::python::said::WORDS),
        ("skills.", crate::skills::said::WORDS),
    ];
    for (prefix, table) in named {
        for (name, f, e) in table {
            // Owned: the key joins the module's name to the text's, once per engine.
            let key = format!("{prefix}{name}");
            fr.insert(key.clone(), (*f).into());
            en.insert(key, (*e).into());
        }
    }
    // The notes such a turn leaves, as the models read them: the page tells them by their
    // words (`resume::is_note`).
    let boot = serde_json::json!({
        "build": crate::host::BUILD,
        "texts": { "fr": fr, "en": en },
        // A fresh start's note too, by its head, what follows its title, and the title an
        // untitled conversation is named by (`fresh::read_note`).
        "notes": {
            "resumed": crate::resume::NOTE,
            "cut": crate::resume::CUT,
            "fresh": [crate::fresh::NOTE_HEAD, crate::fresh::NOTE_TAIL, crate::fresh::UNTITLED],
        },
        // The ready-made agents' own rule, effort and mode (`ready`).
        "ready": crate::ready::for_page(),
        // From this many quiet turns, an item held says so (`worklists::QUIET`).
        "worklist_quiet": crate::worklists::QUIET,
        // The memory's own tools, by name: steps that only opened it say so, the others say
        // how many calls they made (`activity::is_memory_tool`).
        "memory_tools": crate::tools::specs().into_iter().map(|s| s.name).collect::<Vec<_>>(),
        // The waiting line's verbs by name, in the order a turn draws them
        // (`waiting::verb_index`), and how long a turn runs to keep its duration.
        "verbs": crate::waiting::VERBS.iter().map(|(name, _, _)| *name).collect::<Vec<_>>(),
        "kept_after_ms": crate::waiting::KEPT_AFTER_MS,
        // The `/` commands, from the one registry (`slash`).
        "slash": crate::slash::for_page(),
        // The heads of the messages conversations send each other, and the reasons a failure's
        // report gives, as the page reads them (`subchats::said::read`).
        "subchat_heads": crate::subchats::said::HEADS
            .iter()
            .map(|(head, said)| (*head, crate::subchats::said::said_name(*said)))
            .collect::<Vec<_>>(),
        "subchat_reasons": crate::subchats::said::REASONS,
        // A review's report (`review`), as the page reads it: its head, the end of its model and
        // count, then how its findings are counted (none, one, the words after a number, below).
        "review_heads": [
            crate::subchats::prompt::REVIEWED,
            crate::subchats::prompt::REVIEWED_END,
            crate::subchats::prompt::NO_FINDINGS,
            crate::subchats::prompt::ONE_FINDING,
            crate::subchats::prompt::FINDINGS,
            crate::subchats::prompt::FINDINGS_BELOW,
        ],
        // A conversation's own wake-up, as the page reads it: its head, then its name, then
        // the words before its cadence, then those before its instruction.
        "wake_heads": [crate::wake::prompt::HEAD, crate::wake::prompt::DUE, crate::wake::prompt::INSTRUCTION],
        // A command the user ran with `!` (`bang::prompt`), as the page reads it: its head, what
        // parts the folder from its end, the four ends' words, then the words before its output
        // and those in its place; then the words of the line that says where a cut output is
        // kept whole.
        "shell_heads": [
            crate::bang::prompt::HEAD, crate::bang::prompt::AFTER_DIR, crate::bang::prompt::EXITED,
            crate::bang::prompt::NO_CODE, crate::bang::prompt::STOPPED, crate::bang::prompt::UNSTARTED,
            crate::bang::prompt::OUTPUT, crate::bang::prompt::NOTHING, crate::bang::prompt::WHOLE,
            crate::files::KEPT_AT, crate::bang::prompt::PART, crate::bang::prompt::ENDS,
            crate::bang::prompt::LEFT_OUT
        ],
        // The user's message that carried their answers to the agent's questions, as the page
        // reads it: its head, the head of their own words, the head of a changed answer's note,
        // the head of the "Continue" chip's message, and what stands for a secret's answer.
        "answer_heads": [
            crate::questions::prompt::ANSWERS,
            crate::questions::prompt::OWN,
            crate::questions::prompt::CHANGED.split("{was}").next().unwrap_or_default(),
            crate::questions::prompt::GO_ON,
            crate::questions::prompt::SECRET,
        ],
    });
    format!("self.A1PA_BOOT={boot};\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(path: &str) -> String {
        String::from_utf8(bundle().get(path).unwrap().bytes.into_owned()).unwrap()
    }

    #[test]
    fn the_page_and_the_generated_files_are_served() {
        let b = bundle();
        let page = b.get("/").expect("the page");
        assert_eq!(page.kind, "text/html; charset=utf-8");
        assert!(b.get("/index.html?x=1").is_some());
        assert!(b.get("/nothing.js").is_none());
        let css = text("/theme.css");
        // Dark first and by default, translucent overlays kept translucent, the user's
        // signature over the default one.
        assert!(css.starts_with(":root{color-scheme:dark;--bg-app:#0a0a0a;"));
        assert!(css.contains("--bg-hover:#ffffff0d;"));
        assert!(css.contains("--signature:var(--sig-dark,#f0609e);"));
        assert!(css.contains("--signature:var(--sig-light,#"));
        assert!(css.contains("--signed:var(--sig-dark-text,#f0609e);"));
        assert_eq!(signature_colors(&Signature::default())[0], "#f0609e");
        assert_eq!(
            signature_colors(&Signature::Off),
            ["transparent", "transparent"]
        );
        let boot = text("boot.js");
        let json = boot
            .strip_prefix("self.A1PA_BOOT=")
            .and_then(|b| b.strip_suffix(";\n"))
            .unwrap();
        let v: serde_json::Value = serde_json::from_str(json).unwrap();
        assert_eq!(v["build"], crate::host::BUILD);
        assert_eq!(v["texts"]["fr"]["app"], "a1pa");
        // A turn cut by a closing app: told by its note, said in the interface's language.
        assert_eq!(v["notes"]["cut"], crate::resume::CUT);
        assert_eq!(
            v["texts"]["fr"]["resumed"],
            "Le tour a été coupé par la fermeture d'a1pa : il reprend ici."
        );
    }

    #[test]
    fn the_bundle_is_whole_and_self_checked() {
        let b = bundle();
        assert_eq!(b.files().count(), FILES.len() + 2);
        // The manifest lists every file with its hash, and hashes to the id.
        let listed = app::parse_manifest(&b.manifest).unwrap();
        assert_eq!(listed.len(), b.files().count());
        for (name, hash) in &listed {
            let file = b.get(name).unwrap();
            assert_eq!(app::integrity(&file.bytes), *hash, "{name}");
            assert_eq!(Some(file.kind), app::media_type(name));
        }
        assert_eq!(app::bundle_id(b.manifest.as_bytes()), b.id);
        assert!(app::is_bundle_id(&b.id));
        assert_eq!(text("bundle.txt"), b.manifest);
    }

    #[test]
    fn every_script_and_stylesheet_of_the_page_carries_its_hash() {
        let page = text("/");
        let b = bundle();
        let mut named = 0;
        for (name, bytes) in b.files() {
            if !(name.ends_with(".js") || name.ends_with(".css")) {
                continue;
            }
            let hash = app::integrity(bytes);
            for attr in ["src", "href"] {
                let bare = format!("{attr}=\"{name}\"");
                if page.contains(&bare) {
                    named += 1;
                    assert!(
                        page.contains(&format!("{bare} integrity=\"{hash}\"")),
                        "{name}"
                    );
                }
            }
        }
        assert!(named >= 15, "{named}");
        assert!(
            !page.contains("<script>") && !page.contains("style="),
            "nothing inline"
        );
    }
}
