# A real check of dictation, for the user to run: fetches one speech model of the catalog (a few
# hundred MB from Hugging Face, from the revision the catalog pins, checked by size and SHA-256 as
# it comes) into this machine's model folder, the one a1pa uses, then transcribes a recorded WAV
# file through the same worker process as the app, and says how long each step took. The
# microphone is never opened.
#
# Usage: powershell -File tools/dictation-check.ps1 -Wav <file.wav> [-Language fr] [-Model smallest]
#
# -Wav       a WAV recording (Windows' Sound Recorder saves one when its format is set to WAV);
#            any rate, any channels, 8 to 32-bit samples or 32-bit floats.
# -Language  the language spoken (an ISO code: fr, en, de...). Default: fr.
# -Model     a model id of the catalog (crates/engine/src/dictation/models.json), or "smallest":
#            the smallest model that speaks the language. Default: smallest.
#
# A model already in the folder is not fetched again; the app lists it as present. It is removed
# from the app's settings (Dictation), like any other.

param(
    [Parameter(Mandatory = $true)][string]$Wav,
    [string]$Language = "fr",
    [string]$Model = "smallest"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$wavPath = (Resolve-Path -LiteralPath $Wav).Path

# The examples only (the check is one), with the workspace's features (AGENTS.md section 5): the
# app's own binary, which may be running, is not linked again.
& powershell -NoProfile -File (Join-Path $PSScriptRoot "cargo.ps1") build --workspace --examples
if ($LASTEXITCODE -ne 0) { throw "The build failed." }

$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root "target" }
$check = Join-Path $target "debug\examples\dictate.exe"
& $check $Model $wavPath $Language
exit $LASTEXITCODE
