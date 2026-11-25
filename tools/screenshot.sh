#!/usr/bin/env bash
# Linux counterpart of tools/screenshot.ps1: launches a1pa on a reproducible scenario, captures its
# window, saves a PNG, closes it.
#
# It never disturbs the person using the machine: the app runs on a virtual X server of its own
# (Xvfb), never on the desktop's display (WSLg's included), and input is played inside the app
# (A1PA_SCRIPT). Rendering goes through Mesa's software Vulkan (lavapipe), which needs no GPU.
# With --wayland the app runs on Wayland instead, in a Weston compositor drawn on that same
# virtual screen, with a socket and runtime folder of its own: the window then decorates itself,
# as on GNOME. Weston's kiosk shell gives it the whole of its screen, the window's size, so a
# capture shows the window alone, at the same place every time.
#
# Usage (from the repository, on Linux or in WSL):
#   bash tools/screenshot.sh --scenario empty --theme dark
#   bash tools/screenshot.sh --scenario chat --theme light --width 720 --height 520 --script "type:hello|keys:enter|wait:900"
#   bash tools/screenshot.sh --scenario chat --folder "/work/app;/work/site" --script "keys:ctrl-shift-g|wait:1500"
#   bash tools/screenshot.sh --scenario chat --wayland
#
# Options (as in screenshot.ps1):
#   --scenario NAME   A1PA_SCENARIO (default: empty)
#   --theme light|dark
#   --width N --height N   the window's size in logical pixels (default 1200x800)
#   --wait MS         time for the app to settle before the script starts (default 2500)
#   --script STEPS    steps separated by "|": "keys:ctrl-k enter", "type:some text", "wait:ms"
#                     (the app does not play "click:" and "move:" on Linux yet)
#   --folder PATHS    the folders the shown conversation works in (git panel), separated by ";"
#   --lang fr|en      the interface's language; empty: the system's
#   --clis SPEC       the CLIs the scenario pretends (A1PA_CLIS: "claude:in,codex:missing")
#   --scale N         the window's scale factor on X11 (default 1)
#   --wayland         on Wayland (Weston), the window filling the compositor's screen
#   --exe PATH        the app (default: $CARGO_TARGET_DIR, else ~/a1pa-target, then debug/a1pa)
#   --name NAME       the capture's name (default: SCENARIO-THEME-WxH, "-wayland" after it)
#   --keep-data       start from the data folder an earlier run of the same name kept, and keep
#                     this one's at the end (without it, the folder goes once the capture is done)
#
# Build in a folder of the Linux file system, never the repository's target/ (Windows builds
# there): CARGO_TARGET_DIR=~/a1pa-target cargo build --workspace --all-targets.
# Captures land in target/screenshots/linux-NAME.png, with the app's output beside them
# (linux-NAME.log): read them before delivering. Needs Xvfb, xwininfo and xprop (x11-utils),
# ImageMagick and Mesa's Vulkan drivers (mesa-vulkan-drivers); Weston for --wayland.

# No errexit: each step that can fail says so itself, and the cleanup always runs to its end.
set -uo pipefail

scenario=empty theme=light width=1200 height=800 wait_ms=2500 script="" folder="" lang=""
clis="" scale=1 exe="" name="" keep=0 wayland=0
while [ $# -gt 0 ]; do
    case "$1" in
        --scenario) scenario=$2; shift 2 ;;
        --theme) theme=$2; shift 2 ;;
        --width) width=$2; shift 2 ;;
        --height) height=$2; shift 2 ;;
        --wait) wait_ms=$2; shift 2 ;;
        --script) script=$2; shift 2 ;;
        --folder) folder=$2; shift 2 ;;
        --lang) lang=$2; shift 2 ;;
        --clis) clis=$2; shift 2 ;;
        --scale) scale=$2; shift 2 ;;
        --wayland) wayland=1; shift ;;
        --exe) exe=$2; shift 2 ;;
        --name) name=$2; shift 2 ;;
        --keep-data) keep=1; shift ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done
case "$theme" in light|dark) ;; *) echo "--theme is light or dark" >&2; exit 2 ;; esac
tools="Xvfb xwininfo xprop"
[ "$wayland" = 1 ] && tools="$tools weston"
for tool in $tools; do
    command -v "$tool" > /dev/null || { echo "missing: $tool" >&2; exit 1; }
done
# ImageMagick 7 is `magick` (and `magick import`), 6 is `convert` and `import`.
if command -v magick > /dev/null; then
    im=(magick) imp=(magick import)
elif command -v convert > /dev/null && command -v import > /dev/null; then
    im=(convert) imp=(import)
else
    echo "missing: ImageMagick" >&2; exit 1
fi

root=$(cd "$(dirname "$0")/.." && pwd)
[ -n "$exe" ] || exe="${CARGO_TARGET_DIR:-$HOME/a1pa-target}/debug/a1pa"
[ -x "$exe" ] || {
    echo "build the app first: CARGO_TARGET_DIR=~/a1pa-target cargo build --workspace --all-targets ($exe not found)" >&2
    exit 1
}
if [ -z "$name" ]; then
    name="$scenario-$theme-${width}x${height}"
    [ "$wayland" = 1 ] && name="$name-wayland"
