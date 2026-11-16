# Checks the rules that bear on the text of the repository's files (AGENTS.md §9: no test reads
# a source, doc or config file). Run it before delivering, after `cargo test --workspace`.
#
# Usage: powershell -File tools/sweep.ps1
#
# Exits 0 when every rule holds; otherwise prints each rule that fails with its files, and exits 1.
# It also lists the unfinished work left on purpose (AGENTS.md §9), which never makes it fail.
#
# Rules:
#   middle dot   U+00B7 is banned everywhere (AGENTS.md §4), as a character, as an HTML entity,
#                or as an escape outside the few files that spell a provider's words on purpose.
#   characters   the other characters that read as machine-written are banned the same way
#                (AGENTS.md §4): em and en dashes, bullets, arrows, emoji and decorative symbols,
#                status dots and circles, and the lookalikes of each. An arrow passes only where it
#                names a key: after "+" or a macOS modifier sign ("Alt+" then the left arrow), next
#                to another key arrow (up and down side by side, or with a space or a slash
#                between), or alone between quotes, backticks or guillemets (a key's label). Prose
#                names a key some other way ("the Up key", or the arrow in backticks). Read as
#                characters, HTML entities and escapes (Rust, JavaScript, CSS), in UTF-8 and UTF-16
#                files, and as the bytes of Windows-1252 elsewhere. Quoted words that must stay as
#                they are pass in a few files: escapes where a test spells a provider's words or
#                needs such a character as data, and the compaction note's pointer, which
#                docs/MEMORY.md §4.3 fixes word for word.
#   prompt       the system prompt in crates/memory/src/prompt.rs is the one of docs/MEMORY.md §10,
#                word for word (AGENTS.md §2).
#   skills       each built-in skill (crates/engine/skills) opens with a header that names it as
#                its file does, with a description, which the agents read to load it.
#   icons        every icon is a 24 px SVG of the one set (AGENTS.md §4).
#   ellipsis     no GPUI ellipsis (`text_ellipsis()`, `truncate()`, `TextOverflow`) in the crates:
#                it lays a wider measure out with the runs it cut for a narrower one, and a run
#                that ends inside a character crashes the app; a line cut with "…" is `OneLine`.
#   test folders a test's temporary folders come from crates/testdir (AGENTS.md §9): no package of
#                the workspace but testdir takes the real tempfile (Cargo.lock), testdir only
#                among dev-dependencies, no `TempDir` made another way.
#   web modules  each module the phone's web app imports is preloaded by its page, which the
#                engine gives its hash (docs/MOBILE.md §2.1).
#   line endings every text file uses LF alone, never CRLF (rustfmt.toml keeps Rust files there).
#   control      no text file holds a control character but LF (a tab, a NUL, an escape byte, a
#                lone CR): one is what an edit script leaves where it should have written `\t`,
#                `\0` or `\x1b` in a string.
#   products    a product the user excluded (D:\a1pa-notes\README.md) is named nowhere in the
#                repository (AGENTS.md §9); the requirement ids of docs/CAHIER_DES_CHARGES.md's
#                table (a T and a number, in its first column) are not a product's name.
#
# Listed only: each TEMP marker in a comment under crates/, docs/, tools/, patches/ (the
# third-party crates patched in) and packaging/ (what installers will take), and in the
# workspace's Cargo.toml (file:line: what is left and what it waits for).

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$failures = New-Object System.Collections.Generic.List[string]

