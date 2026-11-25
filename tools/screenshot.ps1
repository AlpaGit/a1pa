# Launches a1pa on a reproducible scenario, captures its window, saves a PNG, closes it.
#
# The app and its descendants start on the bench's separate Win32 desktop, never switched to
# the input desktop. Input is played inside the app (A1PA_SCRIPT); the system keyboard, pointer
# and foreground window are never touched. Capture still uses the app's verified PrintWindow path.
#
# Usage:
#   powershell -File tools/screenshot.ps1 -Scenario empty -Theme dark
#   powershell -File tools/screenshot.ps1 -Scenario chat -Theme light -Width 720 -Height 520 -Script "type:hello|keys:enter|wait:900"
#   powershell -File tools/screenshot.ps1 -Scenario chat -Script "keys:ctrl-shift-g|wait:1500|click:935,103|wait:500"
#   powershell -File tools/screenshot.ps1 -Scenario chat -Folder "C:\work\app;C:\work\site" -Script "keys:ctrl-shift-g|wait:1500"
#
# -Folder: the folders the shown conversation works in (git panel), separated by ";". With
# A1PA_DEMO_FOLDERS=1 in the environment, the demo agent stops on one that is not there, as a
# coding agent does, and the turn waits for it (its waiting line).
#
# -Script steps, separated by "|":
#   "keys:ctrl-k enter"   GPUI keystrokes, separated by spaces (ctrl-, shift-, alt-; enter, escape, up…)
#   "type:some text"      typed as is
#   "click:x,y", "move:x,y"  logical pixels from the window's top-left corner
#   "rclick:x,y"          a click of the right button
#   "wheel:x,y,n"         the wheel turned n notches at (x, y), up when positive; a fraction of a
#                         notch is a precise touchpad's small step
#   "mclick:x,y"          a quick click of the middle button: autoscroll, until the next press,
#                         key or turn of the wheel ("move:" then drives it)
#   "mpress:x,y", "mrelease:x,y"  the middle button held down and let go ("move:" drags it);
#                         a click on a link of a reply needs "mpress:|wait:150|mrelease:" (a
#                         quick click's release comes before the link hears its press), and a
#                         selection "press:|wait:150|drag:|wait:150|..." likewise
#   "back:x,y", "forward:x,y"  a click of the mouse's side buttons (the fourth and fifth)
#   "keystate:ctrl"       modifiers held as the system's keyboard state says ("keystate:" lets
#                         go): "keystate:ctrl|wheel:x,y,1|keystate:" is the wheel with Ctrl held
#   "altcode:0233"        an Alt code typed on the keypad as the system hands it (Alt held, the
#                         digits, Alt let go): é in the focused field
#   "caret:"              where the system's caret is (what Win+. and input methods look for),
#                         written to the log printed at the end
#   "activate:"           the window told it is active, as when the user brings it forward
#                         (nothing comes to the front): GPUI sends no focus event to an inactive
#                         window, and a capture's window is one otherwise
#   "syskey:alt-space"    a key as the system hands it: the log printed at the end says
#                         whether the app kept it ("app") or left it to the system
#   "wait:ms"
#
# -Probe "x,y;x,y": after the script, asks the window what the system would find at each point
# (logical pixels, as for "click:"): the pointer is moved there inside the app, then the window
# answers WM_NCHITTEST, as for a real pointer, and the answer is printed ("caption" moves the
# window, "close", "max", "min" are its buttons, "client" is the app's own).
#
# -KeepData: the run starts from the data folder an earlier run of the same name kept, and keeps
# its own at the end; without it, the folder is made fresh and removed once the capture is done.
# A run that a later one carries on passes it too.
#
# -First: the very first image the window shows, captured as soon as it is on (off-screen) and
# not cloaked, without waiting for the app to settle or play a script.
#
# The app reads A1PA_DATA (a throwaway data dir), A1PA_THEME, A1PA_SCENARIO, A1PA_WINDOW ("WxH"),
# A1PA_FOLDER (from -Folder), A1PA_SCRIPT and A1PA_CAPTURE (its window never meets the user).
# Once its steps are played, it writes what they changed (settings, metas, drafts) before its done
# file: the process is stopped right after the capture, and a -KeepData run carries all of it.
# Captures land in target/screenshots/: read them before delivering.

