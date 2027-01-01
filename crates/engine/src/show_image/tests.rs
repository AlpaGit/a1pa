//! `show_image` through the tool's answer: what it keeps, what it says, how the steps read it, and
//! which conversations are offered it.

use std::sync::Arc;

use crate::activity::Activity;
use crate::config::Paths;
use crate::{Engine, Options};

fn engine(rt: &tokio::runtime::Runtime, dir: &std::path::Path) -> Engine {
    let (engine, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    engine
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

/// An image of `w` by `h` pixels written at `path` in `format`.
fn picture(path: &std::path::Path, w: u32, h: u32, format: image::ImageFormat) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    image::RgbImage::from_pixel(w, h, image::Rgb([40, 90, 200]))
        .save_with_format(path, format)
        .unwrap();
}

/// The images shown are kept once in the store (a temporary capture may go: nothing is lost),
/// named with their sizes in the answer and in the journal's record, and the steps list them
/// with the call's line; a name that gives no image is said, and the others still show.
#[test]
fn shown_images_are_kept_and_listed_with_their_step() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(&rt, dir.path());
    let id = engine.create().id;
    let project = dir.path().join("project");
    picture(
        &project.join("shots/home.png"),
        32,
        16,
        image::ImageFormat::Png,
    );
    let temporary = dir.path().join("capture.jpg");
    picture(&temporary, 8, 24, image::ImageFormat::Jpeg);
    engine
        .inner
        .convs
        .lock()
        .update(&id, |m| m.folders = vec![project.clone()]);
    let input = serde_json::json!({
        "images": ["shots/home.png", temporary.to_string_lossy(), "missing.png"],
        "caption": "The home page, light and dark",
    });
    let said = rt.block_on(engine.inner.show_tool(&id, &input));
    assert!(said.imgs.is_empty(), "the agent hears a line, no image");
    let kept = engine.inner.files.shrink(&said.text).into_owned();
    assert!(kept.starts_with(super::HEAD), "{kept}");
    assert!(
        kept.ends_with("Not shown: no image file at missing.png."),
        "{kept}"
    );
    // The record's images, as the journal keeps them; the capture's copy outlives it.
    let ids = crate::image_gen::kept_ids(&kept);
    assert_eq!(ids.len(), 2, "{kept}");
    std::fs::remove_file(&temporary).unwrap();
    for image in &ids {
        assert!(engine.inner.files.path(&crate::files::hex(image)).is_file());
    }
    // The steps read it: the images with their sizes and the call's line, the one missing said.
    let mut steps = Activity::default();
    let call = format!("{} {input}", super::TOOL);
    steps.call(&call);
    steps.result(&kept);
    // Unfolded, the call names its files: its line shows under its images.
    assert_eq!(
        crate::activity::said::act_line(&crate::activity::act(&call)),
        "Images shown: home.png, capture.jpg, missing.png"
    );
    let sizes: Vec<_> = steps.shown[0].images.iter().map(|i| i.size).collect();
    assert_eq!(sizes, [Some((32, 16)), Some((8, 24))]);
    assert_eq!(&*steps.shown[0].caption, "The home page, light and dark");
    assert_eq!(
        crate::activity::said::activity_line(&steps, false),
        "2 images shown, 1 image not shown"
    );
    // Shown again, the same image is kept under the same id, written once.
    let again = serde_json::json!({ "images": ["shots/home.png"] });
    let said = rt.block_on(engine.inner.show_tool(&id, &again));
    let kept = engine.inner.files.shrink(&said.text).into_owned();
    assert_eq!(crate::image_gen::kept_ids(&kept), ids[..1]);
    engine.shutdown();
}

