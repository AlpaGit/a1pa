//! The clipboard on macOS and Linux, read through the system's own tools (the terminal has no
//! clipboard of its own): `osascript` on macOS; `wl-paste` under Wayland, else `xclip`.

use std::path::PathBuf;
use std::process::{Command, Stdio};

use super::{Forms, Pasted, pick};

/// A tool's output, or None if it is not there or fails.
fn run(program: &str, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    (out.status.success() && !out.stdout.is_empty()).then_some(out.stdout)
}

/// Puts `text` on the clipboard through the system's own tool: `pbcopy` on macOS; `wl-copy` under
/// Wayland, else (or when it is not there) `xclip`. False: no tool took it (none installed, no
/// display, over SSH).
pub(super) fn write(text: &str) -> bool {
    let tools: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("pbcopy", &[])]
    } else if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard", "-i"]),
        ]
    } else {
        &[("xclip", &["-selection", "clipboard", "-i"])]
    };
    tools
        .iter()
        .any(|(program, args)| hand(program, args, text))
}

/// `text` given to `program` on its input; true once it took it all.
fn hand(program: &str, args: &[&str], text: &str) -> bool {
    use std::io::Write as _;
    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    // The text, then the end of its input: the tool keeps it once it has it all.
    let wrote = child
        .stdin
        .take()
        .is_some_and(|mut input| input.write_all(text.as_bytes()).is_ok());
    child.wait().is_ok_and(|s| s.success()) && wrote
}

/// File URLs (`file:///…`), one per line, as paths.
fn uri_paths(list: &[u8]) -> Vec<PathBuf> {
    String::from_utf8_lossy(list)
        .lines()
        .filter_map(|l| l.trim().strip_prefix("file://"))
        .map(|p| PathBuf::from(super::parse::unescape_url(p)))
        .collect()
}

#[cfg(target_os = "macos")]
pub(super) fn read() -> Pasted {
    // The clipboard's PNG, as AppleScript writes data: «data PNGf89504E47…».
    let png = run("osascript", &["-e", "the clipboard as «class PNGf»"]).and_then(|out| {
        let text = String::from_utf8_lossy(&out);
        let hex = text.trim().strip_prefix("«data PNGf")?.strip_suffix('»')?;
        (0..hex.len() / 2)
            .map(|k| u8::from_str_radix(&hex[2 * k..2 * k + 2], 16).ok())
            .collect::<Option<Vec<u8>>>()
    });
    let files = run(
        "osascript",
        &["-e", "POSIX path of (the clipboard as «class furl»)"],
    )
    .map(|p| vec![PathBuf::from(String::from_utf8_lossy(&p).trim())])
    .unwrap_or_default();
    pick(Forms {
        files,
        image: png.map(|b| ("png", b)),
        ..Forms::default()
    })
}

#[cfg(not(target_os = "macos"))]
pub(super) fn read() -> Pasted {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let get = |mime: &str| {
        if wayland {
            run("wl-paste", &["--no-newline", "--type", mime])
        } else {
            run("xclip", &["-selection", "clipboard", "-t", mime, "-o"])
        }
    };
    let types = if wayland {
        run("wl-paste", &["--list-types"])
    } else {
        run("xclip", &["-selection", "clipboard", "-t", "TARGETS", "-o"])
    };
    let types = types
        .map(|t| String::from_utf8_lossy(&t).into_owned())
        .unwrap_or_default();
    let has = |mime: &str| types.lines().any(|l| l.trim() == mime);
    let files = if has("text/uri-list") {
        get("text/uri-list")
            .map(|l| uri_paths(&l))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let image = [
        ("image/png", "png"),
        ("image/jpeg", "jpg"),
        ("image/gif", "gif"),
    ]
    .into_iter()
    .find(|(mime, _)| has(mime))
    .and_then(|(mime, ext)| get(mime).map(|b| (ext, b)));
    let html = has("text/html")
        .then(|| get("text/html"))
        .flatten()
        .map(|b| String::from_utf8_lossy(&b).into_owned());
    let text = get("text/plain;charset=utf-8")
        .or_else(|| get("UTF8_STRING"))
        .map(|b| String::from_utf8_lossy(&b).into_owned());
    pick(Forms {
        files,
        image,
        dib: None,
        html,
        text,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn file_urls_read_as_paths() {
        let paths = super::uri_paths(b"file:///home/me/My%20shot.png\r\nfile:///tmp/a.txt\n");
        assert_eq!(
            paths,
            vec![
                std::path::PathBuf::from("/home/me/My shot.png"),
                std::path::PathBuf::from("/tmp/a.txt")
            ]
        );
    }
}