function Get-Rel([string]$path) {
    return $path.Substring($repo.Length).TrimStart('\', '/').Replace('\', '/')
}

function Add-Failure([string]$rule, [string[]]$files) {
    if ($files.Count -eq 0) { return }
    $failures.Add("${rule}:")
    foreach ($f in $files) { $failures.Add("  $f") }
}

# Strict UTF-8: a file that is not valid UTF-8 is read as bytes instead.
$utf8 = New-Object System.Text.UTF8Encoding($false, $true)

function Read-Text([string]$path) {
    $bytes = [System.IO.File]::ReadAllBytes($path)
    try {
        return @{ text = $utf8.GetString($bytes); bytes = $bytes }
    } catch {
        return @{ text = $null; bytes = $bytes }
    }
}

# --- Middle dot -------------------------------------------------------------------------------

# The patterns are put together from parts, so this file does not match itself.
$dot = [string][char]0xB7
$entities = @(("&mid" + "dot;"), ("&#18" + "3;"), ("&#x" + "b7;"))
$escapes = @(("\u{" + "b7}"), ("\u00" + "b7"), ("\x" + "b7"))
# Where the dot is spelled as an escape on purpose: providers' own words in tests, and what
# cleans it from the screen.
$escapesAllowed = @(
    "crates/app/src/strings/tests.rs",
    "crates/connectors/src/classify.rs",
    "crates/connectors/src/cli/claude_stream/tests.rs",
    "crates/connectors/src/reset.rs",
    "crates/engine/src/limits/scope.rs",
    "crates/engine/src/words.rs"
)
$extensions = @(".rs", ".md", ".toml", ".ps1", ".json", ".txt", ".svg", ".js", ".mjs", ".css", ".html", ".webmanifest",
    ".sh", ".service", ".env", ".rc", ".desktop")
# A text file the rules read: one of these extensions, or a Dockerfile.
function Test-TextFile([string]$path) {
    return ($extensions -contains [System.IO.Path]::GetExtension($path).ToLowerInvariant()) -or
        ([System.IO.Path]::GetFileName($path) -eq "Dockerfile")
}

$files = New-Object System.Collections.Generic.List[string]
foreach ($dir in @("crates", "docs", "tools", "patches", "packaging")) {
    $full = Join-Path $repo $dir
    if (Test-Path $full) {
        Get-ChildItem -Path $full -Recurse -File | ForEach-Object { $files.Add($_.FullName) }
    }
}
foreach ($file in @("AGENTS.md", "README.md", "Cargo.toml", "rust-toolchain.toml", ".cargo/config.toml")) {
    $full = Join-Path $repo $file
    if (Test-Path $full -PathType Leaf) { $files.Add($full) }
}

$dotted = New-Object System.Collections.Generic.List[string]
foreach ($path in $files) {
    if (-not (Test-TextFile $path)) { continue }
    $rel = Get-Rel $path
    $read = Read-Text $path
    $bad = $false
    if ($null -eq $read.text) {
        # Not UTF-8: a Latin-1 or Windows-1252 middle dot is the byte 0xB7.
        $bad = $read.bytes -contains 0xB7
    } else {
        $text = $read.text
        $ignore = [System.StringComparison]::OrdinalIgnoreCase
        if ($text.Contains($dot)) { $bad = $true }
        foreach ($e in $entities) { if ($text.IndexOf($e, $ignore) -ge 0) { $bad = $true } }
        if ($escapesAllowed -notcontains $rel) {
            foreach ($e in $escapes) { if ($text.IndexOf($e, $ignore) -ge 0) { $bad = $true } }
        }
    }
    if ($bad) { $dotted.Add($rel) }
}
Add-Failure "middle dot (U+00B7)" $dotted

# --- Machine-looking characters -----------------------------------------------------------------

# Each range is a pair of code points, and every pattern below is built from numbers: this file
# names none of the characters, so it does not match itself.
$bannedRanges = @(
    # Dashes: figure dash, en dash, em dash, horizontal bar, two-em and three-em dashes.
    @(0x2012, 0x2015), @(0x2E3A, 0x2E3B),
    # Bullets and the dots that stand for them: bullet, triangular bullet, hyphenation point,
    # hyphen bullet, bullet operator, dot operator, white bullet, katakana middle dot.
    @(0x2022, 0x2023), @(0x2027, 0x2027), @(0x2043, 0x2043), @(0x2219, 0x2219), @(0x22C5, 0x22C5),
    @(0x25E6, 0x25E6), @(0x30FB, 0x30FB),
    # Small squares and pointing triangles, used as bullets and arrows (the white up triangle
    # and the diamonds are the terminal's marks, the squares its swatches: they stay).
    @(0x25AA, 0x25AB), @(0x25B6, 0x25BB), @(0x25C0, 0x25C5),
    # Arrows: the arrows block, the supplemental ones, and the miscellaneous symbols and arrows
    # block (black arrows, large squares and circles, stars).
    @(0x2190, 0x21FF), @(0x27F0, 0x27FF), @(0x2900, 0x297F), @(0x2B00, 0x2BFF),
    # Miscellaneous symbols and dingbats (check marks, crosses, stars, sparkles), the emoji of the
    # technical block (watch, hourglass, media keys), the emoji presentation selector, and the
    # emoji planes.
    @(0x2600, 0x27BF), @(0x231A, 0x231B), @(0x23E9, 0x23F3), @(0xFE0F, 0xFE0F), @(0x1F000, 0x1FAFF),
    # Status dots and circles: pause, stop and record signs, fisheye, white and black circles and
    # their halves and quarters, large circle.
    @(0x23F8, 0x23FA), @(0x25C9, 0x25C9), @(0x25CB, 0x25D5), @(0x25EF, 0x25EF)
)
# The arrows that name keys: left, up, right, down, and the Shift, Return and Tab signs of macOS.
$keyArrows = @(0x2190, 0x2191, 0x2192, 0x2193, 0x21E7, 0x21A9, 0x21E5)
# What stands before a key in a shortcut: "+", or a macOS modifier sign (Command, Option,
# Control, Shift).
$keyLeads = @(0x2B, 0x2318, 0x2325, 0x2303, 0x21E7)
# What may stand between two key arrows ("up and down" written side by side): a space, a slash.
$keyJoins = @(0x20, 0x2F)
# Spaces inside quotes around a key: space, no-break space, narrow no-break space.
$keySpaces = @(0x20, 0xA0, 0x202F)
# Escapes that spell a character: Rust and JavaScript (backslash, u, then the code point with or
# without braces), HTML (decimal and hexadecimal references, and the named entities of dashes,
# bullets, arrows, check marks, crosses, stars and suits), CSS (backslash and the code point, in
# style sheets only).
# Entity names are case-sensitive ("larr" and "lArr" are two arrows).
$entityCodes = New-Object System.Collections.Hashtable([System.StringComparer]::Ordinal)
foreach ($e in @(
        @("mdash", 0x2014), @("ndash", 0x2013), @("horbar", 0x2015), @("bull", 0x2022),
        @("bullet", 0x2022), @("sdot", 0x22C5), @("larr", 0x2190), @("uarr", 0x2191),
        @("rarr", 0x2192), @("darr", 0x2193), @("harr", 0x2194), @("lArr", 0x21D0),
        @("rArr", 0x21D2), @("hArr", 0x21D4), @("crarr", 0x21B5), @("rightarrow", 0x2192),
        @("leftarrow", 0x2190), @("uparrow", 0x2191), @("downarrow", 0x2193),
        @("Rightarrow", 0x21D2), @("Leftarrow", 0x21D0), @("check", 0x2713),
        @("checkmark", 0x2713), @("cross", 0x2717), @("starf", 0x2605), @("bigstar", 0x2605),
        @("star", 0x2606), @("hearts", 0x2665), @("spades", 0x2660), @("clubs", 0x2663),
        @("diams", 0x2666), @("cir", 0x25CB), @("phone", 0x260E))) {
    $entityCodes[$e[0]] = $e[1]
}
$escapePattern = '\\u\{([0-9a-fA-F]{1,6})\}|\\u([0-9a-fA-F]{4})|&#[xX]([0-9a-fA-F]{1,6});|&#([0-9]{1,7});|&(' +
    (($entityCodes.Keys | Sort-Object -Property Length -Descending) -join '|') + ');'
$cssEscapePattern = '\\([0-9a-fA-F]{2,6})'
# Where such a character is spelled as an escape on purpose: providers' own words in tests (the
# bullet operator of a usage limit), the engine's cleaning of them, tests that need emoji as
# data (a grapheme of several code points, four bytes of UTF-8), and the signs of a formula a
# model writes (`x \to 0`, `a \cdot b`), drawn as it asked.
$charEscapesAllowed = @(
    "crates/ui/src/markdown/math/symbols.rs",
    "crates/connectors/src/classify.rs",
    "crates/connectors/src/reset.rs",
    "crates/engine/src/words.rs",
    "crates/memory/src/store/record.rs",
    "crates/ui/src/text_area/buffer/tests.rs"
)
# Words that must stay as they are: the arrow that points at the cut in the compaction's
# "Too long" note (docs/MEMORY.md §4.3, word for word in the code).
$pointer = "| " + [char]::ConvertFromUtf32(0x2190) + " LIMIT"
$phrasesAllowed = @{
    "docs/MEMORY.md" = @($pointer)
    "crates/memory/src/text.rs" = @($pointer)
}

function Test-Banned([int]$cp) {
    foreach ($r in $bannedRanges) {
        if ($cp -ge $r[0] -and $cp -le $r[1]) { return $true }
    }
    return $false
}

function Get-Code([string]$text, [int]$i) {
    if ($i -ge 0 -and $i -lt $text.Length) { return [int]$text[$i] }
    return -1
}

# Whether the arrow at index $i of $text names a key (see "characters" at the top of this file).
function Test-KeyName([string]$text, [int]$i) {
    $before = Get-Code $text ($i - 1)
    $after = Get-Code $text ($i + 1)
    if ($keyLeads -contains $before) { return $true }
    # Next to another key arrow, directly or across a space or a slash.
    $near = @($before, $after)
    if ($keyJoins -contains $before) { $near += Get-Code $text ($i - 2) }
    if ($keyJoins -contains $after) { $near += Get-Code $text ($i + 2) }
    foreach ($c in $near) {
        if ($keyArrows -contains $c) { return $true }
    }
    # Alone between quotes, backticks or guillemets, a space inside each allowed.
    $l = $i - 1
    if ($keySpaces -contains (Get-Code $text $l)) { $l-- }
    $r = $i + 1
    if ($keySpaces -contains (Get-Code $text $r)) { $r++ }
    $open = Get-Code $text $l
    $close = Get-Code $text $r
    return (($open -eq $close) -and (@(0x22, 0x27, 0x60) -contains $open)) -or
        (($open -eq 0xAB) -and ($close -eq 0xBB))
}

function Get-Unit([int]$unit) { return '\' + 'u' + $unit.ToString("X4") }
# A candidate is a character of a banned range in the first plane, or any pair of surrogates
# (a character beyond it, which Test-Banned then sorts out).
$bmpClass = ($bannedRanges | Where-Object { $_[1] -le 0xFFFF } |
    ForEach-Object { (Get-Unit $_[0]) + '-' + (Get-Unit $_[1]) }) -join ''
$candidatePattern = '[' + $bmpClass + ']|[' + (Get-Unit 0xD800) + '-' + (Get-Unit 0xDBFF) + '][' +
    (Get-Unit 0xDC00) + '-' + (Get-Unit 0xDFFF) + ']'
$candidateRegex = New-Object System.Text.RegularExpressions.Regex($candidatePattern)
$escapeRegex = New-Object System.Text.RegularExpressions.Regex($escapePattern)
$cssEscapeRegex = New-Object System.Text.RegularExpressions.Regex($cssEscapePattern)

function Get-Line([string]$text, [int]$index) {
    return $text.Substring(0, $index).Split("`n").Count
}

# Each line that carries one, once, with what it carries.
$characters = [ordered]@{}
function Add-Character([string]$rel, [string]$text, [int]$index, [string]$what) {
    $at = "{0}:{1}" -f $rel, (Get-Line $text $index)
    if ($characters.Contains($at)) { $characters[$at] += " $what" } else { $characters[$at] = $what }
}
foreach ($path in $files) {
    if (-not (Test-TextFile $path)) { continue }
    $rel = Get-Rel $path
    $read = Read-Text $path
    $text = $read.text
    if ($null -eq $text) {
        # Not UTF-8: UTF-16 with its byte order mark is read as such; otherwise a Windows-1252
        # bullet, en dash or em dash is one byte.
        $b = $read.bytes
        if ($b.Length -ge 2 -and $b[0] -eq 0xFF -and $b[1] -eq 0xFE) {
            $text = [System.Text.Encoding]::Unicode.GetString($b, 2, $b.Length - 2)
        } elseif ($b.Length -ge 2 -and $b[0] -eq 0xFE -and $b[1] -eq 0xFF) {
            $text = [System.Text.Encoding]::BigEndianUnicode.GetString($b, 2, $b.Length - 2)
        } else {
            if (($b -contains 0x95) -or ($b -contains 0x96) -or ($b -contains 0x97)) {
                $characters["${rel}"] = "not UTF-8, with a Windows-1252 bullet or dash"
            }
            continue
        }
    }
    if ($phrasesAllowed.ContainsKey($rel)) {
        foreach ($p in $phrasesAllowed[$rel]) { $text = $text.Replace($p, " " * $p.Length) }
    }
    foreach ($m in $candidateRegex.Matches($text)) {
        $cp = [char]::ConvertToUtf32($text, $m.Index)
        if (-not (Test-Banned $cp)) { continue }
        if (($keyArrows -contains $cp) -and (Test-KeyName $text $m.Index)) { continue }
        Add-Character $rel $text $m.Index ("U+{0:X4}" -f $cp)
    }
    if ($charEscapesAllowed -contains $rel) { continue }
    foreach ($m in $escapeRegex.Matches($text)) {
        $g = $m.Groups
        $cp = if ($g[1].Success) { [Convert]::ToInt32($g[1].Value, 16) }
            elseif ($g[2].Success) { [Convert]::ToInt32($g[2].Value, 16) }
            elseif ($g[3].Success) { [Convert]::ToInt32($g[3].Value, 16) }
            elseif ($g[4].Success) { [int]$g[4].Value }
            else { $entityCodes[$g[5].Value] }
        # Half of a pair of surrogates written as two escapes: a character of the emoji planes.
        $half = $cp -ge 0xD83C -and $cp -le 0xD83E
        if ($half -or (Test-Banned $cp)) {
            Add-Character $rel $text $m.Index ("{0} (escape)" -f $m.Value)
        }
    }
    if ([System.IO.Path]::GetExtension($path).ToLowerInvariant() -eq ".css") {
        foreach ($m in $cssEscapeRegex.Matches($text)) {
            if (Test-Banned ([Convert]::ToInt32($m.Groups[1].Value, 16))) {
                Add-Character $rel $text $m.Index ("{0} (escape)" -f $m.Value)
            }
        }
    }
}
Add-Failure "machine-looking characters (AGENTS.md section 4)" @($characters.Keys |
    ForEach-Object { "{0}: {1}" -f $_, $characters[$_] })

# --- Prompt -------------------------------------------------------------------------------------

# The full prompt, as `prompt::system` builds it with every optional paragraph and no rules.
$promptPath = Join-Path $repo "crates/memory/src/prompt.rs"
$specPath = Join-Path $repo "docs/MEMORY.md"
$code = [System.IO.File]::ReadAllText($promptPath).Replace("`r`n", "`n")
$spec = [System.IO.File]::ReadAllText($specPath).Replace("`r`n", "`n")
$parts = @{}
foreach ($m in [regex]::Matches($code, '(?s)const (HEAD|AGENTS|DEVICES|TAIL): &str = r#"(.*?)"#;')) {
    $parts[$m.Groups[1].Value] = $m.Groups[2].Value
}
$promptBad = $parts.Count -ne 4
if (-not $promptBad) {
    $built = $parts["HEAD"] + " " + $parts["AGENTS"] + "`n`n" + $parts["DEVICES"] + "`n`n" + $parts["TAIL"]
    $start = $spec.IndexOf("You are a1pa, an AI agent")
    $end = if ($start -ge 0) { $spec.IndexOf("`n" + '```', $start) } else { -1 }
    if ($end -lt 0) {
        $promptBad = $true
    } else {
        # The spec marks the optional paragraphs with angle brackets the prompt does not carry.
        $expected = $spec.Substring($start, $end - $start).Replace([string][char]0x27E8, "").Replace([string][char]0x27E9, "")
        $promptBad = $built -cne $expected
    }
}
if ($promptBad) {
    Add-Failure "prompt (differs from docs/MEMORY.md section 10)" @("crates/memory/src/prompt.rs", "docs/MEMORY.md")
}

# --- Built-in skills ----------------------------------------------------------------------------

# Each skill a1pa ships opens with its header: `---`, then its name (the file's), and a
# description, which is what the agents read to load it.
$skillsBad = New-Object System.Collections.Generic.List[string]
foreach ($f in Get-ChildItem (Join-Path $repo "crates/engine/skills") -Filter *.md) {
    $text = [System.IO.File]::ReadAllText($f.FullName)
    $name = [regex]::Escape($f.BaseName)
    $head = [regex]::Match($text, '(?s)\A---\n(.*?)\n---\n')
    $ok = $head.Success -and
        $head.Groups[1].Value -match "(?m)^name: $name$" -and
        $head.Groups[1].Value -match '(?m)^description: \S'
    if (-not $ok) { $skillsBad.Add((Get-Rel $f.FullName)) }
}
if ($skillsBad.Count -gt 0) {
    Add-Failure "built-in skills (a header with the file's name and a description)" $skillsBad
}
# --- Icons --------------------------------------------------------------------------------------

$icons = New-Object System.Collections.Generic.List[string]
$iconDir = Join-Path $repo "crates/ui/assets/icons"
foreach ($svg in Get-ChildItem -Path $iconDir -File) {
    $read = Read-Text $svg.FullName
    $ok = ($svg.Extension -eq ".svg") -and ($null -ne $read.text) -and
        $read.text.StartsWith("<svg") -and $read.text.Contains('viewBox="0 0 24 24"')
    if (-not $ok) { $icons.Add((Get-Rel $svg.FullName)) }
}
Add-Failure "icons (not a 24 px SVG)" $icons

# --- GPUI ellipsis ------------------------------------------------------------------------------

# `truncate()` without an argument is GPUI's (a Vec's or a String's takes a length). The patterns
# are put together from parts, so this file does not match itself.
$ellipsisPattern = '\.' + 'text_ellipsis\(|\.' + 'truncate\(\)|\b' + 'TextOverflow\b'
$ellipsis = New-Object System.Collections.Generic.List[string]
foreach ($path in $files) {
    $rel = Get-Rel $path
    if (-not $rel.StartsWith("crates/") -or [System.IO.Path]::GetExtension($path) -ne ".rs") { continue }
    $read = Read-Text $path
    if ($null -ne $read.text -and [regex]::IsMatch($read.text, $ellipsisPattern)) { $ellipsis.Add($rel) }
}
Add-Failure "GPUI ellipsis (use OneLine)" $ellipsis

# --- Test folders -------------------------------------------------------------------------------

# A test's temporary folders come from the tests' crate (crates/testdir, AGENTS.md §9), which each
# crate takes as its `tempfile` among its dev-dependencies: in Cargo.lock, no package of the
# workspace but testdir depends on the real tempfile; testdir is never a dependency of a1pa
# itself; no `TempDir` is made another way (each function of its own makes one). A test that names
# a folder of the system's own is left to the review: a test may read what a1pa itself puts
# there. The patterns are put together from parts, so this file does not match itself.
$madePattern = '\b' + 'TempDir::\w+\s*\('
$realPattern = '"' + 'tempfile( [^"]*)?"'
$testFolders = New-Object System.Collections.Generic.List[string]
$lockText = (Read-Text (Join-Path $repo "Cargo.lock")).text
foreach ($block in ($lockText -split '\[\[package\]\]')) {
    # A package of the workspace has no source.
    if ($block -match '(?m)^source = ') { continue }
    if ($block -notmatch '(?m)^name = "([^"]+)"') { continue }
    $package = $Matches[1]
    if ($package -ne "testdir" -and [regex]::IsMatch($block, $realPattern)) {
        $testFolders.Add("Cargo.lock: $package takes the real tempfile")
    }
}
foreach ($path in $files) {
    $rel = Get-Rel $path
    if (-not $rel.StartsWith("crates/") -or $rel.StartsWith("crates/testdir/")) { continue }
    $read = Read-Text $path
    if ($null -eq $read.text) { continue }
    if ([System.IO.Path]::GetFileName($path) -eq "Cargo.toml") {
        $table = ""
        foreach ($line in ($read.text -split "`n")) {
            if ($line -match '^\s*\[([^\]]+)\]') { $table = $Matches[1]; continue }
            if ($line -match ('package\s*=\s*"' + 'testdir"') -and $table -notmatch 'dev-dependencies(\.|$)') {
                $testFolders.Add("${rel}: testdir outside the dev-dependencies")
            }
        }
        continue
    }
    if ([System.IO.Path]::GetExtension($path) -ne ".rs") { continue }
    if ([regex]::IsMatch($read.text, $madePattern)) { $testFolders.Add("${rel}: a TempDir made another way") }
}
Add-Failure "test folders (crates/testdir)" $testFolders

# --- Phone web app modules ------------------------------------------------------------------------

# The page names each module the app imports in a `modulepreload` link: the engine adds its hash
# there (Subresource Integrity), so that the browser checks it on a first load too
# (docs/MOBILE.md §2.1).
$webDir = Join-Path $repo "crates/engine/web"
$page = (Read-Text (Join-Path $webDir "index.html")).text
$modules = New-Object System.Collections.Generic.List[string]
$named = New-Object System.Collections.Generic.HashSet[string]
foreach ($js in Get-ChildItem -Path $webDir -File -Filter "*.js") {
    $read = Read-Text $js.FullName
    if ($null -eq $read.text) { continue }
    foreach ($m in [regex]::Matches($read.text, 'from "\./([a-z0-9._-]+\.js)"')) {
        $name = $m.Groups[1].Value
        if (-not $page.Contains("<link rel=`"modulepreload`" href=`"$name`">") -and $named.Add($name)) {
            $modules.Add("crates/engine/web/index.html: $name (imported by $($js.Name))")
        }
    }
}
Add-Failure "phone web app (a module the page does not preload)" $modules

# --- Line endings --------------------------------------------------------------------------------

# Every text file ends its lines with LF alone. A script that rewrites a file in text mode on
# Windows turns it into CRLF, and some readers (the phone's mock PC, `include_str!` comparisons)
# then see different text; rustfmt.toml keeps Rust files on LF, this catches the others.
$crlf = New-Object System.Collections.Generic.List[string]
foreach ($path in $files) {
    if (-not (Test-TextFile $path)) { continue }
    $bytes = [System.IO.File]::ReadAllBytes($path)
    for ($i = 0; $i -lt $bytes.Length - 1; $i++) {
        if ($bytes[$i] -eq 13 -and $bytes[$i + 1] -eq 10) {
            $crlf.Add((Get-Rel $path))
            break
        }
    }
}
Add-Failure "line endings (CRLF, LF only)" $crlf

# --- Control characters ------------------------------------------------------------------------

# Every control character but LF: a CR outside CRLF counts (CRLF is the rule above's). A script
# that writes code through a shell can turn the escapes of a string into the bytes themselves.
$controlPattern = '[\x00-\x09\x0B\x0C\x0E-\x1F\x7F]|\r(?!\n)'
$controls = New-Object System.Collections.Generic.List[string]
foreach ($path in $files) {
    if (-not (Test-TextFile $path)) { continue }
    $read = Read-Text $path
    # Not UTF-8: its bytes one by one (Latin-1 maps each to the character of its value).
    $text = if ($null -ne $read.text) { $read.text } else { [System.Text.Encoding]::GetEncoding(28591).GetString($read.bytes) }
    $m = [regex]::Match($text, $controlPattern)
    if ($m.Success) {
        $line = $text.Substring(0, $m.Index).Split("`n").Count
        $controls.Add(("{0}:{1}: U+{2:X4}" -f (Get-Rel $path), $line, [int][char]$m.Value[0]))
    }
}
Add-Failure "control characters (LF only; write an escape in a string)" $controls

# --- Excluded products -----------------------------------------------------------------------------

# The names are put together from parts, so this file does not match itself. Case matters for the
# short name (a test's "t3" id is not it); the long one is caught in any case and spelling.
$shortName = "(?<![A-Za-z0-9_])" + "T" + "3" + "(?![A-Za-z0-9_])"
$longName = "(?i)" + "t" + "3[ _-]?" + "code"
$named = New-Object System.Collections.Generic.List[string]
foreach ($path in $files) {
    if (-not (Test-TextFile $path)) { continue }
    $read = Read-Text $path
    if ($null -eq $read.text) { continue }
    $rel = Get-Rel $path
    foreach ($line in ($read.text -split "`n")) {
        # A requirement id of the spec's table, not a name.
        if ($rel -eq "docs/CAHIER_DES_CHARGES.md" -and $line -match '^\| T\d+ \|') { continue }
        if ($line -cmatch $shortName -or $line -match $longName) {
            $named.Add($rel)
            break
        }
    }
}
Add-Failure "excluded product named (D:\a1pa-notes\README.md)" $named

# --- Unfinished work (listed, never a failure) ---------------------------------------------------

# The marker is put together from parts, so this file does not list itself.
$marker = "TE" + "MP:"
# Where a comment starts, by kind of file.
$slashes = '(?://|/\*|^\s*\*)'
$hash = '#'
$angle = '<!--'
$openers = @{
    ".rs" = $slashes; ".js" = $slashes; ".mjs" = $slashes; ".css" = $slashes; ".rc" = $slashes
    ".ps1" = $hash; ".toml" = $hash; ".sh" = $hash; ".env" = $hash; ".service" = $hash
    ".desktop" = $hash
    ".md" = $angle; ".html" = $angle; ".svg" = $angle
}
$temps = New-Object System.Collections.Generic.List[string]
foreach ($path in $files) {
    $rel = Get-Rel $path
    $listed = $rel.StartsWith("crates/") -or $rel.StartsWith("docs/") -or $rel.StartsWith("tools/") -or
        $rel.StartsWith("patches/") -or $rel.StartsWith("packaging/") -or $rel -eq "Cargo.toml"
    if (-not $listed) { continue }
    $ext = [System.IO.Path]::GetExtension($path).ToLowerInvariant()
    $opener = if ([System.IO.Path]::GetFileName($path) -eq "Dockerfile") { $hash } else { $openers[$ext] }
    if (-not $opener) { continue }
    $read = Read-Text $path
    if ($null -eq $read.text -or $read.text.IndexOf($marker) -lt 0) { continue }
    $pattern = $opener + '.*?' + [regex]::Escape($marker) + '\s*(.*)$'
    $lines = $read.text.Replace("`r`n", "`n").Split("`n")
    for ($i = 0; $i -lt $lines.Count; $i++) {
        $m = [regex]::Match($lines[$i], $pattern)
        if ($m.Success) {
            $what = $m.Groups[1].Value -replace '\s*(\*/|-->)\s*$', ''
            $temps.Add(("  {0}:{1}: {2}" -f $rel, ($i + 1), $what.Trim()))
        }
    }
}
if ($temps.Count -gt 0) {
    Write-Output "unfinished work left on purpose (informational):"
    $temps | ForEach-Object { Write-Output $_ }
}

# --- Result -------------------------------------------------------------------------------------

if ($failures.Count -gt 0) {
    $failures | ForEach-Object { Write-Output $_ }
    exit 1
}
Write-Output "sweep: every rule holds"
exit 0
