# Builds a1pa (the window and the terminal version) in release and installs them for the
# current user, so the app in use is never the build output: it can rebuild itself while it runs
# (Windows locks a running exe, but lets it be renamed).
#
# Usage: powershell -File tools/install.ps1 [-NoBuild] [-From <build folder>] [-Dir <install folder>]
#
# Installs %LOCALAPPDATA%\Programs\a1pa\a1pa.exe and a1pa-tui.exe, the dictation engine's
# libraries beside them (transcribe.dll and the ggml modules, one per processor generation), and a
# Start menu shortcut "a1pa". The version in use always keeps the same path (the firewall's rule,
# the shortcut and the taskbar's pins stay valid): each file is written beside and checked against
# the build, the current one renamed aside (it may be running) and the new one renamed in; if
# anything fails midway, every step is undone. The version before, once it has started on this machine, is kept whole in
# "previous", and the new one is on trial ("trial", a mark per program): if it does not start, a1pa
# puts the one before back by itself (crates/engine/src/versions.rs). Nothing running is ever
# removed: a copy set aside is removed by a later install, once nothing runs it. The app is never
# started, stopped or focused by this script. Its data (conversations, config) lives elsewhere and
# is never touched.
#
# -From: the folder of the build to install (target\release by default). -Dir: another install
# folder (a test's), with no shortcut written and no shell icons refreshed.

param([switch]$NoBuild, [string]$From = "", [string]$Dir = "")

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

if (-not $NoBuild -and -not $From) {
    # The version the build carries, as the release workflow names a release of main
    # (crates/engine/src/update/version.rs): the workspace's major and minor numbers, then the
    # count of the commits (0.1.27). It updates itself from the releases that come after it.
    # Without git, or with git refusing the folder, the build carries no version (it does not
    # update itself) and the install goes on.
    if (-not $env:A1PA_VERSION) {
        $count = $null
        try {
            $ErrorActionPreference = "Continue"
            $count = & git -C $root rev-list --count HEAD 2>$null
            if ($LASTEXITCODE -ne 0) { $count = $null }
        } catch {
            $count = $null
        } finally {
            $ErrorActionPreference = "Stop"
        }
        $line = Select-String -LiteralPath (Join-Path $root "Cargo.toml") -Pattern '^version = "([0-9]+)\.([0-9]+)\.[0-9]+"' | Select-Object -First 1
        if ($count -and $line) {
            $groups = $line.Matches[0].Groups
            $env:A1PA_VERSION = "$($groups[1].Value).$($groups[2].Value).$count"
        }
    }
    # The whole workspace, as every cargo command here (AGENTS.md §5): `-p` resolves other features
    # and rebuilds the tree in a copy of its own.
    & powershell -NoProfile -File (Join-Path $PSScriptRoot "cargo.ps1") build --release --workspace --bins
    if ($LASTEXITCODE -ne 0) { throw "The release build failed." }
}
if (-not $From) { $From = Join-Path $root "target\release" }
$custom = [bool]$Dir
if (-not $Dir) { $Dir = Join-Path $env:LOCALAPPDATA "Programs\a1pa" }

# Both programs, and on x86-64 the dictation engine's libraries: a version is installed whole.
foreach ($program in "a1pa.exe", "a1pa-tui.exe") {
    if (-not (Test-Path -LiteralPath (Join-Path $From $program))) { throw "No $program in ${From}." }
}
if ($env:PROCESSOR_ARCHITECTURE -eq "AMD64" -and -not (Test-Path -LiteralPath (Join-Path $From "transcribe.dll"))) {
    throw "No transcribe.dll beside the build in ${From}: build again (tools/cargo.ps1 build --release --workspace --bins)."
}
# The version's files: the libraries first, the programs last.
$files = @(Get-ChildItem -LiteralPath $From -File | Where-Object { $_.Name -eq "transcribe.dll" -or $_.Name -like "ggml*.dll" } | ForEach-Object { $_.Name })
$files += "a1pa.exe", "a1pa-tui.exe"

