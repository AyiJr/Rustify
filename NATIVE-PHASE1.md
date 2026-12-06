# Rustify Native — phase 1 (experimental)

This source variant is based on the supplied Rustify 0.3.0 archive. It adds an
opt-in `native-chrome` Cargo feature. When selected, the Windows caption
replaces the HTML/JS title bar and only the Spotify WebView is instantiated.
No additional dependencies, private Spotify API integrations, or changes to
playback, authentication, browser extension loading, DRM, or ad filtering were
introduced. The existing local profile and single-instance mutex are retained.
The Spotify content area is still a web player, not a GPUI/ZGUI interface.

## Build on Windows 10/11 x64

Install Rust (MSVC toolchain), Visual Studio C++ Build Tools / Windows SDK,
and Microsoft Edge WebView2 Runtime. Run PowerShell from the extracted Rustify
folder. Quit the original Rustify from its tray before launching this variant.

```powershell
cd app
cargo build --locked --release --features "native-chrome,ublock"
if ($LASTEXITCODE -ne 0) { throw "Build failed" }
# Existing upstream script fetches the pinned, SHA-256 checked extension.
& .\installer\fetch-ublock.ps1
if ($LASTEXITCODE -ne 0) { throw "Extension fetch failed" }
$ext = Join-Path (Get-Location) "installer\ublock-payload"
if (-not (Test-Path (Join-Path $ext "manifest.json"))) { throw "Missing extension" }
.\target\release\rustify.exe --ublock-ext "$ext"
```

The archive does not contain the extension payload or a compiled executable.
Use the upstream build without `native-chrome` to restore the original chrome.
The original feature `ublock` remains opt-in, and the original installer build
is not changed. For an independent profile, a later phase would need to change
both the profile path and single-instance identity.

## Verification checklist (not yet run on Windows)

1. Launch the original and native builds separately, never concurrently.
2. Check `%LOCALAPPDATA%\Rustify\rustify.log` for `chrome_mode=native`,
   `main_webview_ready`, and `chrome_bar_skipped`; confirm no new
   `chrome_bar_ready` line for that launch.
3. Check native caption, resize, maximize/restore, scaling and snap behavior.
4. Check Spotify login, playlist, play/pause, media keys and tray close/restore.
5. Confirm `ublock_install_ok` for the existing extension load. This does not
   prove all ads are blocked; filtering behavior remains the upstream behavior.
6. Compare whole-process-tree memory and CPU for playback and paused states
   under equivalent conditions. No performance improvement is claimed without
   measurements.

## Next phase

A true GPUI/ZGUI integration requires a Windows prototype that can parent a
Wry child HWND in a native GUI window, route resize/DPI/events, and preserve
WebView2 lifetime and authentication. Establish this before replacing any
Spotify UI. The supplied archive was inspected and the modifications checked
statically; no Windows/Rust build or runtime test was available in this session.
