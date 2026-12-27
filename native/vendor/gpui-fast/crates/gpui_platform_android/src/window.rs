//! The one window: the activity's `ANativeWindow`, drawn by the wgpu renderer. Android takes
//! the surface away in the background, so the renderer drops and rebuilds only the surface.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use android_activity::AndroidApp;
use android_activity::ndk::native_window::NativeWindow;
use gpui::{
    Bounds, Capslock, DevicePixels, DispatchEventResult, GpuSpecs, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PlatformAtlas, PlatformDisplay, PlatformInput,
    PlatformInputHandler, PlatformWindow, Point, PromptButton, PromptLevel, RequestFrameOptions,
    Scene, ScrollDelta, ScrollEvent, Size, WindowAppearance, WindowBackgroundAppearance, WindowBounds, WindowControlArea,
    WindowVisibility, point, px, size,
};
use gpui_renderer_wgpu::{GpuContext, WgpuRenderer, WgpuSurfaceConfig};
use raw_window_handle as rwh;

#[derive(Clone, Debug)]
struct Surface(NativeWindow);

impl rwh::HasWindowHandle for Surface {
    fn window_handle(&self) -> Result<rwh::WindowHandle<'_>, rwh::HandleError> {
        let handle = rwh::AndroidNdkWindowHandle::new(self.0.ptr().cast());
        // SAFETY: `self.0` holds a reference on the ANativeWindow for as long as `self` is borrowed.
        Ok(unsafe { rwh::WindowHandle::borrow_raw(handle.into()) })
    }
}

impl rwh::HasDisplayHandle for Surface {
    fn display_handle(&self) -> Result<rwh::DisplayHandle<'_>, rwh::HandleError> {
        Ok(rwh::DisplayHandle::android())
    }
}

#[derive(Default)]
struct Callbacks {
    request_frame: Option<Box<dyn FnMut(RequestFrameOptions)>>,
    input: Option<Box<dyn FnMut(PlatformInput) -> DispatchEventResult>>,
    resize: Option<Box<dyn FnMut(Size<Pixels>, f32)>>,
    active: Option<Box<dyn FnMut(bool)>>,
    visibility: Option<Box<dyn FnMut(WindowVisibility)>>,
}

/// Calls a callback with the slot empty, so the callback may call back into the window.
macro_rules! emit {
    ($state:expr, $name:ident $(, $argument:expr)*) => {{
        let callback = $state.callbacks.borrow_mut().$name.take();
        if let Some(mut callback) = callback {
            callback($($argument),*);
            $state.callbacks.borrow_mut().$name.get_or_insert(callback);
        }
    }};
}

#[derive(Clone, Copy)]
struct Drag {
    start: Point<Pixels>,
    last: Point<Pixels>,
    scrolling: bool,
}

pub struct WindowState {
    drag: Cell<Option<Drag>>,
    app: AndroidApp,
    renderer: RefCell<WgpuRenderer>,
    gpu: GpuContext,
    callbacks: RefCell<Callbacks>,
    input_handler: RefCell<Option<PlatformInputHandler>>,
    size: Cell<Size<DevicePixels>>,
    pointer: Cell<Point<Pixels>>,
    has_surface: Cell<bool>,
    active: Cell<bool>,
    first_frame: Cell<bool>,
}

fn surface_size(window: &NativeWindow) -> Size<DevicePixels> {
    size(
        DevicePixels(window.width().max(1)),
        DevicePixels(window.height().max(1)),
    )
}

fn surface_config(size: Size<DevicePixels>) -> WgpuSurfaceConfig {
    WgpuSurfaceConfig {
        size,
        transparent: false,
        preferred_present_mode: None,
    }
}

impl WindowState {
    pub fn new(app: AndroidApp, gpu: GpuContext) -> anyhow::Result<Rc<Self>> {
        let window = app
            .native_window()
            .ok_or_else(|| anyhow::anyhow!("the activity has no native window yet"))?;
        let size = surface_size(&window);
        let renderer = WgpuRenderer::new(
            gpu.clone(),
            &Surface(window),
            surface_config(size),
            None,
        )?;
        Ok(Rc::new(Self {
            app,
            drag: Cell::default(),
            renderer: RefCell::new(renderer),
            gpu,
            callbacks: RefCell::default(),
            input_handler: RefCell::default(),
            size: Cell::new(size),
            pointer: Cell::default(),
            has_surface: Cell::new(true),
            active: Cell::new(true),
            first_frame: Cell::new(true),
        }))
    }

