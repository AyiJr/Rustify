# Rustify Native — Phase 2B (Windows media companion)

Experimental source-only update for the existing `gpui-preview/` folder. It replaces the simulated player with a Windows Global System Media Transport Controls (GSMTC) bridge. The Phase 1 `app/` folder is NOT modified. No browser profile, tokens, cookies, or Spotify API are read. No filtering changes are included.

## Build and test (Windows)

1. Close the GPUI preview. Commit Phase 2A if desired. Extract the ZIP into the repository root and replace matching files in `gpui-preview/`. Keep your existing `Cargo.lock` if present. Cargo updates it when required.
2. Start your working Phase 1 Rustify using your usual command, sign in if needed, and play a song. Close/pause unrelated media apps. Verify Windows can see the track in its media controls.
3. From the repository root run:

```powershell
cargo run --manifest-path .\gpui-preview\Cargo.toml --release
```

4. Home shows the current Windows media session when available. Verify title, artist and source; click **Attach this session** only when it matches Rustify. Open **Now playing** and test play/pause. Test next/previous only when enabled. Try changing tracks in Phase 1 and verify the GPUI metadata updates. Disconnect via Home when finished. Disconnect does not pause playback.

## Limitations

- Two separate applications/windows, not an embedded WebView2. Phase 1 must keep running.
- Depends on WebView2 publishing a readable Windows media session. If Home shows no session, send a screenshot of the companion and Windows media controls. If the browser hosts multiple media sources, close unrelated media apps and verify the selected song before attaching. No automatic switching to another source.
- Media player controls and skip limits are respected. No access to Spotify playlists/search, album art, or account settings. No new content filtering or adblock features.
- The worker initializes WinRT on a separate thread, polls media state roughly once per second, and sends commands only on explicit user action. GPUI samples snapshots without blocking the GUI. The selected media session may need reattachment after restart.
- Source reviewed against GPUI 0.2.2 and Windows 0.62.2 API docs, ZIP integrity checked. No Windows toolchain or runtime in the authoring environment; compile and actual WebView2 session availability are unverified.

## Rollback

Restore `gpui-preview/` from your Phase 2A commit. Phase 1 does not need rebuilding. Do not delete your working Phase 1 or its browser data.
