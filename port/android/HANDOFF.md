# Android Port: Handoff Notes

State as of 2026-12-28, on the `android` branch. `main` is not changed. Target: Android 10 (API 29) and later, `aarch64-linux-android`. The goal is RSCode running natively as an Android app.

## Done

- The whole `native/` workspace, `app` included, passes `cargo check` for Android (workflow `android-workspace.yml`). It has not been linked or run.
- A GPUI backend for Android is in `native/vendor/gpui-fast/crates/gpui_platform_android` (NativeActivity and the wgpu renderer), selected by the vendored `gpui_platform`.
- A trial APK (`port/android-app`, workflow `android-apk.yml`) runs on a real phone: system fonts, touch taps, return from background and rotation work.
- The extension host runs on a phone under Termux with Node and activates a test extension (`port/android-probe`). Built-in extensions such as Git are not tested.

## Not Done

- `app` has no Android entry point (`android_main`, a `cdylib`) and is not packaged in an APK.
- `app` reads the VS Code tree at run time; the APK needs those files and a way to find them.
- The APK needs a JavaScript runtime (Node or Bun) for the extension host.
- No soft keyboard, scrolling, multi-touch, window insets (status bar, camera cutout) or text clipboard.
- Stubs that answer "unavailable" (marked `shortcut:` or explained in their `android.rs`): webviews, power, keyboard layout, global shortcuts, clipboard formats, screen reader, metered connection, signal sounds.
- The desktop builds were not checked after these changes.

## Traps

- Rust's `target_os` is `android`, not `linux`: code under `cfg(target_os = "linux")` is left out.
- CI is the test bed: each build's debug key is new, so uninstall the old trial app before installing.
