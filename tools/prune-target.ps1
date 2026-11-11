# Frees disk in cargo's target dir, without ever touching what a build uses.
#
# What goes, in each profile dir (debug, release) of the target dir:
# - every unit (its fingerprint, its outputs in deps/ and examples/, its build script dir) that no
#   recent build depends on. A unit is in use when it is reachable, through the dependencies cargo
#   records in .fingerprint, from a workspace unit built in the last -Days or from the newest build
#   of each workspace target. A dependency built weeks ago that a current build still links stays.
# - incremental state not written for -Days, and beyond the 4 newest dirs of each crate (lib,
#   tests, each built and checked);
# - leftovers of interrupted builds (object files, unfinished units).
# Then the extra target dirs directly under the target dir (parallel builds) not written for -Hours.
# Past -MaxGB, the window shrinks (half, then half again, down to the newest build of each target)
# until the profile dirs fit.
#
# What is never touched: a target dir a cargo command is building in (its build lock is held: it
# is skipped, or waited for up to -Wait seconds), anything written in the last hour, and files a
# running program holds open. While it prunes a profile dir it holds that dir's build lock, so no
# build starts halfway; folders are moved to <target>/.prune-trash under the lock (fast), then
# deleted once the lock is released.
#
# Usage:
#   powershell -File tools/prune-target.ps1             # prune now, report what was freed
#   powershell -File tools/prune-target.ps1 -DryRun     # report only
#   powershell -File tools/prune-target.ps1 -Days 1 -Hours 2 -MaxGB 30

param(
    [double]$Days = 2,
    [double]$Hours = 6,
    [double]$MaxGB = 40,
    [int]$Wait = 0,
    [string]$Target = "",
    # Only if due: 6 hours since the last prune, or 20 GB less free on the drive since then.
    [switch]$IfDue,
    # Nothing written more recently than this is touched.
    [double]$GraceMinutes = 60,
    [switch]$DryRun,
    [switch]$Quiet
)

$ErrorActionPreference = "Stop"
if (-not $Target) { $Target = Join-Path (Split-Path -Parent $PSScriptRoot) "target" }
if (-not (Test-Path $Target)) { exit 0 }
$Target = (Resolve-Path $Target).Path
$stamp = Join-Path $Target ".prune-stamp"
function Get-Free { return (New-Object IO.DriveInfo ([IO.Path]::GetPathRoot($Target))).AvailableFreeSpace }
if ($IfDue -and [IO.File]::Exists($stamp)) {
    $then = 0L
    [void][long]::TryParse([IO.File]::ReadAllText($stamp).Trim(), [ref]$then)
    if ([IO.File]::GetLastWriteTimeUtc($stamp) -gt [DateTime]::UtcNow.AddHours(-6) -and ($then - (Get-Free)) -lt 20GB) { exit 0 }
}

$now = [DateTime]::UtcNow
$grace = $now.AddMinutes(-$GraceMinutes)
$started = [Diagnostics.Stopwatch]::StartNew()
$trash = Join-Path $Target ".prune-trash"
$keepIncremental = 4
$stats = [ordered]@{ units = 0; unitBytes = 0L; incr = 0; incrBytes = 0L; junk = 0; junkBytes = 0L; extra = @(); extraBytes = 0L; busy = @(); failed = 0 }

function Say([string]$text) { if (-not $Quiet) { Write-Host $text } }

function Get-Bytes([string]$path) {
    if ([IO.File]::Exists($path)) { return (New-Object IO.FileInfo $path).Length }
    if (-not [IO.Directory]::Exists($path)) { return 0L }
    $sum = 0L
    try { foreach ($f in (New-Object IO.DirectoryInfo $path).EnumerateFiles("*", [IO.SearchOption]::AllDirectories)) { $sum += $f.Length } } catch { }
    return $sum
}

# The newest write in a dir and its direct entries; now if the dir vanished meanwhile (rustc
# removes its old sessions itself), so that nothing is decided on it.
function Get-Newest([string]$dir) {
    try {
        $t = [IO.Directory]::GetLastWriteTimeUtc($dir)
        foreach ($e in [IO.Directory]::GetFileSystemEntries($dir)) {
            $u = [IO.File]::GetLastWriteTimeUtc($e)
            if ($u -gt $t) { $t = $u }
        }
        return $t
    } catch {
        return [DateTime]::UtcNow
    }
}

