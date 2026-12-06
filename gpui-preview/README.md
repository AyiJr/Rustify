# Rustify Native — Phase 2A

An independent GPUI 0.2.2 layout prototype for the Phase 1 repository. It does not modify `app/` or its Cargo.lock. No browser, Spotify access, filtering, or real audio playback is implemented here. All track data and playback state are illustrative. Navigation, track selection, previous/next, play/pause state, and accent switching are local interactive controls.

## Windows smoke test

Extract the ZIP in the repository root so that `gpui-preview/` sits next to `app/`. From the repository root in PowerShell:

```powershell
cargo run --manifest-path .\gpui-preview\Cargo.toml --release
```

The first run generates a separate Cargo.lock. Commit it once the build succeeds. Rust/MSVC/Windows SDK and a supported graphics driver are needed. If the compiler reports an additional missing tool or a minimum Rust version, use that exact error to diagnose before changing the working Phase 1 build. No `--locked` on the first run.

Check Home/Library/Now playing/Settings, selecting a sample, Prev/Next/Play/Pause, accent cycling, resize, and closing. Music does not play in this prototype. Continue using the existing Phase 1 binary for your real account and music. The next technical milestone is a Windows WebView2 child-window proof of concept using an isolated test profile; do not migrate real account state until it is stable.

References: https://docs.rs/crate/gpui/0.2.2/source/examples/hello_world.rs and https://gpui-kit.com/docs/webview/.

Validation: source reviewed against public examples, not compiled or run in Windows. No Rust toolchain was available in the authoring environment.
