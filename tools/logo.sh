#!/bin/sh
# Makes every size of a1pa's logo from its sources, crates/app/assets/logo/*.svg: the Windows icon
# the exes embed (a1pa.ico, beside the sources), the Linux hicolor icons and the macOS .icns
# (packaging/), and the phone's icons (crates/engine/web/). A new logo is new sources and this one
# command; what it writes is kept in the repository, so a build needs none of these tools.
#
# Usage, from the repository, in PowerShell (Git Bash would rewrite the paths):
#   wsl.exe -d Ubuntu -- sh tools/logo.sh
#
# Needs rsvg-convert (librsvg2-bin) and ImageMagick. Sizes of 32 px and under are drawn from
# a1-small-dark.svg (heavier strokes, made for them), larger ones from a1-dark.svg; a1-light.svg,
# the light-background version, is not drawn here. The same sources and the same tools give the
# same bytes: no PNG carries a time stamp (the phone's bundle is addressed by its content); another
# version of rsvg-convert or ImageMagick may change them.

set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
src="$root/crates/app/assets/logo"
web="$root/crates/engine/web"
linux="$root/packaging/linux"
macos="$root/packaging/macos"

for tool in rsvg-convert awk; do
    command -v "$tool" > /dev/null || { echo "missing: $tool" >&2; exit 1; }
done
# ImageMagick 7 is `magick`, 6 is `convert`.
if command -v magick > /dev/null; then im=magick
elif command -v convert > /dev/null; then im=convert
else echo "missing: ImageMagick" >&2; exit 1
fi
for f in a1-dark.svg a1-small-dark.svg; do
    [ -f "$src/$f" ] || { echo "missing source: $src/$f" >&2; exit 1; }
done

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# Bytes, written with printf's octal escapes: one byte, then little- and big-endian integers.
byte() { printf "\\$(printf '%o' "$1")"; }
le16() { byte $(($1 & 255)); byte $(($1 >> 8 & 255)); }
le32() { le16 $(($1 & 65535)); le16 $(($1 >> 16 & 65535)); }
be32() { byte $(($1 >> 24 & 255)); byte $(($1 >> 16 & 255)); byte $(($1 >> 8 & 255)); byte $(($1 & 255)); }

size_of() { wc -c < "$1" | tr -d ' '; }

# The source for an image SIZE px wide.
source_for() {
    if [ "$1" -le 32 ]; then echo "$src/a1-small-dark.svg"; else echo "$src/a1-dark.svg"; fi
}

# png SIZE OUT [BODY [BACKGROUND]]: the logo in a SIZE px square, its tile BODY px wide in the
# middle (default: the whole square), on BACKGROUND (default: transparent). Compressed again by
# ImageMagick (smaller than rsvg's own), without metadata or time stamp. On a background, the
# image is opaque and takes 256 colors, the same to the eye (0.1 % apart) at a third of the bytes;
# a transparent one keeps every shade of its rounded corners, which a palette would make jagged.
png() {
    p_size=$1 p_out=$2 p_body=${3:-$1}
    p_off=$(((p_size - p_body) / 2))
    if [ -n "${4:-}" ]; then
        rsvg-convert --page-width "$p_size" --page-height "$p_size" --left "$p_off" --top "$p_off" \
            -w "$p_body" -h "$p_body" -b "$4" "$(source_for "$p_size")" > "$tmp/raw.png"
        p_kind=png8
    else
        rsvg-convert --page-width "$p_size" --page-height "$p_size" --left "$p_off" --top "$p_off" \
            -w "$p_body" -h "$p_body" "$(source_for "$p_size")" > "$tmp/raw.png"
        p_kind=png32
    fi
    "$im" "$tmp/raw.png" -strip -define png:exclude-chunks=date,time \
        -define png:compression-level=9 "$p_kind:$p_out"
}

# BODY px out of SIZE, rounded to an even number so that the tile sits on whole pixels.
body() { awk -v s="$1" -v r="$2" 'BEGIN { printf "%d", 2 * int(s * r / 2 + 0.5) }'; }