fi
out_dir="$root/target/screenshots"
mkdir -p "$out_dir"
out="$out_dir/linux-$name.png"
log="$out_dir/linux-$name.log"
# The throwaway data folder lives in the Linux file system: the app's file locks hold there,
# which a Windows drive mounted in WSL does not promise.
work="${TMPDIR:-/tmp}/a1pa-shots"
data="$work/data-$name"
done_file="$work/done-$name"
mkdir -p "$work"
if [ -d "$data" ] && [ "$keep" = 0 ]; then rm -rf "$data"; fi
rm -f "$done_file"

xvfb_pid="" app_pid="" weston_pid="" runtime=""
cleanup() {
    if [ -n "$app_pid" ]; then
        # The whole group at once: a program on trial in its install is a launcher, and the run
        # it starts uses the data folder too. The launcher reaped first (a zombie still counts
        # in its group), then the group waited for, up to 3 s, before the folder goes.
        kill -9 -- "-$app_pid" 2> /dev/null
        wait "$app_pid" 2> /dev/null
        for _ in $(seq 60); do
            kill -0 -- "-$app_pid" 2> /dev/null || break
            sleep 0.05
        done
    fi
    if [ -n "$weston_pid" ]; then kill "$weston_pid" 2> /dev/null; wait "$weston_pid" 2> /dev/null; fi
    if [ -n "$xvfb_pid" ]; then kill "$xvfb_pid" 2> /dev/null; wait "$xvfb_pid" 2> /dev/null; fi
    [ -n "$runtime" ] && rm -rf "$runtime"
    rm -f "$done_file"
    # The data folder goes with its run (left behind, they fill gigabytes), unless kept.
    [ "$keep" = 0 ] && rm -rf "$data"
    return 0
}
trap cleanup EXIT

# What the virtual screen shows: the window itself (X11), or Weston's screen, which the window
# fills (Wayland).
px_w=$(awk -v a="$width" -v s="$scale" 'BEGIN { printf "%d", a * s + 0.5 }')
px_h=$(awk -v a="$height" -v s="$scale" 'BEGIN { printf "%d", a * s + 0.5 }')
if [ "$wayland" = 1 ]; then shown_w=$width shown_h=$height; else shown_w=$px_w shown_h=$px_h; fi

# A virtual screen around it. Its socket is an abstract one only: nothing is written in
# /tmp/.X11-unix (read-only under WSLg, the desktop's elsewhere). Display numbers start at 99,
# far from a desktop's own, and the first free one is taken; it is ours once its lock file names
# our Xvfb (two runs at once cannot share one).
# Its pointer stays at its middle (it has no device to move it), and GPUI 0.2.2 takes the
# pointer's place on the screen for its place in the window: the screen is more than twice what
# it shows, so that place falls outside, and nothing shows a hover nobody made.
display=""
for n in $(seq 99 199); do
    [ -e "/tmp/.X$n-lock" ] && continue
    Xvfb ":$n" -screen 0 "$((2 * shown_w + 64))x$((2 * shown_h + 64))x24" \
        -nolisten tcp -nolisten unix -listen local 2> /dev/null &
    xvfb_pid=$!
    for _ in $(seq 40); do
        kill -0 "$xvfb_pid" 2> /dev/null || break
        if xwininfo -display ":$n" -root > /dev/null 2>&1; then
            [ "$(tr -d '[:space:]' < "/tmp/.X$n-lock" 2> /dev/null)" = "$xvfb_pid" ] && display=":$n"
            break
        fi
        sleep 0.05
    done
    [ -n "$display" ] && break
    kill "$xvfb_pid" 2> /dev/null || true
    wait "$xvfb_pid" 2> /dev/null || true
    xvfb_pid=""
done
[ -n "$display" ] || { echo "Xvfb did not start" >&2; exit 1; }

# Software Vulkan, unless the caller picked a driver: a virtual X server gives a GPU driver
# nothing to present to.
if [ -z "${VK_DRIVER_FILES:-}${VK_ICD_FILENAMES:-}" ]; then
    for icd in /usr/share/vulkan/icd.d/lvp_icd.json /usr/share/vulkan/icd.d/lvp_icd.x86_64.json; do
        if [ -f "$icd" ]; then export VK_DRIVER_FILES="$icd" VK_ICD_FILENAMES="$icd"; break; fi
    done
fi

