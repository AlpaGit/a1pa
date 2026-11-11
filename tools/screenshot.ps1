# Launches a1pa on a reproducible scenario, captures its window, saves a PNG, closes it.
#
# It never disturbs the person using the machine: the window is sent off-screen without being
# activated, input is played inside the app (A1PA_SCRIPT), and the system's keyboard, mouse and
# foreground window are never touched.
#
# Usage:
#   powershell -File tools/screenshot.ps1 -Scenario empty -Theme dark
#   powershell -File tools/screenshot.ps1 -Scenario chat -Theme light -Width 720 -Height 520 -Script "type:hello|keys:enter|wait:900"
#   powershell -File tools/screenshot.ps1 -Scenario chat -Script "keys:ctrl-shift-g|wait:1500|click:935,103|wait:500"
#   powershell -File tools/screenshot.ps1 -Scenario chat -Folder "C:\work\app;C:\work\site" -Script "keys:ctrl-shift-g|wait:1500"
#
# -Folder: the folders the shown conversation works in (git panel), separated by ";".
#
# -Script steps, separated by "|":
#   "keys:ctrl-k enter"   GPUI keystrokes, separated by spaces (ctrl-, shift-, alt-; enter, escape, up…)
#   "type:some text"      typed as is
#   "click:x,y", "move:x,y"  logical pixels from the window's top-left corner
#   "rclick:x,y"          a click of the right button
#   "wheel:x,y,n"         the wheel turned n notches at (x, y), up when positive; a fraction of a
#                         notch is a precise touchpad's small step
#   "syskey:alt-space"    a key as the system hands it: the log printed at the end says
#                         whether the app kept it ("app") or left it to the system
#   "wait:ms"
#
# -Probe "x,y;x,y": after the script, asks the window what the system would find at each point
# (logical pixels, as for "click:"): the pointer is moved there inside the app, then the window
# answers WM_NCHITTEST, as for a real pointer, and the answer is printed ("caption" moves the
# window, "close", "max", "min" are its buttons, "client" is the app's own).
#
# -First: the very first image the window shows, captured as soon as it is on (off-screen) and
# not cloaked, without waiting for the app to settle or play a script.
#
# The app reads A1PA_DATA (a throwaway data dir), A1PA_THEME, A1PA_SCENARIO, A1PA_WINDOW ("WxH"),
# A1PA_FOLDER (from -Folder), A1PA_SCRIPT and A1PA_CAPTURE (its window never meets the user).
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
if ((Test-Path $data) -and -not $KeepData) { Remove-Item -Recurse -Force $data }
$done = Join-Path $outDir "done-$Name"
if (Test-Path $done) { Remove-Item -Force $done }

Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class Win {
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
        EnumWindows((h, p) => {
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
# The folders the shown conversation works in (git panel), separated by ";"; empty: none.
if ($Folder) {
    $env:A1PA_FOLDER = (($Folder -split ';' | Where-Object { $_.Trim() }) | ForEach-Object { (Resolve-Path $_.Trim()).Path }) -join ';'
} else { Remove-Item Env:A1PA_FOLDER -ErrorAction SilentlyContinue }
# The app waits, plays the steps, then writes the done file.
$env:A1PA_SCRIPT = "wait:$WaitMs" + $(if ($Script) { "|$Script" } else { "" })
$env:A1PA_SCRIPT_DONE = $done
$log = Join-Path $outDir "log-$Name.txt"
if (Test-Path $log) { Remove-Item -Force $log }
$env:A1PA_SCRIPT_LOG = $log

# The user's window in front now must still be in front at the end.
$front = [Win]::GetForegroundWindow()

# Started hidden (no console flashes either), then shown off-screen without activation.
$proc = Start-Process -FilePath $Exe -PassThru -WindowStyle Hidden
# The process whose window is captured: the one started, or, for a new version on trial in an
# install (crates/engine/src/versions.rs), the run it starts at the same path once it has left.
$app = $proc
$exeFull = (Resolve-Path -LiteralPath $Exe).Path
try {
    $deadline = (Get-Date).AddSeconds(20)
    $hwnd = [IntPtr]::Zero
    while ((Get-Date) -lt $deadline) {
        if ($app.HasExited) {
            # Only the launcher's own run: another agent's capture of the same exe is never taken.
            $next = Get-CimInstance Win32_Process -Filter "ParentProcessId = $($proc.Id)" -ErrorAction SilentlyContinue |
                ForEach-Object { Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue } |
                Where-Object { try { $_.Path -eq $exeFull } catch { $false } } | Select-Object -First 1
            if ($app -eq $proc -and $proc.ExitCode -eq 0 -and $next) { $app = $next } else { break }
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
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
    if ($app -ne $proc -and -not $app.HasExited) { Stop-Process -Id $app.Id -Force }
    if (Test-Path $done) { Remove-Item -Force $done }
}
