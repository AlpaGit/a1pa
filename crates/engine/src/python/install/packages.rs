//! Official release assets for the private CPython runtime, retrieved on 2026-11-16 from
//! https://api.github.com/repos/astral-sh/python-build-standalone/releases/tags/20261110.

pub(super) struct Package {
    pub target: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    pub program: &'static str,
}

pub(super) fn here() -> Option<Package> {
    let (target, size, sha256) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => (
            "x86_64-pc-windows-msvc",
            22_367_730,
            "2e0fed09d48989f64c9305da9ff2d37a41c0d13ab2aa6283405b2b620dfbf805",
        ),
        ("windows", "aarch64") => (
            "aarch64-pc-windows-msvc",
            21_381_816,
            "0a8840071810ddb8565256cd406b466d4e9dc6dc523395a5477880dbc4f67eb3",
        ),
        ("macos", "x86_64") => (
            "x86_64-apple-darwin",
            25_250_783,
            "d27d59a722db9f69926eb6d9564071247221f45a04da920ea7f3001c97e32f9b",
        ),
        ("macos", "aarch64") => (
            "aarch64-apple-darwin",
            25_479_437,
            "7a2384641584ab9984221fcb0fc9265df465922af71be71410529e2a9c3f0540",
        ),
        ("linux", "x86_64") => (
            "x86_64-unknown-linux-gnu",
            35_596_130,
            "f2d2199eb25880e07863b391cf7124e7ffa1338b0d65600dfcec117c4223a7fb",
        ),
        ("linux", "aarch64") => (
            "aarch64-unknown-linux-gnu",
            29_683_231,
            "55c00325f7c1fddf325dfc621aabdfbbac4dc54adda224af88ec411dc12db239",
        ),
        _ => return None,
    };
    Some(Package {
        target,
        size,
        sha256,
        program: if cfg!(windows) {
            "python/python.exe"
        } else {
            "python/bin/python3"
        },
    })
}