# Wayland: Weston drawn on the virtual screen (its input seat comes from it), with a runtime
# folder and a socket of its own, and no session bus: nothing of the desktop's.
gone=(-u WAYLAND_DISPLAY -u WAYLAND_SOCKET)
where=(DISPLAY="$display" GPUI_X11_SCALE_FACTOR="$scale")
nobus=unix:path=/nonexistent/a1pa-shot
if [ "$wayland" = 1 ]; then
    runtime=$(mktemp -d "${TMPDIR:-/tmp}/a1pa-wayland-XXXXXX") ||
        { echo "no runtime folder for Weston" >&2; exit 1; }
    chmod 700 "$runtime"
    env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET DBUS_SESSION_BUS_ADDRESS="$nobus" \
        XDG_RUNTIME_DIR="$runtime" DISPLAY="$display" \
        weston --backend=x11 --renderer=pixman --shell=kiosk-shell.so --socket=a1pa-shot \
        --width="$shown_w" --height="$shown_h" --idle-time=0 \
        > "$out_dir/linux-$name.weston.log" 2>&1 &
    weston_pid=$!
    for _ in $(seq 100); do [ -S "$runtime/a1pa-shot" ] && break; sleep 0.1; done
    [ -S "$runtime/a1pa-shot" ] || { echo "Weston did not start (see linux-$name.weston.log)" >&2; exit 1; }
    gone=(-u DISPLAY -u WAYLAND_SOCKET)
    where=(XDG_RUNTIME_DIR="$runtime" WAYLAND_DISPLAY=a1pa-shot)
fi

folders=""
if [ -n "$folder" ]; then
    IFS=';' read -r -a parts <<< "$folder"
    for p in "${parts[@]}"; do
        p="${p#"${p%%[![:space:]]*}"}"
        p="${p%"${p##*[![:space:]]}"}"
        [ -n "$p" ] || continue
        full=$(realpath -e "$p") || { echo "no such folder: $p" >&2; exit 1; }
        folders="${folders:+$folders;}$full"
    done
fi

# Only the virtual display (or Weston): no desktop socket, and a session bus address that leads
# nowhere (unset, a client would try the runtime folder's own).
# In a group of its own, which the cleanup stops whole: setsid does not fork here (a background
# command of a script without job control never leads a group), so the app keeps $!, and its
# group is that number.
setsid env "${gone[@]}" \
    DBUS_SESSION_BUS_ADDRESS="$nobus" \
    "${where[@]}" \
    A1PA_DATA="$data" \
    A1PA_THEME="$theme" \
    A1PA_LANG="$lang" \
    A1PA_SCENARIO="$scenario" \
    A1PA_CLIS="$clis" \
    A1PA_WINDOW="${width}x${height}" \
    A1PA_CAPTURE=1 \
    A1PA_FOLDER="$folders" \
    A1PA_SCRIPT="wait:$wait_ms${script:+|$script}" \
    A1PA_SCRIPT_DONE="$done_file" \
    "$exe" > "$log" 2>&1 &
app_pid=$!

# What to capture: the largest window on the virtual screen, once it has its size (the app's
# window, or Weston's screen).
window=""
for _ in $(seq 600); do
    kill -0 "$app_pid" 2> /dev/null || { echo "the app exited early (see $log)" >&2; exit 1; }
    window=$(xwininfo -display "$display" -root -children 2> /dev/null |
        awk -v want="$shown_w" '/^ +0x/ {
            for (i = 1; i <= NF; i++) if ($i ~ /^[0-9]+x[0-9]+[+-]/) {
                split($i, g, /[x+-]/); if (g[1] >= want - 2 && g[1] * g[2] > best) { best = g[1] * g[2]; id = $1 }
            }
        } END { print id }')
    [ -n "$window" ] && break
    sleep 0.05
done
[ -n "$window" ] || { echo "no window appeared within 30 s (see $log)" >&2; exit 1; }
# GPUI 0.2.2 on X11 starts drawing when it handles the window's MapNotify, which it reads while
# the window is being built and only handles once another event wakes its loop. A window manager
# always sends one; a bare virtual screen never does. A property set on the window is that event,
# sent once the window is mapped (sent before, it would wake the loop too early). On Wayland the
# compositor sends its own.
wake() { [ "$wayland" = 1 ] || xprop -display "$display" -id "$window" -f _A1PA_WAKE 8s -set _A1PA_WAKE 1; }
for _ in $(seq 200); do
    xwininfo -display "$display" -id "$window" 2> /dev/null | grep -q IsViewable && break
    sleep 0.05
done
wake || { echo "the window could not be woken" >&2; exit 1; }

for _ in $(seq 1200); do
    [ -f "$done_file" ] && break
    kill -0 "$app_pid" 2> /dev/null || { echo "the app exited during its script (see $log)" >&2; exit 1; }
    sleep 0.1
done
[ -f "$done_file" ] || { echo "the app did not finish its script" >&2; exit 1; }
# Once more, in case the first came before the app could read it; then a frame's time.
wake
sleep 0.3

# The window's visual may carry an alpha channel: the PNG keeps the colors only, as on Windows.
"${imp[@]}" -display "$display" -window "$window" png:- | "${im[@]}" png:- -alpha off "png:$out" ||
    { echo "the window could not be captured" >&2; exit 1; }
# A black capture means the window drew nothing (on Wayland too: it fills Weston's screen).
max=$("${im[@]}" "$out" -format "%[fx:int(255*maxima)]" info:)
[ "${max:-0}" -gt 8 ] || { echo "the capture is black: the window did not render (see $log)" >&2; exit 1; }
echo "$out"