/// An agent of the Agent Client Protocol logs the call under its kind, the tool's name in its
/// input: the steps still show its images, and the agent's line in plain words (no dash of
/// machine text, AGENTS.md section 4).
#[test]
fn an_agents_call_logged_under_its_kind_still_shows_its_images() {
    let id = "0123456789abcdef0123456789abcdef";
    // The line as the agent wrote it, with a dash of machine text (its code point: the
    // character itself is never written in the sources).
    let dash = char::from_u32(0x2014).unwrap();
    let written = format!("The page {dash} dark");
    let input = serde_json::json!({
        "title": "a1pa: show_image",
        "tool": "mcp__a1pa__show_image",
        "images": ["shots/a.png"],
        "caption": written,
    });
    let mut steps = Activity::default();
    steps.call(&format!("other {input}"));
    steps.result(&format!(
        "{}the image kept at files/{id}.png (640x400).",
        super::HEAD
    ));
    assert_eq!(steps.shown.len(), 1);
    // As the chat says it.
    let caption = &*steps.shown[0].caption;
    assert_eq!(caption, crate::words::plain(&written));
    assert_ne!(caption, written, "said in plain words");
    assert_eq!(steps.shown[0].images[0].size, Some((640, 400)));
}

/// Nothing to show is an error the agent reads, each name said, and the steps count it.
#[test]
fn nothing_shown_is_said_and_counted() {
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(&rt, dir.path());
    let id = engine.create().id;
    let text_file = dir.path().join("notes.txt");
    std::fs::write(&text_file, "not an image").unwrap();
    let input = serde_json::json!({ "images": [text_file.to_string_lossy(), "shot.png"] });
    let said = rt.block_on(engine.inner.show_tool(&id, &input)).text;
    assert!(said.starts_with("error: nothing was shown: "), "{said}");
    assert!(said.contains("is not a PNG, JPEG, WebP, GIF, BMP or TIFF image"));
    assert!(said.contains("shot.png is not in the files of this conversation"));
    assert!(crate::image_gen::kept_ids(&said).is_empty());
    let mut steps = Activity::default();
    steps.call(&format!("{} {input}", super::TOOL));
    steps.result(&said);
    assert!(steps.shown.is_empty());
    assert_eq!(steps.unshown, 2);
    let empty = rt.block_on(engine.inner.show_tool(&id, &serde_json::json!({})));
    assert!(empty.text.starts_with("error:"), "{}", empty.text);
    engine.shutdown();
}

/// A new conversation is offered the tool, last in its lists (our loop's and the local MCP
/// server's); one that began before keeps its tools byte for byte, its cached prefix whole.
#[test]
fn new_conversations_are_offered_it_and_older_ones_keep_their_tools() {
    use crate::conversations::SHOW_IMAGE;
    use crate::tools::kit::{Kit, Ours, Turn, specs};
    let rt = runtime();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(&rt, dir.path());
    let (new, old) = (engine.create().id, engine.create().id);
    engine
        .inner
        .convs
        .lock()
        .update(&old, |m| m.prompt = SHOW_IMAGE - 1);
    assert!(engine.inner.show_tool_offered(&new));
    assert!(!engine.inner.show_tool_offered(&old));
    let served = |began| {
        crate::mcp::listed(crate::tools::kit::Served {
            bench: began >= crate::conversations::BENCH_TOOLS,
            show: began >= SHOW_IMAGE,
            discord: false,
            end: began >= crate::conversations::END_CHILD,
            timed: true,
            images: None,
            scoped: true,
            agents: true,
            browser: true,
            fork: false,
            runs: false,
            done: false,
            rename: false,
        })
    };
    let turn = |show| {
        specs(Kit::Turn(Turn {
            goal: true,
            ours: Some(Ours {
                end: true,
                agents: true,
                timed: true,
                ask: true,
                rooms: true,
                worklists: true,
                scoped: true,
                user_mcp: true,
                scripts: true,
                image: None,
                browser: true,
                show,
                discord: false,
                fork: false,
                runs: false,
                done: false,
                rename: false,
            }),
        }))
    };
    for (before, after) in [
        (served(SHOW_IMAGE - 1), served(SHOW_IMAGE)),
        (turn(false), turn(true)),
    ] {
        let (last, rest) = after.split_last().unwrap();
        assert_eq!(last.name, super::TOOL);
        assert_eq!(rest, &before[..], "the tools before it, byte for byte");
        assert!(before.iter().all(|t| t.name != super::TOOL));
    }
    engine.shutdown();
}
