# Phase 3A Fix 2 — live playback clock

The native progress bars now share a local monotonic playback clock. Windows snapshots include the original position in milliseconds, LastUpdatedTime (UTC), and playback rate (1x fallback). The UI ticks every 250 ms, while the media worker retains its existing one-second polling interval. Fresh timeline snapshots re-anchor the estimate; unchanged snapshots do not reset it. Pause/resume freezes/resumes the local clock when the source position is unchanged. Position is bounded by duration, clears on detach, and re-anchors on track changes. The UI polling task skips WebView startup to reduce reentrant update risk. This is an estimate between source reports, not direct audio measurement. Seek remains read-only.

Extract over the existing gpui-preview directory, keep Cargo.lock and target, and run from the repository root: `cargo run --manifest-path .\gpui-preview\Cargo.toml --release`. No change to browser.rs, the persistent login profile, extension behavior, or dependencies. Test with a playing track, pause for five seconds, resume, change tracks, and seek in Spotify if supported; compare the native time with the web player. Source reports can be delayed or absent, so corrections are limited to the information exposed by Windows. Unit tests for the standalone clock can be run with `rustc --edition=2021 --test .\gpui-preview\src\clock.rs -o "$env:TEMP\rustify-clock-tests.exe"` then `& "$env:TEMP\rustify-clock-tests.exe"`. The authoring environment has no Rust compiler, so compilation and unit tests remain unverified.

---

# Phase 3A Fix 1 — WebView startup reentrancy

The reported backtrace shows a GPUI RefCell borrow panic while Wry's build_as_child pumps native messages. This revision snapshots the native parent handle in a short GPUI update, constructs the child on a GPUI foreground task outside any entity update, then attaches it in a second update. The child starts hidden and is laid out using the current tab/window. A loading guard prevents duplicate opens and normal window closure during startup. Media timeline, profile, navigation rules and Cargo dependencies remain unchanged.

Extract over gpui-preview, preserving Cargo.lock and target. Run from the repository root without optional extension arguments while diagnosing. Set RUST_BACKTRACE=full first. Open Spotify, switch tabs, attach the matching media session, and check timeline. Repeat after closing and reopening the application. If the startup hangs, report the last log line; if it panics, report the complete backtrace. This is a targeted experimental fix, not Windows compile/runtime validated. The normal close button is temporarily disabled while startup is in progress; a hung startup may require ending this preview process via Task Manager. Phase 1 and the prior working Phase 2C remain fallbacks.

---

# Phase 3A — native playback timeline (experimental)

Based on the Phase 2C Hotfix. Browser source, profile, extension handling and Cargo dependencies are unchanged. Native Now Playing and the bottom player now display elapsed time, duration and progress when Windows exposes valid timeline properties. Positions are the reported snapshots, not an interpolated clock; they may update irregularly. No seek control, artwork, native playlist synchronization or new filtering is implemented here. An unavailable timeline shows --:--.

Commit Phase 2C before replacing files. Keep its Cargo.lock if present. From the repository root, run `cargo run --manifest-path .\gpui-preview\Cargo.toml --release`. Open Spotify, play a track, return to Home and attach the matching media session. Switch to Now playing and compare the timestamps with Spotify. Pause, resume and change tracks; check that playback continues when the WebView is hidden.

Windows compilation/runtime testing remains outstanding.

---

# Phase 2C diagnostic hotfix

This patch forces GPUI's Windows compatibility renderer before initialization, keeps a native recovery toolbar above the child WebView, and logs navigation/page-load/popup events by hostname only. It does not change the login allowlist, extension behavior, or profile. The toolbar's Back to Spotify button requests the official web player start page; Close player drops the child. No compile/runtime validation was possible in the authoring environment.

Run without extension arguments while debugging. From the repository root, enter each line separately, in order:

```powershell
$env:RUST_BACKTRACE = "full"
$env:GPUI_DISABLE_DIRECT_COMPOSITION = "1"
cargo run --manifest-path .\gpui-preview\Cargo.toml --release
```

If it is still blank, try resizing once and report whether the new toolbar remains visible, and whether the terminal reports page finished or blocked navigation. Do not share credentials or login URLs. Keep Phase 1 unchanged as fallback.

