//! GPUI on Android: a `gpui::Platform` over `android-activity`'s `NativeActivity` and the wgpu
//! renderer. The whole crate is empty on every other target.
#![cfg(target_os = "android")]

mod dispatcher;
mod platform;
mod window;

use std::rc::Rc;
use std::sync::Mutex;

pub use android_activity::AndroidApp;

static APP: Mutex<Option<AndroidApp>> = Mutex::new(None);

/// Hands over the activity that `android_main` received. Call it before [`current_platform`];
/// Android may start the activity again in the same process, which replaces the old one.
pub fn init(app: AndroidApp) {
    *APP.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(app);
}

/// The platform for the activity given to [`init`].
pub fn current_platform() -> Rc<dyn gpui::Platform> {
    let app = APP
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .expect("gpui_platform_android::init was not called");
    platform::AndroidPlatform::new(app).expect("failed to initialize the Android platform")
}
