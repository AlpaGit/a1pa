# Paints the terminal's screens into images, colors and attributes included, without opening a
# window or a terminal (nothing takes the focus, the keyboard or the mouse).
#
# The terminal's view tests draw every state into a test buffer; with A1PA_TUI_SHOTS set they also
# write each screen they show as JSON (crates/tui/src/view/shots.rs). This script runs them, then
# paints each screen on common terminal palettes (Windows Terminal's Campbell, dark; One Half
# Light, light), cell by cell, with a monospace font. Block and line characters are drawn as
# shapes, so bars and half blocks join as they do in a terminal.
#
# Usage:
#   powershell -File tools/tui-shots.ps1                       # the default theme, both palettes
#   powershell -File tools/tui-shots.ps1 -Themes ansi,terminal,a1pa
#   powershell -File tools/tui-shots.ps1 -Filter picker -NoTest   # repaint what is there
#   powershell -File tools/tui-shots.ps1 -Themes a1pa -Signature blue   # another signature color
#
# Themes: ansi (the terminal's named colors), terminal (shades derived from the palette's own
# background and text), a1pa (a1pa's own dark palette on the dark terminal, light on the light).
# Signature: the signature color drawn (a preset's key, none, #rrggbb); red by default.
# Images land in target/tui-shots/<theme>-<palette>/ (<theme>-<signature>-<palette>/ with a
# signature): look at them before delivering.

param(
    [string[]]$Themes = @("ansi"),
    [string[]]$Palettes = @("campbell", "onehalflight"),
    # Test name filter (cargo test), and a filter on the screens painted.
    [string]$Filter = "view::tests",
    [string]$Only = "",
    [string]$Signature = "",
    [switch]$NoTest
)

$ErrorActionPreference = "Stop"
# "a,b" from a command line is one string: split it.
$Themes = @($Themes | ForEach-Object { $_ -split "," } | Where-Object { $_ })
$Palettes = @($Palettes | ForEach-Object { $_ -split "," } | Where-Object { $_ })
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root "target\tui-shots"
Add-Type -AssemblyName System.Drawing

$schemes = @{
    campbell     = @{
        bg = "#0C0C0C"; fg = "#CCCCCC"; dark = $true
        ansi = @("#0C0C0C", "#C50F1F", "#13A10E", "#C19C00", "#0037DA", "#881798", "#3A96DD", "#CCCCCC",
            "#767676", "#E74856", "#16C60C", "#F9F1A5", "#3B78FF", "#B4009E", "#61D6D6", "#F2F2F2")
    }
    onehalflight = @{
        bg = "#FAFAFA"; fg = "#383A42"; dark = $false
        ansi = @("#383A42", "#E45649", "#50A14F", "#C18301", "#0184BC", "#A626A4", "#0997B3", "#FAFAFA",
            "#4F525D", "#DF6C75", "#98C379", "#E4C07A", "#61AFEF", "#C577DD", "#56B5C2", "#FFFFFF")
    }
}

function Theme-Spec([string]$theme, $scheme) {
    switch ($theme) {
        "terminal" { return "terminal:$($scheme.bg):$($scheme.fg)" }
        "a1pa" { if ($scheme.dark) { return "a1pa-dark" } else { return "a1pa-light" } }
        default { return "ansi" }
    }
}