param(
    [string]$Scenario = "empty",
    [ValidateSet("light", "dark")][string]$Theme = "light",
    [int]$Width = 1200,
    [int]$Height = 800,
    # Time for the app to settle before the script starts.
    [int]$WaitMs = 2500,
    [string]$Script = "",
    [string]$Folder = "",
    [string]$Exe = "",
    [string]$Name = "",
    # The interface's language ("fr", "en"); empty: the system's, or the one picked in settings.
    [string]$Lang = "",
    [switch]$KeepData,
    [switch]$First,
    [string]$Probe = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if (-not $Exe) { $Exe = Join-Path $root "target\debug\a1pa.exe" }
if (-not (Test-Path $Exe)) { throw "Build the app first (tools/cargo.ps1 build --workspace --all-targets): $Exe not found" }

$outDir = Join-Path $root "target\screenshots"
New-Item -ItemType Directory -Force $outDir | Out-Null
if (-not $Name) { $Name = "$Scenario-$Theme-${Width}x${Height}" }
$out = Join-Path $outDir "$Name.png"
$data = Join-Path $outDir "data-$Name"
$resolvedData = [System.IO.Path]::GetFullPath($data)
$screenshotsRoot = [System.IO.Path]::GetFullPath($outDir).TrimEnd('\') + '\'
if (-not $resolvedData.StartsWith($screenshotsRoot, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "The capture data directory must stay in target/screenshots"
}

# The processes that work in this capture's data folder: the browser a1pa started for it (its
# profile lives there) and its helpers. Found by that folder in their command line, never by a
# program's name, so no other Edge of the machine is touched; each pinned by its handle at once
# and checked against its creation time, so a reused pid is never taken.
$dataNeedle = $resolvedData.TrimEnd('\') + '\'
function Get-DataProcesses {
    # WQL narrows on the folder's name (its wildcards escaped); the exact path is checked after.
    $leaf = ("data-$Name" -replace '([\[_%])', '[$1]') -replace "'", "\'"
    Get-CimInstance Win32_Process -Filter "CommandLine LIKE '%$leaf%'" -ErrorAction SilentlyContinue |
        Where-Object {
            $_.ProcessId -ne $PID -and $_.CommandLine -and
            $_.CommandLine.IndexOf($dataNeedle, [System.StringComparison]::OrdinalIgnoreCase) -ge 0
        } |
        ForEach-Object {
            $record = $_
            $candidate = Get-Process -Id $record.ProcessId -ErrorAction SilentlyContinue
            if ($candidate) {
                try {
                    $pinned = $candidate.Handle
                    if ([Math]::Abs(($candidate.StartTime - $record.CreationDate).TotalMilliseconds) -lt 1) {
                        $candidate
                    } else { $candidate.Dispose() }
                } catch { $candidate.Dispose() }
            }
        }
}

# Removes the data folder once nothing works in it any more. The browser a1pa started ends a
# moment after the app (a1pa's guard finishes it), and its files hold the folder until then:
# its processes are waited for by their handles (no polling), `Wait` in all; then those that
# can be finished are (the browser itself: they belong to this capture alone), and the rest
# get `Wait` more. Its sandboxed helpers refuse to be finished from outside ("Access is
# denied") and end only once their browser is gone. Windows lets go of a dead process's files
# a moment later too, so the removal is tried a few times, looking again only after a failure.
function Wait-Exits([object[]]$Processes, [int]$Wait) {
    $until = [DateTime]::UtcNow.AddMilliseconds($Wait)
    foreach ($p in $Processes) {
        $ms = [Math]::Max(0, [int]($until - [DateTime]::UtcNow).TotalMilliseconds)
        try { $p.WaitForExit($ms) | Out-Null } catch { }
    }
}
function Remove-CaptureData([int]$Wait = 5000) {
    for ($try = 1; $try -le 5; $try++) {
        $left = @(Get-DataProcesses)
        if ($left.Count) {
            $from = [DateTime]::UtcNow
            Wait-Exits $left $Wait
            $finished = 0
            foreach ($p in $left) {
                try { if (-not $p.HasExited) { $p.Kill(); $finished++ } } catch { }
            }
            Wait-Exits $left $Wait
            $stayed = @($left | Where-Object { -not $_.HasExited }).Count
            $names = ($left | ForEach-Object { "$($_.ProcessName) $($_.Id)" }) -join ", "
            $took = [int]([DateTime]::UtcNow - $from).TotalMilliseconds
            Write-Output "capture: waited $took ms for what worked in its data folder ($names): $finished finished, $stayed still there"
            foreach ($p in $left) { $p.Dispose() }
        }
        try {
            Remove-Item -LiteralPath $resolvedData -Recurse -Force -ErrorAction Stop
            return
        } catch {
            if ($try -eq 5) { Write-Warning "Could not remove the capture data folder: $_"; return }
            Start-Sleep -Milliseconds (100 * $try)
        }
    }
}

if ((Test-Path $data) -and -not $KeepData) { Remove-CaptureData }
$done = Join-Path $outDir "done-$Name"
if (Test-Path $done) { Remove-Item -Force $done }

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class Win {
    static IntPtr desktop;
    static bool ownsDesktop;
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct STARTUP {
        public int size; public string reserved, desktop, title; public int x, y, width, height, charsX, charsY, fill, flags;
        public short show, reservedLength; public IntPtr reservedBytes, input, output, error;
    }
    [StructLayout(LayoutKind.Sequential)] struct PROCESS { public IntPtr process, thread; public int pid, tid; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateDesktopW(string name, IntPtr device, IntPtr mode, uint flags, uint access, IntPtr attributes);
    [DllImport("user32.dll", SetLastError = true)] static extern bool CloseDesktop(IntPtr desktop);
    [DllImport("user32.dll", SetLastError = true)] static extern bool EnumDesktopWindows(IntPtr desktop, EnumProc callback, IntPtr data);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool CreateProcessW(string app, System.Text.StringBuilder line, IntPtr processAttributes, IntPtr threadAttributes, bool inherit, uint flags, IntPtr environment, string cwd, ref STARTUP startup, out PROCESS process);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("kernel32.dll", SetLastError = true)] static extern uint ResumeThread(IntPtr thread);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool TerminateProcess(IntPtr process, uint code);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] static extern IntPtr GetThreadDesktop(uint thread);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool GetUserObjectInformationW(IntPtr handle, int index, System.Text.StringBuilder value, int length, out int needed);

    // The same desktop kind as agents use in the bench. It is never activated or switched.
    public static System.Diagnostics.Process Start(string exe) {
        string name = "a1pa-bench-screenshot-" + System.Diagnostics.Process.GetCurrentProcess().Id;
        IntPtr inherited = GetThreadDesktop(GetCurrentThreadId());
        var currentName = new System.Text.StringBuilder(256); int needed;
        if (GetUserObjectInformationW(inherited, 2, currentName, 512, out needed) && currentName.ToString().StartsWith("a1pa-bench-", StringComparison.Ordinal)) {
            desktop = inherited; name = currentName.ToString(); ownsDesktop = false;
        } else {
            desktop = CreateDesktopW(name, IntPtr.Zero, IntPtr.Zero, 0, 0x1ff, IntPtr.Zero); ownsDesktop = true;
            if (desktop == IntPtr.Zero) throw new System.ComponentModel.Win32Exception();
        }
        var startup = new STARTUP(); startup.size = Marshal.SizeOf(startup); startup.desktop = name;
        PROCESS process;
        if (!CreateProcessW(exe, new System.Text.StringBuilder("\"" + exe + "\""), IntPtr.Zero, IntPtr.Zero, false, 0x08000004, IntPtr.Zero, null, ref startup, out process)) {
            int error = Marshal.GetLastWin32Error(); Finish();
            throw new System.ComponentModel.Win32Exception(error);
        }
        System.Diagnostics.Process started = null;
        try {
            // Pin its handle while suspended: even an immediate launcher exit keeps its code
            // and identity available, and its pid cannot be reused during this capture.
            started = System.Diagnostics.Process.GetProcessById(process.pid);
            var pinned = started.Handle;
            if (ResumeThread(process.thread) == uint.MaxValue) throw new System.ComponentModel.Win32Exception();
            return started;
        } catch {
            try {
                TerminateProcess(process.process, 1);
                if (started != null) started.Dispose();
            } finally { Finish(); }
            throw;
        } finally {
            CloseHandle(process.thread); CloseHandle(process.process);
        }
    }
    public static void Finish() {
        if (desktop != IntPtr.Zero && ownsDesktop) CloseDesktop(desktop);
        desktop = IntPtr.Zero; ownsDesktop = false;
    }
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
    [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, int attr, out RECT r, int size);
    [DllImport("dwmapi.dll", EntryPoint = "DwmGetWindowAttribute")] public static extern int DwmGetInt(IntPtr h, int attr, out int v, int size);
    // Whether the system composes the window yet (DWMWA_CLOAKED): a cloaked window shows nothing.
    public static bool Cloaked(IntPtr h) { int v; return DwmGetInt(h, 14, out v, 4) == 0 && v != 0; }
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    public delegate bool EnumProc(IntPtr h, IntPtr p);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr p);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);

    // The app's own window (GPUI's window class), shown or not: never its console or a helper.
    public static IntPtr MainOf(uint pid) {
        IntPtr best = IntPtr.Zero; long area = 0;
        EnumDesktopWindows(desktop, (h, p) => {
            uint owner; GetWindowThreadProcessId(h, out owner);
            if (owner != pid) return true;
            var name = new System.Text.StringBuilder(64);
            GetClassName(h, name, 64);
            if (name.ToString() != "Zed::Window") return true;
            PLACEMENT pl = new PLACEMENT(); pl.length = Marshal.SizeOf(typeof(PLACEMENT));
            GetWindowPlacement(h, ref pl);
            long a = (long)(pl.normal.Right - pl.normal.Left) * (pl.normal.Bottom - pl.normal.Top);
            if (a > area) { area = a; best = h; }
            return true;
        }, IntPtr.Zero);
        return best;
    }

    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct PLACEMENT {
        public int length, flags, showCmd; public POINT minPos, maxPos; public RECT normal;
    }
    [DllImport("user32.dll")] public static extern bool GetWindowPlacement(IntPtr h, ref PLACEMENT p);
    [DllImport("user32.dll")] public static extern bool SetWindowPlacement(IntPtr h, ref PLACEMENT p);

    [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")] public static extern IntPtr GetWindowLongPtr(IntPtr h, int i);
    [DllImport("user32.dll", EntryPoint = "SetWindowLongPtrW")] public static extern IntPtr SetWindowLongPtr(IntPtr h, int i, IntPtr v);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);

    // Never given the foreground: shown without activation is not enough, since closing or
    // minimizing the user's window hands the foreground to the next window in line. A window
    // that cannot be activated, at the bottom of the z-order and out of the taskbar, is never it.
    public static void Inert(IntPtr h) {
        long ex = GetWindowLongPtr(h, -20).ToInt64();                  // GWL_EXSTYLE
        long want = (ex | 0x08000000L | 0x80L) & ~0x40000L;            // +NOACTIVATE +TOOLWINDOW -APPWINDOW
        if (want != ex) SetWindowLongPtr(h, -20, new IntPtr(want));
        SetWindowPos(h, new IntPtr(1), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010); // HWND_BOTTOM, NOSIZE|NOMOVE|NOACTIVATE
    }

    // Off-screen and shown without activation, whether it started minimized or not: the window
    // keeps rendering for the capture, and the user's foreground window keeps the focus.
    public static void Away(IntPtr h) {
        PLACEMENT p = new PLACEMENT(); p.length = Marshal.SizeOf(typeof(PLACEMENT));
        if (!GetWindowPlacement(h, ref p)) return;
        Inert(h);
        int w = p.normal.Right - p.normal.Left, ht = p.normal.Bottom - p.normal.Top;
        p.normal.Left = -20000; p.normal.Top = -20000; p.normal.Right = -20000 + w; p.normal.Bottom = -20000 + ht;
        p.showCmd = 4; // SW_SHOWNOACTIVATE
        SetWindowPlacement(h, ref p);
        Inert(h);
    }

    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern IntPtr SendMessageTimeout(IntPtr h, uint m, IntPtr w, IntPtr l, uint flags, uint ms, out IntPtr result);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);

    static IntPtr Packed(int x, int y) { return new IntPtr(((y & 0xffff) << 16) | (x & 0xffff)); }

    // What the window answers the system at a point of its client area (device pixels), once the
    // app's pointer is there: the window's own hit test, as a real pointer would meet it.
    public static string HitAt(IntPtr h, int x, int y) {
        PostMessage(h, 0x0200, IntPtr.Zero, Packed(x, y));   // WM_MOUSEMOVE
        System.Threading.Thread.Sleep(200);
        POINT p = new POINT(); p.X = x; p.Y = y;
        ClientToScreen(h, ref p);
        IntPtr r;
        SendMessageTimeout(h, 0x0084, IntPtr.Zero, Packed(p.X, p.Y), 0x2, 2000, out r); // WM_NCHITTEST, SMTO_ABORTIFHUNG
        switch (r.ToInt64()) {
            case 1: return "client";
            case 2: return "caption";
            case 8: return "min";
            case 9: return "max";
            case 12: return "top";
            case 20: return "close";
            default: return "hit " + r.ToInt64();
        }
    }

    // Whether GPUI has given the window its own size yet (the width asked, in device pixels, plus
    // its invisible borders): moving it away before would keep the system's default size.
    public static bool Sized(IntPtr h, int logicalWidth) {
        PLACEMENT p = new PLACEMENT(); p.length = Marshal.SizeOf(typeof(PLACEMENT));
        if (!GetWindowPlacement(h, ref p)) return false;
        double expected = logicalWidth * GetDpiForWindow(h) / 96.0;
        int w = p.normal.Right - p.normal.Left;
        return w >= expected - 2 && w <= expected + 48;
    }

    public static bool IsAway(IntPtr h) {
        // A minimized or hidden window draws nothing: it must be shown (off-screen) first.
        if (IsIconic(h) || !IsWindowVisible(h)) return false;
        RECT r; GetWindowRect(h, out r);
        return r.Left < -10000 && (r.Right - r.Left) >= 200;
    }
}
"@
[Win]::SetProcessDPIAware() | Out-Null

