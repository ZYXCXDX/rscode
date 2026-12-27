//! shortcut: no webviews on Android yet; `supported` says so and callers show their fallback. The real
//! one needs an `android.webkit.WebView` over the native activity.

use std::rc::Rc;

use gpui::{App, Bounds, Pixels, Window};

use super::{Resources, Webview};

pub use std::rc::Rc as Retained;

pub type View = Rc<()>;

pub fn supported() -> bool {
    false
}

pub(super) struct Native;

impl Native {
    pub(super) fn new(_window: &Window, _resources: Rc<Resources>, _url: String) -> Self {
        Native
    }

    pub(super) fn view(&self) -> View {
        Rc::new(())
    }

    pub(super) fn hide(&self) {}

    pub(super) fn edit_command(&self, _command: &str) {}

    pub(super) fn take_keyboard(&self) {}

    pub(super) fn release_keyboard(&self) {}

    pub(super) fn has_keyboard(&self) -> bool {
        false
    }

    pub(super) fn open_inspector(&self) {}

    pub(super) fn evaluate(&self, _script: &str) {}
}

pub fn place(_view: &View, _window: &mut Window, _bounds: Bounds<Pixels>, _cx: &mut App) {}

pub struct ClipView;

impl ClipView {
    pub fn hide(&self) {}

    pub fn remove(&self) {}

    pub fn new(_window: &Window, _webview: &Webview) -> Retained<Self> {
        Retained::new(ClipView)
    }

    #[allow(clippy::too_many_arguments, reason = "the other platforms' signature")]
    pub fn place(&self, _webview: &View, _window: &mut Window, _bounds: Bounds<Pixels>, _webview_frame: Bounds<Pixels>, _hit_rects: Vec<Bounds<Pixels>>, _hole: Option<Bounds<Pixels>>, _cx: &mut App) {}
}