---

# Rustify Native — Phase 2C (experimental)

Single-window GPUI + Wry/WebView2 integration test for Windows. Based on the Phase 2B preview, with its existing Windows media bridge. No change to `app/` (Phase 1). No external Spotify API, no Client ID, no custom playback engine.

## Run

Commit Phase 2B first. Extract this archive in the repository root, replacing the existing `gpui-preview` source files. Keep your local `Cargo.lock` and `target/` directory; Cargo can update the lockfile for the new dependencies. Close any other media players and Phase 1 (including its tray instance) before testing.

```powershell
cargo run --manifest-path .\gpui-preview\Cargo.toml --release
```

On the native sidebar, choose Spotify, then Open Spotify. A child WebView2 should occupy only the right-side content area. Sign in directly on the Spotify page using your normal login. A new persistent profile is stored at `%LOCALAPPDATA%\Rustify-GPUI\WebView2`; Phase 1's browser profile is not reused or copied. Do not share this profile with other users. The allowed HTTPS navigation hosts match Phase 1; popups and downloads are denied, so some federated login flows may not work. No credentials or tokens are extracted or logged.

Optional: if you already have a trusted unpacked extension from Phase 1, this preview retains the same explicit opt-in extension loading mechanism. Use the existing local folder containing `manifest.json`:

```powershell
$ext = (Resolve-Path .\app\installer\ublock-payload).Path
cargo run --manifest-path .\gpui-preview\Cargo.toml --release -- --ublock-ext "$ext"
```

Settings displays the extension installation callback status (not a measure of filtering). No extension is downloaded, no new blocking/skip logic is added, and filtering efficacy is not verified. Use extensions only if you trust them and understand the service terms.

## Test in this order

1. Native window opens and navigation works.
2. Spotify tab -> Open Spotify: web player loads in the right-hand panel; native sidebar and bottom bar stay visible and clickable.
3. Log in and play a track. Switch Home; the child should hide without being destroyed. Background playback is runtime-dependent.
4. Verify the Windows media session shown on Home is actually the embedded Spotify player (not another app), then click Attach this session. Confirm track/artist and play/pause; test previous/next only when available.
5. Return to Spotify. Playback and login should still be present. Resize, maximize, restore; ensure child stays inside the intended rectangle. Test a second monitor if available.
6. Settings -> Close embedded player should close the child and detach the media bridge. Reopen Spotify and verify session persistence.
7. Close and reopen the program; verify the login persists. If using an extension, confirm installation status separately; that status does not prove ads are blocked.

If WebView startup fails, copy the native error message; if the application freezes or exits, send the terminal output. If the browser covers native controls, close it and report the window scale and dimensions. Phase 1 remains available as fallback.

## Scope and known limitations

- GPUI 0.2.2 and Wry 0.57.4; native HWND child and GPUI window bounds observer. The child is created on the UI thread after a user click. This integration may fail due to COM, message loop, focus, child-window z-order, or DPI handling. Not compiled or run on Windows in the authoring environment.
- One user-visible window, not one OS process: WebView2 creates browser subprocesses. The native bar and the web player's own controls both exist at this stage.
- Native Library is a placeholder. Search, playlists, and authentication remain in the official web player. Media controls depend on Windows reporting the selected session. Explicit attach is required, with no automatic switching to other players.
- No Phase 1 memory-trimming, tray, single-instance lock, or installer integration is carried into the GPUI preview yet. Run only one preview at a time. No benchmark or ad-free guarantee.

## Phase 3B experimental
- Album artwork from the attached Windows media session (PNG/JPEG/WebP up to 4 MiB); cached per track, fallback music glyph if unavailable. No external requests or account token access.
- Click either timeline to seek when the session advertises position control. The worker validates track identity and current allowed seek bounds, and the display waits for actual position reports. No dragging yet.
- Existing clock, browser profile, and browser code unchanged. Storage_Streams Windows feature added.
- Windows compilation/runtime untested; verify with cargo run --manifest-path .\gpui-preview\Cargo.toml --release.