$env:A1PA_DATA = $data
$env:A1PA_THEME = $Theme
if ($Lang) { $env:A1PA_LANG = $Lang } else { Remove-Item Env:A1PA_LANG -ErrorAction SilentlyContinue }
$env:A1PA_SCENARIO = $Scenario
$env:A1PA_WINDOW = "${Width}x${Height}"
# The app builds its window hidden, then shows it off-screen, unactivated, with no taskbar button
# and no Alt+Tab entry, from the start (`Away` below stays for a build without it).
$env:A1PA_CAPTURE = "1"
# The folders the shown conversation works in (git panel), separated by ";"; empty: none. One
# that is not there (a drive unplugged) is kept as given, made absolute: its state is captured too.
if ($Folder) {
    $env:A1PA_FOLDER = (($Folder -split ';' | Where-Object { $_.Trim() }) | ForEach-Object {
        $f = $_.Trim()
        if (Test-Path -LiteralPath $f) { (Resolve-Path -LiteralPath $f).Path } else { [IO.Path]::GetFullPath($f) }
    }) -join ';'
} else { Remove-Item Env:A1PA_FOLDER -ErrorAction SilentlyContinue }
# The app waits, plays the steps, then writes the done file.
$env:A1PA_SCRIPT = "wait:$WaitMs" + $(if ($Script) { "|$Script" } else { "" })
$env:A1PA_SCRIPT_DONE = $done
$log = Join-Path $outDir "log-$Name.txt"
if (Test-Path $log) { Remove-Item -Force $log }
$env:A1PA_SCRIPT_LOG = $log