# ico OUT SIZE...: a Windows icon with one image per size. Up to 64 px each image is a 32-bit
# bitmap, as every reader of icons takes it (ImageMagick's, after its 22-byte header); above, a
# PNG, twenty times smaller or more, which Windows reads since Vista.
ico() {
    i_out=$1
    shift
    i_offset=$((6 + 16 * $#))
    { le16 0; le16 1; le16 $#; } > "$tmp/ico.head"
    : > "$tmp/ico.body"
    for i_size in "$@"; do
        png "$i_size" "$tmp/ico.png"
        if [ "$i_size" -le 64 ]; then
            "$im" "$tmp/ico.png" "ico:$tmp/one.ico"
            tail -c +23 "$tmp/one.ico" > "$tmp/ico.dat"
        else
            cp "$tmp/ico.png" "$tmp/ico.dat"
        fi
        i_len=$(size_of "$tmp/ico.dat")
        # Width and height in a byte each: 256 is written 0.
        { byte $((i_size % 256)); byte $((i_size % 256)); byte 0; byte 0; le16 1; le16 32
          le32 "$i_len"; le32 "$i_offset"; } >> "$tmp/ico.head"
        cat "$tmp/ico.dat" >> "$tmp/ico.body"
        i_offset=$((i_offset + i_len))
    done
    cat "$tmp/ico.head" "$tmp/ico.body" > "$i_out"
}

# icns OUT: the macOS icon, every type a PNG (macOS 10.7 and later). The logo's tile is 824 px of
# 1024 in the middle of each image, the grid every macOS app icon is drawn on (the system adds no
# margin of its own).
icns() {
    : > "$tmp/icns.body"
    for n_entry in icp4:16 icp5:32 ic11:32 ic12:64 ic07:128 ic13:256 ic08:256 ic14:512 ic09:512 ic10:1024; do
        n_type=${n_entry%%:*} n_size=${n_entry#*:}
        n_png="$tmp/mac-$n_size.png"
        [ -f "$n_png" ] || png "$n_size" "$n_png" "$(body "$n_size" 0.8046875)"
        { printf '%s' "$n_type"; be32 $(($(size_of "$n_png") + 8)); cat "$n_png"; } >> "$tmp/icns.body"
    done
    { printf 'icns'; be32 $(($(size_of "$tmp/icns.body") + 8)); cat "$tmp/icns.body"; } > "$1"
}

# Windows: the exes' icon (crates/app/build.rs, crates/tui/build.rs), the sizes the shell asks for
# most between 100 % and 200 % scaling; it scales the others from the next size up.
ico "$src/a1pa.ico" 16 20 24 32 40 48 64 128 256

# Linux: the hicolor theme's sizes, for an installer to copy (packaging/linux/a1pa.desktop).
for size in 16 24 32 48 64 128 256 512; do
    mkdir -p "$linux/icons/hicolor/${size}x$size/apps"
    png "$size" "$linux/icons/hicolor/${size}x$size/apps/a1pa.png"
done

# macOS: for the app bundle, once there is one.
mkdir -p "$macos"
icns "$macos/a1pa.icns"

# The phone (crates/engine/web): the tab's icon (drawn at 16 to 32 px), the manifest's icons, a
# maskable one (the launcher cuts its own shape out of it: the tile's color fills the whole square,
# and the logo drawn at 80 % keeps the letters inside the safe circle, 80 % of the width across),
# and the home screen icon of iOS, which rounds its corners itself (a full square). The tile's
# color is read from the logo, near the middle of its top edge.
cp "$src/a1-small-dark.svg" "$web/icon.svg"
png 192 "$web/icon-192.png"
png 512 "$web/icon-512.png"
tile=$("$im" "$web/icon-512.png" -format '#%[hex:p{256,4}]' info:)
png 512 "$web/icon-maskable-512.png" "$(body 512 0.8)" "$tile"
png 180 "$web/apple-touch-icon.png" 180 "$tile"

echo "logo: written from $src (tile $tile)"