# Holds a profile dir's build lock (the byte range cargo locks), or returns $null if a cargo
# command holds it for longer than -Wait seconds.
function Lock-Build([string]$profileDir, [int]$seconds) {
    # A dry run deletes nothing: it never makes a build wait.
    if ($DryRun) { return (New-Object IO.MemoryStream) }
    $path = Join-Path $profileDir ".cargo-lock"
    $deadline = [DateTime]::UtcNow.AddSeconds($seconds)
    while ($true) {
        try {
            $fs = [IO.File]::Open($path, [IO.FileMode]::OpenOrCreate, [IO.FileAccess]::ReadWrite, [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete)
            try { $fs.Lock(0, 1); return $fs } catch { $fs.Dispose() }
        } catch { }
        if ([DateTime]::UtcNow -ge $deadline) { return $null }
        Start-Sleep -Milliseconds 500
    }
}

$trashCount = 0
$mainBusy = $false
# Removes a file, or moves a dir to the trash; returns its size, or -1 if it is held open.
function Remove-Entry([string]$path, $known) {
    $bytes = if ($known -is [IO.FileInfo]) { $known.Length } else { Get-Bytes $path }
    if ($DryRun) { return $bytes }
    try {
        if ([IO.Directory]::Exists($path)) {
            if (-not [IO.Directory]::Exists($trash)) { [void][IO.Directory]::CreateDirectory($trash) }
            $script:trashCount++
            [IO.Directory]::Move($path, (Join-Path $trash ("{0}-{1}-{2}" -f $now.Ticks, $script:trashCount, [IO.Path]::GetFileName($path))))
        } else {
            [IO.File]::Delete($path)
        }
        return $bytes
    } catch {
        $stats.failed++
        return -1
    }
}

function Test-TargetDir([string]$dir) {
    return [IO.File]::Exists((Join-Path $dir "CACHEDIR.TAG")) -or [IO.File]::Exists((Join-Path $dir ".rustc_info.json"))
}

# Every profile dir in a target dir: the dirs holding a .fingerprint (debug, release, <triple>\debug).
function Get-ProfileDirs([string]$targetDir) {
    $out = @()
    foreach ($d in [IO.Directory]::GetDirectories($targetDir)) {
        if ([IO.Directory]::Exists((Join-Path $d ".fingerprint"))) { $out += $d; continue }
        # <triple>\debug when building for an explicit target; another target dir is not one.
        if (-not ([IO.Path]::GetFileName($d) -match '^[a-z0-9_]+(-[a-z0-9_.]+){2,3}$') -or (Test-TargetDir $d)) { continue }
        foreach ($e in [IO.Directory]::GetDirectories($d)) {
            if ([IO.Directory]::Exists((Join-Path $e ".fingerprint"))) { $out += $e }
        }
    }
    return $out
}

function Read-Units([string]$profileDir) {
    $units = @{}
    $byFp = @{}
    $fpRoot = Join-Path $profileDir ".fingerprint"
    foreach ($d in [IO.Directory]::GetDirectories($fpRoot)) {
        $name = [IO.Path]::GetFileName($d)
        $m = [regex]::Match($name, '^(.+)-([0-9a-f]{16})$')
        if (-not $m.Success) { continue }
        $u = @{ Name = $name; Pkg = $m.Groups[1].Value; Hash = $m.Groups[2].Value; Kind = ""; Fp = ""; Deps = @(); Local = $false; Family = ""; Time = [IO.Directory]::GetLastWriteTimeUtc($d) }
        try { $files = [IO.Directory]::GetFiles($d) } catch { continue }
        foreach ($f in $files) {
            $fn = [IO.Path]::GetFileName($f)
            $t = [IO.File]::GetLastWriteTimeUtc($f)
            if ($t -gt $u.Time) { $u.Time = $t }
            if ($fn.EndsWith(".json")) {
                try { $text = [IO.File]::ReadAllText($f) } catch { $script:unreadable++; continue }
                $deps = New-Object Collections.ArrayList
                foreach ($x in [regex]::Matches($text, '\[\d+,"[^"]*",(?:true|false),(\d+)\]')) { [void]$deps.Add($x.Groups[1].Value) }
                $u.Deps = $deps
                # A workspace (path) unit tracks its sources; a registry one is pinned to a version.
                $u.Local = $text.Contains('"CheckDepInfo"')
            } elseif (-not ($fn.StartsWith("dep-") -or $fn.StartsWith("output-") -or $fn.EndsWith(".timestamp"))) {
                try { $hex = [IO.File]::ReadAllText($f).Trim() } catch { $script:unreadable++; continue }
                if ($hex -match '^[0-9a-f]{16}$') {
                    # The u64 a dependent's JSON names, written as its little-endian bytes in hex.
                    $bytes = New-Object byte[] 8
                    for ($i = 0; $i -lt 8; $i++) { $bytes[$i] = [Convert]::ToByte($hex.Substring($i * 2, 2), 16) }
                    $u.Fp = [BitConverter]::ToUInt64($bytes, 0).ToString()
                    $u.Kind = $fn
                    if (-not $byFp.ContainsKey($u.Fp)) { $byFp[$u.Fp] = New-Object Collections.ArrayList }
                    [void]$byFp[$u.Fp].Add($name)
                }
            }
        }
        $units[$name] = $u
    }
    return @{ Units = $units; ByFp = $byFp }
}

# The units reachable from the workspace units built since $since, plus the newest of each
# target, once checked and once built ($checked: the hashes of checks). Not by cargo's profile
# hash: a profile setting changed would keep every older build as the newest of its own kind.
function Get-Live($graph, [DateTime]$since, $checked) {
    $units = $graph.Units
    $newest = @{}
    foreach ($u in $units.Values) {
        if (-not ($u.Local -and $u.Fp)) { continue }
        $u.Family = "$($u.Pkg)|$($u.Kind)|$($checked.ContainsKey($u.Hash))"
        if (-not $newest.ContainsKey($u.Family) -or $units[$newest[$u.Family]].Time -lt $u.Time) { $newest[$u.Family] = $u.Name }
    }
    $live = @{}
    $stack = New-Object Collections.Stack
    foreach ($u in $units.Values) {
        if (-not ($u.Local -and $u.Fp)) { continue }
        if ($u.Time -ge $since -or $newest[$u.Family] -eq $u.Name) { $stack.Push($u.Name) }
    }
    while ($stack.Count -gt 0) {
        $n = $stack.Pop()
        if ($live.ContainsKey($n)) { continue }
        $live[$n] = $true
        foreach ($fp in $units[$n].Deps) {
            if ($graph.ByFp.ContainsKey($fp)) { foreach ($m in $graph.ByFp[$fp]) { if (-not $live.ContainsKey($m)) { $stack.Push($m) } } }
        }
    }
    return $live
}

function Prune-Profile([string]$profileDir, [double]$windowHours) {
    $since = $now.AddHours(-$windowHours)
    $script:unreadable = 0
    $graph = Read-Units $profileDir
    # A check (clippy, cargo check) leaves only an .rmeta; a build leaves an .rlib, .exe or .dll,
    # or for bins and examples nothing with a hash at all (they are named a1pa.exe, smoke.exe).
    $rmeta = @{}
    $binary = @{}
    foreach ($sub in @("deps", "examples")) {
        $dir = Join-Path $profileDir $sub
        if (-not [IO.Directory]::Exists($dir)) { continue }
        foreach ($f in [IO.Directory]::GetFiles($dir)) {
            $m = [regex]::Match($f, '-([0-9a-f]{16})\.(rlib|exe|dll|rmeta)$')
            if (-not $m.Success) { continue }
            if ($m.Groups[2].Value -eq "rmeta") { $rmeta[$m.Groups[1].Value] = $true } else { $binary[$m.Groups[1].Value] = $true }
        }
    }
    $checked = @{}
    foreach ($h in $rmeta.Keys) { if (-not $binary.ContainsKey($h)) { $checked[$h] = $true } }
    $live = Get-Live $graph $since $checked
    $doomed = @{}
    foreach ($u in $graph.Units.Values) {
        if (-not $live.ContainsKey($u.Name) -and $u.Time -lt $grace) { $doomed[$u.Hash] = $u.Name }
    }
    $known = @{}
    foreach ($u in $graph.Units.Values) { $known[$u.Hash] = $true }
    # Targets live units build: their copies without a hash (target\debug\a1pa.exe,
    # examples\x.exe, libx.rlib) stay, since cargo rebuilds a unit whose copy is missing.
    $liveNames = @{}
    foreach ($n in $live.Keys) {
        $m = [regex]::Match($graph.Units[$n].Kind, '^(?:test-integration-test|test-lib|test-bin|test-example|test-bench|example|bench|bin|lib)-(.+)$')
        if ($m.Success) { $liveNames[$m.Groups[1].Value.Replace("-", "_")] = $true }
    }
    # A fingerprint that could not be read leaves the graph incomplete: this time only what
    # interrupted builds left goes, and the incremental state.
    $partial = $script:unreadable -gt 0
    if ($partial) { $doomed = @{} }

    # Outputs: named <crate>-<hash>.<ext>, the hash of the unit's fingerprint dir. Bins and examples
    # are named without a hash, and the profile dir's root holds copies of the latest outputs: those
    # go only when no live unit builds a target of that name, and are older than the window.
    foreach ($sub in @("deps", "examples", "")) {
        $dir = if ($sub) { Join-Path $profileDir $sub } else { $profileDir }
        if (-not [IO.Directory]::Exists($dir)) { continue }
        $info = New-Object IO.DirectoryInfo $dir
        $entries = if ($sub) { $info.GetFileSystemInfos() } else { $info.GetFiles() }
        foreach ($e in $entries) {
            $fn = $e.Name
            if ($fn -eq ".cargo-lock" -or $e.LastWriteTimeUtc -ge $grace) { continue }
            # The dictation engine's libraries, copied beside the binaries by the engine's build
            # script and dated as their source: a binary run without a build needs them.
            if ($fn -match '^(lib)?(transcribe|ggml)([-.][0-9A-Za-z_.-]*)?\.(dll|so)(\.[0-9.]+)?$') { continue }
            $m = [regex]::Match($fn, '-([0-9a-f]{16})(\.|$)')
            if ($fn -match '\.(o|obj)$|\.rcgu\.|^rmeta[0-9A-Za-z]+$|^rustc[0-9A-Za-z]+$') {
                # Left by a build that was interrupted: never read again.
                $b = Remove-Entry $e.FullName $e
                if ($b -ge 0) { $stats.junk++; $stats.junkBytes += $b }
            } elseif ($partial) {
                continue
            } elseif ($sub -and $m.Success) {
                $h = $m.Groups[1].Value
                if ($doomed.ContainsKey($h) -or -not $known.ContainsKey($h)) {
                    $b = Remove-Entry $e.FullName $e
                    if ($b -ge 0) { $stats.unitBytes += $b }
                }
            } elseif ($e.LastWriteTimeUtc -lt $since) {
                $stem = ([IO.Path]::GetFileNameWithoutExtension($fn)).Replace("-", "_")
                if ($liveNames.ContainsKey($stem) -or ($stem.StartsWith("lib") -and $liveNames.ContainsKey($stem.Substring(3)))) { continue }
                $b = Remove-Entry $e.FullName $e
                if ($b -ge 0) { $stats.unitBytes += $b }
            }
        }
    }
    foreach ($hash in @($doomed.Keys)) {
        $name = $doomed[$hash]
        foreach ($p in @((Join-Path $profileDir ".fingerprint\$name"), (Join-Path $profileDir "build\$name"))) {
            if ([IO.Directory]::Exists($p)) { $b = Remove-Entry $p "unit"; if ($b -ge 0) { $stats.unitBytes += $b } }
        }
        $stats.units++
    }
    # Build script dirs whose unit is gone.
    $build = Join-Path $profileDir "build"
    if ([IO.Directory]::Exists($build) -and -not $partial) {
        foreach ($d in [IO.Directory]::GetDirectories($build)) {
            $m = [regex]::Match([IO.Path]::GetFileName($d), '-([0-9a-f]{16})$')
            if ($m.Success -and -not $known.ContainsKey($m.Groups[1].Value) -and [IO.Directory]::GetLastWriteTimeUtc($d) -lt $grace) {
                $b = Remove-Entry $d "unit"; if ($b -ge 0) { $stats.unitBytes += $b }
            }
        }
    }

    # Incremental state: one dir per crate and build kind, holding rustc's sessions.
    $incr = Join-Path $profileDir "incremental"
    if ([IO.Directory]::Exists($incr)) {
        $groups = @{}
        foreach ($d in [IO.Directory]::GetDirectories($incr)) {
            $crate = [IO.Path]::GetFileName($d) -replace '-[^-]+$', ''
            if (-not $groups.ContainsKey($crate)) { $groups[$crate] = New-Object Collections.ArrayList }
            [void]$groups[$crate].Add(@{ Path = $d; Time = (Get-Newest $d) })
        }
        foreach ($list in $groups.Values) {
            $rank = 0
            foreach ($x in ($list | Sort-Object { $_.Time } -Descending)) {
                $rank++
                if ($x.Time -lt $grace -and ($x.Time -lt $since -or $rank -gt $keepIncremental)) {
                    $b = Remove-Entry $x.Path "incremental"
                    if ($b -ge 0) { $stats.incr++; $stats.incrBytes += $b }
                }
            }
        }
    }
}

# rd goes on past a file a running program holds; what is left is retried next time.
function Clear-Trash {
    if ($DryRun -or -not [IO.Directory]::Exists($trash)) { return }
    & cmd.exe /d /c rd /s /q $trash 2>$null | Out-Null
}

# One prune at a time.
try {
    $mutex = [IO.File]::Open((Join-Path $Target ".prune-lock"), [IO.FileMode]::OpenOrCreate, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
} catch {
    Say "prune-target: another prune is running"
    exit 0
}

try {
    # What an earlier run could not delete.
    Clear-Trash

    # Extra target dirs: a dir right under the target dir that cargo built in.
    foreach ($d in [IO.Directory]::GetDirectories($Target)) {
        if ($d -eq $trash) { continue }
        if ([IO.Directory]::Exists((Join-Path $d ".fingerprint"))) { continue }
        $profiles = @(Get-ProfileDirs $d)
        $isTarget = Test-TargetDir $d
        # A <triple> dir of the target dir itself is pruned with its profile dirs below.
        if ([IO.Path]::GetFileName($d) -match '^[a-z0-9_]+(-[a-z0-9_.]+){2,3}$' -and -not $isTarget) { continue }
        if (-not ($isTarget -or $profiles.Count -gt 0)) { continue }
        $newest = Get-Newest $d
        foreach ($p in $profiles) {
            foreach ($s in @($p, (Join-Path $p "deps"), (Join-Path $p ".fingerprint"), (Join-Path $p "incremental"), (Join-Path $p "build"))) {
                if ([IO.Directory]::Exists($s)) { $t = Get-Newest $s; if ($t -gt $newest) { $newest = $t } }
            }
        }
        if ($newest -ge $now.AddHours(-$Hours)) { continue }
        $locks = @()
        $busy = $false
        foreach ($p in $profiles) { $l = Lock-Build $p 0; if ($l) { $locks += $l } else { $busy = $true } }
        if (-not $busy) {
            foreach ($l in $locks) { $l.Dispose() }
            $locks = @()
            $b = Remove-Entry $d "extra"
            if ($b -ge 0) { $stats.extra += [IO.Path]::GetFileName($d); $stats.extraBytes += $b }
        } else {
            $stats.busy += [IO.Path]::GetFileName($d)
        }
        foreach ($l in $locks) { $l.Dispose() }
    }

    # The target dir's own profile dirs.
    foreach ($p in @(Get-ProfileDirs $Target)) {
        $lock = Lock-Build $p $Wait
        if (-not $lock) { $stats.busy += [IO.Path]::GetFileName($p); $mainBusy = $true; continue }
        try {
            $window = $Days * 24
            Prune-Profile $p $window
            # Past the budget, older builds go first, down to the newest build of each target.
            while ($MaxGB -gt 0 -and -not $DryRun -and ((Get-Bytes $p) / 1GB) -gt $MaxGB -and $window -gt 0) {
                $window = if ($window -gt 1) { [math]::Floor($window / 2) } else { 0 }
                Prune-Profile $p $window
            }
        } finally {
            $lock.Dispose()
        }
    }

    Clear-Trash
} finally {
    $mutex.Dispose()
}

$total = $stats.unitBytes + $stats.incrBytes + $stats.junkBytes + $stats.extraBytes
$free = Get-Free
# Due again in 6 hours, unless a profile dir was busy: then the next call tries again.
if (-not $DryRun -and -not $mainBusy) { try { [IO.File]::WriteAllText($stamp, $free.ToString()) } catch { } }
$verb = if ($DryRun) { "would free" } else { "freed" }
$line = "prune-target: {0} {1:N1} GB in {2:N0} s (stale units {3:N1} GB, incremental {4:N1} GB in {5} dirs, interrupted builds {6:N1} GB, extra target dirs {7:N1} GB{8}); {9:N0} GB free" -f `
    $verb, ($total / 1GB), $started.Elapsed.TotalSeconds, ($stats.unitBytes / 1GB), ($stats.incrBytes / 1GB), $stats.incr, ($stats.junkBytes / 1GB), ($stats.extraBytes / 1GB), `
    $(if ($stats.extra.Count) { ": " + ($stats.extra -join ", ") } else { "" }), ($free / 1GB)
if ($stats.busy.Count) { $line += "; in use, left as is: " + ($stats.busy -join ", ") }
if ($stats.failed) { $line += "; $($stats.failed) entries held open, retried next time" }
# Run from tools/cargo.ps1, it speaks only when it freed something worth a line.
if (-not $IfDue -or $total -ge 100MB) { Say $line }
if (-not $DryRun) {
    try { Add-Content -Path (Join-Path $Target "prune.log") -Value ("{0:yyyy-MM-dd HH:mm} {1}" -f (Get-Date), $line) } catch { }
}
