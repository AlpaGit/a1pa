# Builds and installs a1pa-relay on its VM (docs/MOBILE.md, section 8.9). The binary is built on
# the VM itself (Debian 13, x86_64): only the relay crate travels, with the workspace's lockfile,
# toolchain and release profile. The phone's web app of this build travels with it (section 2.1):
# its bundle, written here by the engine's `phone-web` example, is added beside the ones already
# on the VM (they stay: a PC of an older version keeps its app).
#
# Usage, from the repository root:
#   powershell -File crates/relay/deploy/deploy.ps1
#   & ./crates/relay/deploy/deploy.ps1 -Target debian@10.77.20.18 -SshArgs @('-o','ProxyJump=hermes-06')
# With options for ssh and scp (a jump host, a key), call it in-process as above:
# `powershell -File` passes -SshArgs as one string, and the options are lost.
#
# Needs OpenSSH (ssh, scp) and tar, both shipped with Windows 10 and later, and this repository's
# Rust toolchain (tools/cargo.ps1) for the bundle.

param(
    [string]$Target = "debian@10.77.20.18",
    [string[]]$SshArgs = @()
)

$ErrorActionPreference = "Stop"

$root = (Resolve-Path (Join-Path $PSScriptRoot "..\..\..")).Path
$stage = Join-Path ([IO.Path]::GetTempPath()) ("a1pa-relay-" + [Guid]::NewGuid().ToString("N"))
$tgz = Join-Path ([IO.Path]::GetTempPath()) "a1pa-relay-src.tgz"

try {
    New-Item -ItemType Directory -Path (Join-Path $stage "crates") | Out-Null
    Copy-Item -Recurse (Join-Path $root "crates\relay") (Join-Path $stage "crates\relay")
    Copy-Item (Join-Path $root "Cargo.lock") $stage
    Copy-Item (Join-Path $root "rust-toolchain.toml") $stage

    # The workspace manifest with the relay as its only member (versions, edition and the
    # release profile stay those of the repository). Written without a byte order mark.
    $manifest = [IO.File]::ReadAllText((Join-Path $root "Cargo.toml"))
    $single = $manifest -replace 'members = \["crates/\*"\]', 'members = ["crates/relay"]'
    if ($single -eq $manifest) { throw "Cargo.toml: the members line was not found" }
    [IO.File]::WriteAllText((Join-Path $stage "Cargo.toml"), $single)

    # This build's web app, in app/<id>/ as the relay serves its bundles. Built over the whole
    # workspace, as every cargo command here (AGENTS.md section 5: one set of features).
    $apps = Join-Path $stage "app"
    & powershell -NoProfile -File (Join-Path $root "tools\cargo.ps1") build -q --workspace --all-targets
    if ($LASTEXITCODE -ne 0) { throw "the workspace did not build: no bundle" }
    $targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root "target" }
    $printed = & (Join-Path $targetDir "debug\examples\phone-web.exe") --relay $apps
    if ($LASTEXITCODE -ne 0) { throw "phone-web failed: the bundle was not written" }
    $bundle = @($printed | Where-Object { $_ -match '^[A-Za-z0-9_-]{22}$' }) | Select-Object -Last 1
    if (-not $bundle) { throw "phone-web did not print the bundle's id" }
    Write-Host "web app bundle $bundle"

    # Scripts and unit files go to Linux with Unix line ends, whatever the checkout did.
    $deploy = Join-Path $stage "crates\relay\deploy"
    foreach ($file in Get-ChildItem -File $deploy) {
        $text = [IO.File]::ReadAllText($file.FullName)
        [IO.File]::WriteAllText($file.FullName, $text.Replace("`r`n", "`n"))
    }

    if (Test-Path $tgz) { Remove-Item $tgz }
    & tar -czf $tgz -C $stage .
    if ($LASTEXITCODE -ne 0) { throw "tar failed" }

    & scp @SshArgs $tgz "${Target}:/tmp/a1pa-relay-src.tgz"
    if ($LASTEXITCODE -ne 0) { throw "scp of the sources failed" }
    & scp @SshArgs (Join-Path $deploy "install.sh") "${Target}:/tmp/a1pa-relay-install.sh"
    if ($LASTEXITCODE -ne 0) { throw "scp of install.sh failed" }

    & ssh @SshArgs $Target "bash /tmp/a1pa-relay-install.sh /tmp/a1pa-relay-src.tgz $bundle"
    if ($LASTEXITCODE -ne 0) { throw "the install on $Target failed" }
    Write-Host "a1pa-relay is installed on $Target. Public checks: https://relay.noalpa.com/health, https://relay.noalpa.com/app/$bundle/"
}
finally {
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
    if (Test-Path $tgz) { Remove-Item $tgz }
}
