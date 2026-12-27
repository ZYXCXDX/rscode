//! GPUI on Android: a `gpui::Platform` over `android-activity`'s `NativeActivity` and
//! gpui-fast's wgpu renderer, plus the first trial app (one window of text, one tap counter).
//! The whole crate is empty on every other target.
#![cfg(target_os = "android")]

mod app;
mod dispatcher;
mod platform;
mod window;
