//! x86-64 Windows and Linux: the dictation engine's shared libraries (crates/engine/Cargo.toml)
//! copied next to every binary the build makes (the profile's folder, its tests' and its
//! examples'), where the binaries look for them (the exe's folder on Windows, `$ORIGIN` on
//! Linux). A copy taken away (the target folder pruned) is made again at the next build: each one
//! is watched. Elsewhere the engine is built in and there is nothing to copy.

use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=DEP_TRANSCRIBE_CPP_RUNTIME_DIR");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let ext = match os.as_str() {
        "windows" => ".dll",
        "linux" => ".so",
        _ => return,
    };
    let Some(dir) = std::env::var_os("DEP_TRANSCRIBE_CPP_RUNTIME_DIR") else {
        return;
    };
    if os == "linux" {
        // This package's own tests find them beside themselves too.
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
    }
    let libs: Vec<PathBuf> = match std::fs::read_dir(&dir) {
        Ok(entries) => entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.contains(ext))
            })
            .collect(),
        Err(e) => {
            println!("cargo::error=the dictation engine's libraries: {e}");
            return;
        }
    };
    let Some(out) = std::env::var_os("OUT_DIR") else {
        return;
    };
    // OUT_DIR is <target>/<profile>/build/<package>-<hash>/out.
    let Some(profile) = Path::new(&out).ancestors().nth(3) else {
        return;
    };
    for lib in &libs {
        println!("cargo:rerun-if-changed={}", lib.display());
    }
    for sub in ["", "deps", "examples"] {
        let to = profile.join(sub);
        let _ = std::fs::create_dir_all(&to);
        for lib in &libs {
            let Some(name) = lib.file_name() else {
                continue;
            };
            let copy = to.join(name);
            // A copy in use (a worker of a running build holds it) is left as it is when it is
            // the same (its length and its date, which `put` copies); any other failure only
            // takes dictation away from that build.
            let same = |c: &Path| {
                let seen = |p: &Path| {
                    let m = std::fs::metadata(p).ok()?;
                    Some((m.len(), m.modified().ok()?))
                };
                seen(c).is_some() && seen(c) == seen(lib)
            };
            if let Err(e) = put(lib, &copy)
                && !same(&copy)
            {
                println!("cargo:warning=copying {}: {e}", lib.display());
            }
            println!("cargo:rerun-if-changed={}", copy.display());
        }
    }
}

/// `from` copied to `to`, dated as `from` is: an old copy is not taken for a change at the next
/// build, a missing one is. A link (a library's other names on Linux) is made again as a link,
/// to the same name: the library is copied once.
fn put(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    if std::fs::symlink_metadata(from)?.file_type().is_symlink() {
        let at = std::fs::read_link(from)?;
        if std::fs::read_link(to).is_ok_and(|was| was == at) {
            return Ok(());
        }
        let _ = std::fs::remove_file(to);
        return std::os::unix::fs::symlink(at, to);
    }
    std::fs::copy(from, to)?;
    let at = std::fs::metadata(from)?.modified()?;
    std::fs::File::options()
        .write(true)
        .open(to)?
        .set_modified(at)
}