# The user's window in front now must still be in front at the end.
$front = [Win]::GetForegroundWindow()

# STARTUPINFO.lpDesktop is set before any application code runs. Every descendant inherits it.
$exeFull = (Resolve-Path -LiteralPath $Exe).Path
$proc = [Win]::Start($exeFull)
# The process whose window is captured: the one started, or, for a new version on trial in an
# install (crates/engine/src/versions.rs), the run it starts at the same path once it has left.
$app = $proc
# Only direct children of our pinned launcher, born since it, at this exact executable. Pin
# each candidate before comparing its creation time, so pid reuse cannot turn cleanup into a
# request against an unrelated process. The window lookup below additionally checks our desktop.
function Get-CaptureChildren {
    Get-CimInstance Win32_Process -Filter "ParentProcessId = $($proc.Id)" -ErrorAction SilentlyContinue |
        Where-Object { $_.ExecutablePath -eq $exeFull -and $_.CreationDate -ge $proc.StartTime } |
        ForEach-Object {
            $record = $_
            $candidate = Get-Process -Id $record.ProcessId -ErrorAction SilentlyContinue
            if ($candidate) {
                try {
                    $pinned = $candidate.Handle
                    if ([Math]::Abs(($candidate.StartTime - $record.CreationDate).TotalMilliseconds) -lt 1 -and $candidate.Path -eq $exeFull) {
                        $candidate
                    } else { $candidate.Dispose() }
                } catch { $candidate.Dispose() }
            }
        }
}
try {
    $deadline = (Get-Date).AddSeconds(20)
    $hwnd = [IntPtr]::Zero
    while ((Get-Date) -lt $deadline) {
        if ($app.HasExited) {
            # Only the launcher's own run: another agent's capture of the same exe is never taken.
            $candidates = @(Get-CaptureChildren)
            $next = $candidates | Where-Object { [Win]::MainOf([uint32]$_.Id) -ne [IntPtr]::Zero } | Select-Object -First 1
            foreach ($candidate in $candidates) { if ($candidate -ne $next) { $candidate.Dispose() } }
            if ($app -eq $proc -and $proc.ExitCode -eq 0) {
                if ($next) {
                    Write-Output "capture: following launcher $($proc.Id), child $($next.Id) on the private desktop"
                    $app = $next
                } else { Start-Sleep -Milliseconds 15; continue }
            } else { break }
        }
        $hwnd = [Win]::MainOf([uint32]$app.Id)
        if ($hwnd -ne [IntPtr]::Zero -and [Win]::Sized($hwnd, $Width)) {
            if ([Win]::IsAway($hwnd)) { break }
            [Win]::Away($hwnd)
        }
        Start-Sleep -Milliseconds 15
    }
    if ($app.HasExited) { throw "The app exited early (code $($app.ExitCode))" }
    if ($hwnd -eq [IntPtr]::Zero) { throw "No window appeared within 20 s" }

    if ($First) {
        # The first image shown: as soon as the window is composed, nothing waited for.
        $from = Get-Date; $until = $from.AddSeconds(5)
        while ([Win]::Cloaked($hwnd) -and (Get-Date) -lt $until) { Start-Sleep -Milliseconds 1 }
        Write-Output ("cloaked for {0:N0} ms after it was shown" -f ((Get-Date) - $from).TotalMilliseconds)
    }
    $deadline = (Get-Date).AddSeconds(120)
    while (-not $First -and -not (Test-Path $done) -and (Get-Date) -lt $deadline -and -not $app.HasExited) {
        if (-not [Win]::IsAway($hwnd)) { [Win]::Away($hwnd) }
        Start-Sleep -Milliseconds 100
    }
    if (-not $First -and -not (Test-Path $done)) { throw "The app did not finish its script" }
    if (-not $First) { Start-Sleep -Milliseconds 300 }
    if (Test-Path $log) { Get-Content $log | ForEach-Object { Write-Output "script: $_" } }
    if ($Probe) {
        $scale = [Win]::GetDpiForWindow($hwnd) / 96.0
        foreach ($pt in ($Probe -split ';' | Where-Object { $_.Trim() })) {
            $xy = $pt.Split(',')
            $x = [int]([double]$xy[0] * $scale); $y = [int]([double]$xy[1] * $scale)
            Write-Output ("probe {0}: {1}" -f $pt.Trim(), [Win]::HitAt($hwnd, $x, $y))
        }
    }

    # The visible frame, without the invisible resize borders.
    $r = New-Object Win+RECT
    if ([Win]::DwmGetWindowAttribute($hwnd, 9, [ref]$r, 16) -ne 0) { [Win]::GetWindowRect($hwnd, [ref]$r) | Out-Null }
    $w = $r.Right - $r.Left; $h = $r.Bottom - $r.Top
    $full = New-Object Win+RECT
    [Win]::GetWindowRect($hwnd, [ref]$full) | Out-Null
    $fw = $full.Right - $full.Left; $fh = $full.Bottom - $full.Top

    $bmp = New-Object System.Drawing.Bitmap $fw, $fh
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $hdc = $g.GetHdc()
    [Win]::PrintWindow($hwnd, $hdc, 2) | Out-Null   # PW_RENDERFULLCONTENT: includes DirectX content
    $g.ReleaseHdc($hdc); $g.Dispose()

    $black = $true
    foreach ($p in @(@(0.5, 0.5), @(0.25, 0.25), @(0.75, 0.6), @(0.1, 0.9))) {
        $c = $bmp.GetPixel([int]($fw * $p[0]), [int]($fh * $p[1]))
        if ($c.R -gt 8 -or $c.G -gt 8 -or $c.B -gt 8) { $black = $false; break }
    }
    if ($black -and -not $First) { throw "The capture is black: the window did not render off-screen" }
    if ($First) {
        $c = $bmp.GetPixel([int]($fw * 0.5), [int]($fh * 0.5))
        Write-Output ("first image, center pixel: #{0:x2}{1:x2}{2:x2}" -f $c.R, $c.G, $c.B)
    }

    $crop = New-Object System.Drawing.Rectangle ($r.Left - $full.Left), ($r.Top - $full.Top), $w, $h
    $cropped = $bmp.Clone($crop, $bmp.PixelFormat)
    $bmp.Dispose()
    $cropped.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
    $cropped.Dispose()
    Write-Output $out
    if ([Win]::GetForegroundWindow() -eq $hwnd) { Write-Warning "The app took the foreground" }
    elseif ([Win]::GetForegroundWindow() -ne $front) { Write-Output "note: the foreground changed during the capture (the user, or another app)" }
} finally {
    # Find a child even when startup/following failed before $app adopted it. No process is
    # selected by name or path alone, and an existing user's instance cannot be its child.
    # Stop the launcher before the final child inventory: it cannot create a late child
    # between that inventory and its own exit. Its pinned handle still guards its pid.
    try { if (-not $proc.HasExited) { $proc.Kill(); $proc.WaitForExit(3000) | Out-Null } }
    catch { Write-Warning "Could not stop the capture launcher: $_" }
    $owned = @($proc, $app) + @(Get-CaptureChildren)
    foreach ($child in ($owned | Sort-Object Id -Unique)) {
        try { if (-not $child.HasExited) { $child.Kill(); $child.WaitForExit(3000) | Out-Null } }
        catch { Write-Warning "Could not stop capture process $($child.Id): $_" }
    }
    foreach ($child in $owned) { $child.Dispose() }
    [Win]::Finish()
    if (Test-Path $done) { Remove-Item -Force $done }
    # The data folder goes with its run (left behind, they fill gigabytes): kept only with
    # -KeepData, for a later run that carries it on.
    if (-not $KeepData -and (Test-Path $data)) { Remove-CaptureData }
}