    fn scale(&self) -> f32 {
        // 160 dpi is one logical pixel per physical pixel.
        self.app.config().density().map_or(1.0, |dpi| dpi as f32 / 160.0)
    }

    fn logical_size(&self) -> Size<Pixels> {
        let device = self.size.get();
        let scale = self.scale();
        size(
            px(device.width.0 as f32 / scale),
            px(device.height.0 as f32 / scale),
        )
    }

    pub fn surface_created(&self) {
        let Some(window) = self.app.native_window() else {
            return;
        };
        if !self.has_surface.get() {
            let size = surface_size(&window);
            let gpu = self.gpu.borrow();
            let Some(context) = gpu.as_ref() else {
                return;
            };
            let replaced = self.renderer.borrow_mut().replace_surface(
                &Surface(window),
                surface_config(size),
                &context.instance,
            );
            if let Err(error) = replaced {
                log::error!("cannot rebuild the surface: {error:#}");
                return;
            }
            self.has_surface.set(true);
            self.first_frame.set(true);
        }
        emit!(self, visibility, WindowVisibility::Visible);
        self.resized();
    }

    pub fn surface_destroyed(&self) {
        self.has_surface.set(false);
        self.renderer.borrow_mut().unconfigure_surface();
        emit!(self, visibility, WindowVisibility::Hidden);
    }

    pub fn resized(&self) {
        let Some(window) = self.app.native_window() else {
            return;
        };
        let size = surface_size(&window);
        self.size.set(size);
        self.renderer.borrow_mut().update_drawable_size(size);
        self.first_frame.set(true);
        emit!(self, resize, self.logical_size(), self.scale());
    }

    pub fn set_active(&self, active: bool) {
        self.active.set(active);
        emit!(self, active, active);
    }

    pub fn frame(&self) {
        if !self.has_surface.get() {
            return;
        }
        let first = self.first_frame.replace(false);
        emit!(
            self,
            request_frame,
            RequestFrameOptions {
                require_presentation: first,
                force_render: first,
                ..Default::default()
            }
        );
    }

    fn position(&self, x: f32, y: f32) -> Point<Pixels> {
        let scale = self.scale();
        point(px(x / scale), px(y / scale))
    }

    /// One finger: a tap is a left click, a drag scrolls. `x` and `y` are physical pixels.
    pub fn touch_down(&self, x: f32, y: f32) {
        let position = self.position(x, y);
        self.drag.set(Some(Drag {
            start: position,
            last: position,
            scrolling: false,
        }));
    }

    pub fn touch_move(&self, x: f32, y: f32) {
        let Some(mut drag) = self.drag.get() else {
            return;
        };
        let position = self.position(x, y);
        let moved = position - drag.start;
        // Android's touch slop: less than this is still a tap.
        drag.scrolling |= moved.x.abs() > px(8.) || moved.y.abs() > px(8.);
        if drag.scrolling {
            let delta = position - drag.last;
            drag.last = position;
            self.pointer.set(position);
            emit!(
                self,
                input,
                PlatformInput::Scroll(ScrollEvent {
                    // The pan stays with what it began on.
                    position: drag.start,
                    delta: ScrollDelta::Pixels(delta),
                    ..Default::default()
                })
            );
        }
        self.drag.set(Some(drag));
    }

    pub fn touch_up(&self, x: f32, y: f32) {
        if self.drag.take().is_none_or(|drag| drag.scrolling) {
            return;
        }
        let position = self.position(x, y);
        self.pointer.set(position);
        emit!(
            self,
            input,
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers: Modifiers::default(),
            })
        );
        emit!(
            self,
            input,
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            })
        );
        emit!(
            self,
            input,
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
            })
        );
    }

    pub fn touch_cancel(&self) {
        self.drag.set(None);
    }
}

pub struct AndroidWindow {
    pub state: Rc<WindowState>,
    pub display: Rc<dyn PlatformDisplay>,
}

impl rwh::HasWindowHandle for AndroidWindow {
    fn window_handle(&self) -> Result<rwh::WindowHandle<'_>, rwh::HandleError> {
        // The surface comes and goes with the activity, so no borrowed handle is given out.
        Err(rwh::HandleError::Unavailable)
    }
}

