//! phone-web: writes the phone's web app (docs/MOBILE.md §2), this build's bundle, every file as
//! the engine serves it and its manifest (`bundle.txt`), into a folder: to look at the app without
//! an engine (`web/test/mock-pc.mjs`), or for the relay's host (§2.1, `--relay`).
//!
//! Usage:
//!   phone-web <folder>            the files themselves, in <folder>
//!   phone-web --relay <folder>    in <folder>/<id>/, as the relay serves its bundles; a bundle
//!                                 already there is left as it is (same id, same bytes)
//!
//! It prints the bundle's id.

use std::path::{Path, PathBuf};

fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1).peekable();
    let relay = args.next_if(|a| a == "--relay").is_some();
    let Some(dir) = args.next() else {
        eprintln!("usage: phone-web [--relay] <folder>");
        std::process::exit(2);
    };
    let bundle = alpaa_engine::phone::web::bundle();
    let dir = PathBuf::from(dir);
    if relay {
        let folder = dir.join(&bundle.id);
        if !folder.join(alpaa_relay::app::MANIFEST).exists() {
            // Written aside, then moved in whole: a folder of that name is always a whole bundle.
            let aside = dir.join(format!(".{}.part", bundle.id));
            let _ = std::fs::remove_dir_all(&aside);
            write(&aside, bundle)?;
            std::fs::rename(&aside, &folder)?;
        }
    } else {
        write(&dir, bundle)?;
    }
    println!("{}", bundle.id);
    Ok(())
}

fn write(dir: &Path, bundle: &alpaa_engine::phone::web::Bundle) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, bytes) in bundle.files() {
        std::fs::write(dir.join(name), bytes)?;
    }
    std::fs::write(dir.join(alpaa_relay::app::MANIFEST), &bundle.manifest)
}