New-Item -ItemType Directory -Force -Path $Dir | Out-Null
$stamp = (Get-Date -Format "yyyyMMdd-HHmmss-fff") + "-" + [guid]::NewGuid().ToString("N").Substring(0, 6)
$prefix = $Dir.TrimEnd('\') + '\'
# What runs from the install folder now (an earlier version renamed aside, one a1pa set aside):
# nothing is ever removed from under it.
$running = @(Get-Process -ErrorAction SilentlyContinue | ForEach-Object {
    try { $_.Path } catch { $null }
} | Where-Object { $_ -and $_.StartsWith($prefix, [System.StringComparison]::OrdinalIgnoreCase) })
function InUse([string]$path) {
    $folder = $path.TrimEnd('\') + '\'
    foreach ($p in $running) {
        if ($p -eq $path -or $p.StartsWith($folder, [System.StringComparison]::OrdinalIgnoreCase)) { return $true }
    }
    return $false
}

# A version that did not start, set aside by a1pa itself: said once, then removed with the rest.
Get-ChildItem -LiteralPath $Dir -Directory -Filter "failed-*" -ErrorAction SilentlyContinue | ForEach-Object {
    Write-Host "A version installed earlier did not start: a1pa set it aside ($($_.Name)) and ran the one before it."
}
# What earlier installs and a1pa set aside: gone once nothing runs it.
Get-ChildItem -LiteralPath $Dir -ErrorAction SilentlyContinue | Where-Object {
    $_.Name -like "*.old-*" -or $_.Name -like "failed-*" -or $_.Name -eq "previous.next"
} | Where-Object { -not (InUse $_.FullName) } | ForEach-Object {
    try { Remove-Item -LiteralPath $_.FullName -Recurse -Force -ErrorAction Stop } catch {}
}

# A rollback a1pa could not finish (the machine went down meanwhile): the version it was putting
# back is no longer whole, so it is set aside and the plan dropped; this install replaces every
# program and library anyway.
$journal = Join-Path $Dir "rolling"
$cutShort = (Test-Path -LiteralPath $journal) -and (Get-Item -LiteralPath $journal).Length -gt 0

# The version in place has started here once (a program without its trial mark), or was installed
# before trials existed: it becomes the version before, copied whole (copied, not moved, so that
# the program is never missing from its place). One never started keeps the version before as it
# is: "previous" only ever holds a version that started.
$trial = Join-Path $Dir "trial"
$marks = "a1pa", "a1pa-tui"
$marked = @($marks | Where-Object { Test-Path -LiteralPath (Join-Path $trial $_) })
$inPlace = Test-Path -LiteralPath (Join-Path $Dir "a1pa.exe")
$neverStarted = $marked.Count -eq $marks.Count
$previous = Join-Path $Dir "previous"
$previousAside = $null
$previousNew = $false

# Every step below is undone if one fails, in the reverse order: the install is the version before
# or the new one, whole, never a mix.
$undo = New-Object System.Collections.ArrayList
try {
    if ($cutShort) {
        [System.IO.File]::WriteAllBytes($journal, [byte[]]@())
        if (Test-Path -LiteralPath $previous) {
            $previousAside = Join-Path $Dir "previous.old-$stamp"
            Move-Item -LiteralPath $previous -Destination $previousAside -Force
        }
    } elseif ($inPlace -and -not $neverStarted) {
        $next = Join-Path $Dir "previous.next"
        New-Item -ItemType Directory -Force -Path $next | Out-Null
        Get-ChildItem -LiteralPath $Dir -File | Where-Object { $_.Extension -eq ".exe" -or $_.Extension -eq ".dll" } | ForEach-Object {
            Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $next $_.Name) -Force
        }
        if (Test-Path -LiteralPath $previous) {
            # Renamed aside, never removed here: one of its programs may still be running.
            $previousAside = Join-Path $Dir "previous.old-$stamp"
            Move-Item -LiteralPath $previous -Destination $previousAside -Force
        }
        Move-Item -LiteralPath $next -Destination $previous -Force
        $previousNew = $true
    }

    # Each file put in place: copied beside and checked against the build, the current one
    # renamed aside (it may be running, or loaded), the new one renamed in. Set aside under a name
    # that ends otherwise than ".dll": the dictation engine loads every "ggml-cpu-*.dll" of its
    # folder, and must never load an old one.
    foreach ($name in $files) {
        $target = Join-Path $Dir $name
        $fresh = Join-Path $Dir "$name.new"
        $source = Join-Path $From $name
        Copy-Item -LiteralPath $source -Destination $fresh -Force
        if ((Get-FileHash -LiteralPath $fresh).Hash -ne (Get-FileHash -LiteralPath $source).Hash) {
            throw "$name was not copied whole."
        }
        $aside = $null
        if (Test-Path -LiteralPath $target) {
            $aside = Join-Path $Dir "$name.old-$stamp"
            Move-Item -LiteralPath $target -Destination $aside -Force
        }
        [void]$undo.Add(@($target, $aside))
        Move-Item -LiteralPath $fresh -Destination $target -Force
    }
    # A library of an earlier version that this one does not have is set aside: the engine would
    # load it beside the new ones.
    Get-ChildItem -LiteralPath $Dir -File | Where-Object {
        ($_.Extension -eq ".dll" -or $_.Extension -eq ".exe") -and $files -notcontains $_.Name
    } | ForEach-Object {
        $aside = Join-Path $Dir "$($_.Name).old-$stamp"
        Move-Item -LiteralPath $_.FullName -Destination $aside -Force
        [void]$undo.Add(@($_.FullName, $aside))
    }

    # On trial, each program until it has shown itself once (written last: the version is whole).
    New-Item -ItemType Directory -Force -Path $trial | Out-Null
    foreach ($mark in $marks) {
        [System.IO.File]::WriteAllBytes((Join-Path $trial $mark), [byte[]]@())
    }
} catch {
    $first = $_
    # Each step undone on its own: one that fails leaves the others to be undone all the same.
    for ($i = $undo.Count - 1; $i -ge 0; $i--) {
        $target, $aside = $undo[$i]
        try {
            if (Test-Path -LiteralPath $target) { Remove-Item -LiteralPath $target -Force -ErrorAction Stop }
            if ($aside) { Move-Item -LiteralPath $aside -Destination $target -Force -ErrorAction Stop }
        } catch { Write-Host "Could not put $target back: $($_.Exception.Message)" }
    }
    try {
        foreach ($mark in $marks) {
            if ($marked -notcontains $mark) { Remove-Item -LiteralPath (Join-Path $trial $mark) -Force -ErrorAction SilentlyContinue }
        }
        if ($previousNew) {
            Move-Item -LiteralPath $previous -Destination (Join-Path $Dir "previous.next") -Force -ErrorAction Stop
        }
        if ($previousAside) { Move-Item -LiteralPath $previousAside -Destination $previous -Force -ErrorAction Stop }
    } catch { Write-Host "Could not put the version before back in place: $($_.Exception.Message)" }
    Get-ChildItem -LiteralPath $Dir -Filter "*.new" -File | Remove-Item -Force -ErrorAction SilentlyContinue
    throw $first
}

$exe = Join-Path $Dir "a1pa.exe"
$tui = Join-Path $Dir "a1pa-tui.exe"
if (-not $custom) {
    # The shortcut always points at the installed window (written again, in case it moved).
    $programs = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut((Join-Path $programs "a1pa.lnk"))
    $shortcut.TargetPath = $exe
    $shortcut.WorkingDirectory = $Dir
    $shortcut.Description = "a1pa"
    $shortcut.Save()

    # The shell keeps the icons it drew for a path: refreshed, the Start menu, the taskbar and
    # Explorer show the new exe's icon (the logo) at once. Silent, nothing else changes.
    $refresh = Join-Path $env:SystemRoot "System32\ie4uinit.exe"
    if (Test-Path -LiteralPath $refresh) { & $refresh -show }
}

Write-Host "Installed: $exe"
Write-Host "Installed: $tui (the terminal version)"
if ($running) {
    # The Windows installer (packaging/windows/a1pa.iss) reads this line by its first words.
    Write-Host "An earlier version is running: quit it (Ctrl+Q, or Quit on its icon by the clock if its window is closed) and start a1pa again to use this one."
}