impl rwh::HasDisplayHandle for AndroidWindow {
    fn display_handle(&self) -> Result<rwh::DisplayHandle<'_>, rwh::HandleError> {
        Ok(rwh::DisplayHandle::android())
    }
}

impl PlatformWindow for AndroidWindow {
    fn bounds(&self) -> Bounds<Pixels> {
        Bounds::new(Point::default(), self.state.logical_size())
    }
    fn is_maximized(&self) -> bool {
        true
    }
    fn window_bounds(&self) -> WindowBounds {
        WindowBounds::Fullscreen(self.bounds())
    }
    fn content_size(&self) -> Size<Pixels> {
        self.state.logical_size()
    }
    fn resize(&mut self, _size: Size<Pixels>) {}
    fn scale_factor(&self) -> f32 {
        self.state.scale()
    }
    fn appearance(&self) -> WindowAppearance {
        WindowAppearance::Dark
    }
    fn display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        Some(self.display.clone())
    }
    fn mouse_position(&self) -> Point<Pixels> {
        self.state.pointer.get()
    }
    fn modifiers(&self) -> Modifiers {
        Modifiers::default()
    }
    fn capslock(&self) -> Capslock {
        Capslock::default()
    }
    fn set_input_handler(&mut self, input_handler: PlatformInputHandler) {
        *self.state.input_handler.borrow_mut() = Some(input_handler);
    }
    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.state.input_handler.borrow_mut().take()
    }
    fn prompt(
        &self,
        _level: PromptLevel,
        _msg: &str,
        _detail: Option<&str>,
        _answers: &[PromptButton],
    ) -> Option<futures::channel::oneshot::Receiver<usize>> {
        None
    }
    fn activate(&self) {}
    fn is_active(&self) -> bool {
        self.state.active.get()
    }
    fn visibility(&self) -> WindowVisibility {
        if self.state.has_surface.get() {
            WindowVisibility::Visible
        } else {
            WindowVisibility::Hidden
        }
    }
    fn is_hovered(&self) -> bool {
        false
    }
    fn background_appearance(&self) -> WindowBackgroundAppearance {
        WindowBackgroundAppearance::Opaque
    }
    fn set_title(&mut self, _title: &str) {}
    fn set_background_appearance(&self, _appearance: WindowBackgroundAppearance) {}
    fn minimize(&self) {}
    fn zoom(&self) {}
    fn toggle_fullscreen(&self) {}
    fn is_fullscreen(&self) -> bool {
        true
    }
    fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>) {
        self.state.callbacks.borrow_mut().request_frame = Some(callback);
    }
    fn on_input(&self, callback: Box<dyn FnMut(PlatformInput) -> DispatchEventResult>) {
        self.state.callbacks.borrow_mut().input = Some(callback);
    }
    fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        self.state.callbacks.borrow_mut().active = Some(callback);
    }
    fn on_visibility_change(&self, callback: Box<dyn FnMut(WindowVisibility)>) {
        self.state.callbacks.borrow_mut().visibility = Some(callback);
    }
    fn on_hover_status_change(&self, _callback: Box<dyn FnMut(bool)>) {}
    fn on_resize(&self, callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        self.state.callbacks.borrow_mut().resize = Some(callback);
    }
    fn on_moved(&self, _callback: Box<dyn FnMut()>) {}
    fn on_display_changed(&self, _callback: Box<dyn FnMut()>) {}
    fn on_should_close(&self, _callback: Box<dyn FnMut() -> bool>) {}
    fn on_hit_test_window_control(&self, _callback: Box<dyn FnMut() -> Option<WindowControlArea>>) {}
    fn on_close(&self, _callback: Box<dyn FnOnce()>) {}
    fn on_appearance_changed(&self, _callback: Box<dyn FnMut()>) {}
    fn draw(&self, scene: &Scene) {
        if self.state.has_surface.get() {
            self.state.renderer.borrow_mut().draw(scene);
        }
    }
    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        self.state.renderer.borrow().sprite_atlas().clone()
    }
    fn is_subpixel_rendering_supported(&self) -> bool {
        false
    }
    fn gpu_specs(&self) -> Option<GpuSpecs> {
        self.state.renderer.borrow().gpu_specs()
    }
    fn update_ime_position(&self, _bounds: Bounds<Pixels>) {}
}
