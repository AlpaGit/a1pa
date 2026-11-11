# Runs cargo inside the MSVC developer environment, then keeps the target dir bounded.
#
# rustc finds MSVC through vswhere; on machines where Visual Studio's instance registry is
# missing (vswhere lists nothing), the linker is not found. This script locates vcvars64.bat
# itself, imports the environment it sets, then forwards every argument to cargo. vcvars64.bat
# takes about 3 s, so what it adds is kept in target/.msvc-env and reused while the toolset it
# names is still installed.
#
# Clippy and check run incremental (see below). After cargo, tools/prune-target.ps1 runs when due
# (every 6 hours, or once the drive lost 20 GB), in this same process: no window, nothing left
# running.
#
# Usage: powershell -File tools/cargo.ps1 build --workspace --all-targets

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot

function Find-Vcvars {
    $roots = @("${env:ProgramFiles}\Microsoft Visual Studio", "${env:ProgramFiles(x86)}\Microsoft Visual Studio")
    foreach ($root in $roots) {
        if (-not (Test-Path $root)) { continue }
        $found = Get-ChildItem -Path $root -Recurse -Filter vcvars64.bat -ErrorAction SilentlyContinue |
            Where-Object { Test-Path (Join-Path $_.Directory.Parent.Parent.FullName "Tools\MSVC") } |
            Sort-Object FullName -Descending | Select-Object -First 1
        if ($found) { return $found.FullName }
    }
    return $null
}

# Lines "set NAME=value", or "wrap NAME=before|after" for the lists vcvars extends on both sides
# of what was there (PATH, LIB, INCLUDE...), so the caller's own entries stay ("|" is never in a
# path).
function Import-MsvcEnv([string[]]$lines) {
    foreach ($line in $lines) {
        $m = [regex]::Match($line, '^(set|wrap) ([^=]+)=(.*)$')
        if (-not $m.Success) { continue }
        $name = $m.Groups[2].Value
        $value = $m.Groups[3].Value
        if ($m.Groups[1].Value -eq "wrap") {
            $bar = $value.IndexOf("|")
            $value = $value.Substring(0, $bar) + [Environment]::GetEnvironmentVariable($name, "Process") + $value.Substring($bar + 1)
        }
        [Environment]::SetEnvironmentVariable($name, $value, "Process")
    }
}

if (-not $env:VCToolsInstallDir) {
    $cache = Join-Path $repo "target\.msvc-env"
    $lines = @()
    if (Test-Path $cache) {
        $lines = @([IO.File]::ReadAllLines($cache))
        $tools = $lines | Where-Object { $_ -like "set VCToolsInstallDir=*" } | Select-Object -First 1
        if ($lines[-1] -ne "end" -or -not $tools -or -not (Test-Path $tools.Substring(22))) { $lines = @() }
    }
    if (-not $lines.Count) {
        $vcvars = Find-Vcvars
        if ($vcvars) {
            $before = @{}
            foreach ($l in (cmd /c set)) { $eq = $l.IndexOf("="); if ($eq -gt 0) { $before[$l.Substring(0, $eq)] = $l.Substring($eq + 1) } }
            foreach ($l in (cmd /c "`"$vcvars`" >nul 2>&1 && set")) {
                $eq = $l.IndexOf("=")
                if ($eq -le 0) { continue }
                $name = $l.Substring(0, $eq)
                $value = $l.Substring($eq + 1)
                $old = $before[$name]
                if ($old -eq $value) { continue }
                $at = if ($old) { $value.IndexOf($old) } else { -1 }
                if ($at -ge 0) { $lines += "wrap $name=" + $value.Substring(0, $at) + "|" + $value.Substring($at + $old.Length) }
                else { $lines += "set $name=$value" }
            }
            $lines += "end"
            try {
                New-Item -ItemType Directory -Force (Split-Path $cache) | Out-Null
                $tmp = "$cache.$PID"
                [IO.File]::WriteAllLines($tmp, [string[]]$lines)
                Move-Item -Force $tmp $cache
            } catch { }
        }
    }
    Import-MsvcEnv $lines
}

# The dictation engine (transcribe.cpp) is built by CMake. Visual Studio's own CMake and Ninja
# (its C++ CMake tools) are taken when the PATH has none, with the Ninja generator: CMake's Visual
# Studio generator does not find every Build Tools install, and Ninja builds in the MSVC
# environment loaded above.
if ($env:VSINSTALLDIR) {
    $vsCmake = Join-Path $env:VSINSTALLDIR "Common7\IDE\CommonExtensions\Microsoft\CMake"
    if (-not (Get-Command cmake -ErrorAction SilentlyContinue) -and (Test-Path "$vsCmake\CMake\bin\cmake.exe")) {
        $env:PATH = "$vsCmake\CMake\bin;" + $env:PATH
    }
    if (-not (Get-Command ninja -ErrorAction SilentlyContinue) -and (Test-Path "$vsCmake\Ninja\ninja.exe")) {
        $env:PATH = "$vsCmake\Ninja;" + $env:PATH
    }
    if (-not $env:CMAKE_GENERATOR -and (Get-Command ninja -ErrorAction SilentlyContinue)) { $env:CMAKE_GENERATOR = "Ninja" }
}

# Builds are not incremental (Cargo.toml: faster and a third of the disk), but checks are: clippy
# and check only run the front end, where the incremental cache saves time. Checked and built
# units are separate, so the two never rebuild each other.
$sub = $args | Where-Object { $_ -notmatch '^[-+]' } | Select-Object -First 1
if (($sub -eq "clippy" -or $sub -eq "check") -and -not $env:CARGO_INCREMENTAL) { $env:CARGO_INCREMENTAL = "1" }

& cargo @args
$code = $LASTEXITCODE

try { & (Join-Path $PSScriptRoot "prune-target.ps1") -IfDue } catch { }
exit $code
