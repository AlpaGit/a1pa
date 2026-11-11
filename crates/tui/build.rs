//! Windows: the logo as the exe's icon, the window's own (crates/app/assets/logo, made by
//! tools/logo.sh), which Explorer shows, and the classic console window. The script runs again
//! only when the icon changes.

fn main() {
    speech_libraries();
    println!("cargo:rerun-if-changed=../app/assets/logo/a1pa.rc");
    println!("cargo:rerun-if-changed=../app/assets/logo/a1pa.ico");
    // On a Windows machine, for a Windows exe only: the resource compiler runs whatever the
    // target, and its output links into nothing else. A broken icon fails the build, where it is
    // seen; no resource compiler at all is GPUI's failure first (its manifest needs one).
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows")
        && let Err(e) = embed_resource::compile("../app/assets/logo/a1pa.rc", embed_resource::NONE)
            .manifest_optional()
    {
        println!("cargo::error=the exe's icon: {e}");
    }
}

/// The dictation engine's libraries (x86-64 Windows and Linux, crates/engine/Cargo.toml) are found
/// next to the binary; on Windows they load only when first called, which only the dictation's
/// worker does: the app starts and runs without them.
fn speech_libraries() {
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    if var("CARGO_CFG_TARGET_ARCH") != "x86_64" {
        return;
    }
    match (
        var("CARGO_CFG_TARGET_OS").as_str(),
        var("CARGO_CFG_TARGET_ENV").as_str(),
    ) {
        ("windows", "msvc") => {
            println!("cargo:rustc-link-arg-bins=/DELAYLOAD:transcribe.dll");
            println!("cargo:rustc-link-arg-bins=delayimp.lib");
        }
        ("linux", _) => println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN"),
        _ => {}
    }
}
