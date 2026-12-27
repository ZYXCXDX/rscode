# Android Port: Handoff Notes

State as of 2026-12-28, on the `android` branch. `main` is not changed. Target: Android 10 (API 29) and later, `aarch64-linux-android`. The goal is RSCode running natively as an Android app.

## Done

- The whole `native/` workspace, `app` included, passes `cargo check` for Android (workflow `android-workspace.yml`). 
- A GPUI backend for Android is in `native/vendor/gpui-fast/crates/gpui_platform_android` (NativeActivity and the wgpu renderer), selected by the vendored `gpui_platform`.
- A trial APK (`port/android-app`, workflow `android-apk.yml`) runs on a real phone: system fonts, touch taps, return from background and rotation work.
- The extension host runs on a phone under Termux with Node and activates a test extension (`port/android-probe`). Built-in extensions such as Git are not tested.

- An APK of the editor builds (workflow `android-editor.yml`, entry `native/crates/app/src/android.rs`, VS Code files as the `vscode.tar` asset). Not yet run on a phone. A start that fails shows its log on the next start.
- A tap is a left click and a drag scrolls.

## Not Done

- The APK needs a JavaScript runtime (Node or Bun) for the extension host.
- No soft keyboard, scroll momentum, multi-touch, window insets (status bar, camera cutout) or text clipboard.
- Stubs that answer "unavailable" (marked `shortcut:` or explained in their `android.rs`): webviews, power, keyboard layout, global shortcuts, clipboard formats, screen reader, metered connection, signal sounds.
- The desktop builds were not checked after these changes.

## Traps

- Rust's `target_os` is `android`, not `linux`: code under `cfg(target_os = "linux")` is left out.
- CI is the test bed: each build's debug key is new, so uninstall the old trial app before installing.