function Json-Dir([string]$spec) {
    return Join-Path $out ("json\" + ($spec -replace "[:#]", "_"))
}

# The tests, once per theme and palette whose drawing differs.
$runs = @()
foreach ($theme in $Themes) {
    foreach ($p in $Palettes) {
        $spec = Theme-Spec $theme $schemes[$p]
        $name = $theme
        if ($Signature) {
            $spec = "$spec,$Signature"
            $name = "$theme-" + ($Signature -replace "#", "")
        }
        $runs += [pscustomobject]@{ Theme = $name; Palette = $p; Spec = $spec; Json = (Json-Dir $spec) }
    }
}
if (-not $NoTest) {
    foreach ($spec in ($runs | Select-Object -ExpandProperty Spec -Unique)) {
        $json = Json-Dir $spec
        if (Test-Path $json) { Remove-Item -Recurse -Force $json }
        $env:A1PA_TUI_SHOTS = $json
        $env:A1PA_TUI_THEME = $spec
        # The workspace's one set of features (AGENTS.md §5): every library's tests, narrowed by
        # the filter to the terminal's view tests (another crate's test whose name matches runs
        # too, and paints nothing).
        & powershell -File (Join-Path $root "tools\cargo.ps1") test --workspace --lib -- $Filter --test-threads=1 | Out-Null
        if ($LASTEXITCODE -ne 0) { Write-Warning "some tests failed for theme $spec (screens painted anyway)" }
    }
    Remove-Item Env:A1PA_TUI_SHOTS, Env:A1PA_TUI_THEME -ErrorAction SilentlyContinue
}

function Parse-Hex([string]$h) {
    $v = [Convert]::ToInt32($h.Substring(1), 16)
    return [System.Drawing.Color]::FromArgb(($v -shr 16) -band 255, ($v -shr 8) -band 255, $v -band 255)
}

function Mix($a, $b, [double]$t) {
    return [System.Drawing.Color]::FromArgb(
        [int]($a.R + ($b.R - $a.R) * $t), [int]($a.G + ($b.G - $a.G) * $t), [int]($a.B + ($b.B - $a.B) * $t))
}

$cw = 9; $ch = 20
$font = New-Object System.Drawing.Font("Cascadia Mono", 15, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$bold = New-Object System.Drawing.Font("Cascadia Mono", 15, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
$italic = New-Object System.Drawing.Font("Cascadia Mono", 15, [System.Drawing.FontStyle]::Italic, [System.Drawing.GraphicsUnit]::Pixel)
$fmt = [System.Drawing.StringFormat]::GenericTypographic
$fmt.FormatFlags = $fmt.FormatFlags -bor [System.Drawing.StringFormatFlags]::NoClip

function Paint($file, $scheme, $png) {
    $s = Get-Content -Raw -Encoding UTF8 $file | ConvertFrom-Json
    $bmp = New-Object System.Drawing.Bitmap ($s.w * $cw), ($s.h * $ch)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
    $defBg = Parse-Hex $scheme.bg
    $defFg = Parse-Hex $scheme.fg
    $pal = $scheme.ansi | ForEach-Object { Parse-Hex $_ }
    $g.Clear($defBg)
    for ($y = 0; $y -lt $s.h; $y++) {
        $row = $s.rows[$y]
        for ($x = 0; $x -lt $s.w; $x++) {
            $cell = $row[$x]
            $sym = [string]$cell[0]; $fgs = [string]$cell[1]; $bgs = [string]$cell[2]; $m = [string]$cell[3]
            $fg = if ($fgs -eq "") { $defFg } elseif ($fgs.StartsWith("#")) { Parse-Hex $fgs } else { $pal[[int]$fgs % 16] }
            $bg = if ($bgs -eq "") { $defBg } elseif ($bgs.StartsWith("#")) { Parse-Hex $bgs } else { $pal[[int]$bgs % 16] }
            if ($m.Contains("r")) { $t = $fg; $fg = $bg; $bg = $t }
            if ($m.Contains("d")) { $fg = Mix $fg $bg 0.45 }
            $px = $x * $cw; $py = $y * $ch
            if ($bg -ne $defBg) {
                $g.FillRectangle((New-Object System.Drawing.SolidBrush $bg), $px, $py, $cw, $ch)
            }
            if ($sym -eq "" -or $sym -eq " ") { continue }
            $brush = New-Object System.Drawing.SolidBrush $fg
            $half = [int]($ch / 2)
            # Block and line characters as shapes (by code point: this file stays ASCII).
            $code = if ($sym.Length -eq 1) { [int][char]$sym } else { 0 }
            $shape = $true
            switch ($code) {
                0x2588 { $g.FillRectangle($brush, $px, $py, $cw, $ch) }
                0x2580 { $g.FillRectangle($brush, $px, $py, $cw, $half) }
                0x2584 { $g.FillRectangle($brush, $px, $py + $half, $cw, $ch - $half) }
                0x258C { $g.FillRectangle($brush, $px, $py, [int]($cw / 2), $ch) }
                0x2590 { $g.FillRectangle($brush, $px + [int]($cw / 2), $py, $cw - [int]($cw / 2), $ch) }
                0x258E { $g.FillRectangle($brush, $px, $py, 3, $ch) }
                0x258F { $g.FillRectangle($brush, $px, $py, 1, $ch) }
                0x2581 { $g.FillRectangle($brush, $px, $py + $ch - 2, $cw, 2) }
                0x2594 { $g.FillRectangle($brush, $px, $py, $cw, 2) }
                0x2503 { $g.FillRectangle($brush, $px + 4, $py, 2, $ch) }
                0x2579 { $g.FillRectangle($brush, $px + 4, $py, 2, $half) }
                0x2502 { $g.FillRectangle($brush, $px + 4, $py, 1, $ch) }
                0x2500 { $g.FillRectangle($brush, $px, $py + $half, $cw, 1) }
                0x2501 { $g.FillRectangle($brush, $px, $py + $half - 1, $cw, 2) }
                default { $shape = $false }
            }
            if ($shape) { continue }
            $f =if ($m.Contains("b")) { $bold } elseif ($m.Contains("i")) { $italic } else { $font }
            $g.DrawString($sym, $f, $brush, [single]($px), [single]($py + 2), $fmt)
            if ($m.Contains("u")) { $g.FillRectangle($brush, $px, $py + $ch - 3, $cw, 1) }
            if ($m.Contains("x")) { $g.FillRectangle($brush, $px, $py + $half, $cw, 1) }
        }
    }
    if ($s.cursor) {
        $cx = $s.cursor[0] * $cw; $cy = $s.cursor[1] * $ch
        $g.FillRectangle((New-Object System.Drawing.SolidBrush $defFg), $cx, $cy + 2, 2, $ch - 4)
    }
    $g.Dispose()
    $bmp.Save($png, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
}

foreach ($r in $runs) {
    $json = $r.Json
    if (-not (Test-Path $json)) { Write-Warning "no screens for $($r.Spec)"; continue }
    $dir = Join-Path $out "$($r.Theme)-$($r.Palette)"
    New-Item -ItemType Directory -Force $dir | Out-Null
    # Painted anew: no image of a screen the tests no longer draw stays behind.
    if (-not $Only) { Get-ChildItem $dir -Filter *.png | Remove-Item -Force }
    foreach ($f in Get-ChildItem $json -Filter *.json) {
        if ($Only -and -not $f.BaseName.Contains($Only)) { continue }
        Paint $f.FullName $schemes[$r.Palette] (Join-Path $dir ($f.BaseName + ".png"))
    }
    Write-Output $dir
}
