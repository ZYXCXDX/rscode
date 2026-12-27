//! `gpui::Platform` for Android. Services the trial app does not use answer with an error or
//! do nothing: file pickers, clipboard, credentials, menus, soft keyboard.

use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use android_activity::input::{InputEvent, MotionAction};
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent};
use anyhow::{Result, anyhow};
use futures::channel::oneshot;
use gpui::{
    Action, ActivityGuard, AnyWindowHandle, Bounds, ClipboardItem,
    CursorStyle, DisplayId, DummyKeyboardMapper, ForegroundExecutor, Keymap, Menu, MenuItem,
    PathPromptOptions, Pixels, Platform, PlatformDisplay, PlatformKeyboardLayout,
    PlatformKeyboardMapper, PlatformTextSystem, PlatformWindow, Task, ThermalState,
    WindowAppearance, WindowParams, point, px, size,
};
use gpui_renderer_wgpu::{CosmicTextSystem, GpuContext};

use crate::dispatcher::AndroidDispatcher;
use crate::window::{AndroidWindow, WindowState};

/// `fontdb` does not know where Android keeps its fonts, so these are read by path.
const FALLBACK_FONT: &[u8] = include_bytes!(
    "../../../assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf"
);

const FONTS: [&str; 2] = [
    "/system/fonts/Roboto-Regular.ttf",
    "/system/fonts/DroidSansMono.ttf",
];

fn unsupported<T>() -> Result<T> {
    Err(anyhow!("not supported on Android yet"))
}

#[derive(Debug)]
struct Screen(Bounds<Pixels>);

impl PlatformDisplay for Screen {
    fn id(&self) -> DisplayId {
        DisplayId::new(0)
    }
    fn uuid(&self) -> Result<uuid::Uuid> {
        Ok(uuid::Uuid::nil())
    }
    fn bounds(&self) -> Bounds<Pixels> {
        self.0
    }
    fn refresh_interval(&self) -> Option<Duration> {
        None
    }
}

struct Layout;

impl PlatformKeyboardLayout for Layout {
    fn id(&self) -> &str {
        "android"
    }
    fn name(&self) -> &str {
        "Android"
    }
}

pub struct AndroidPlatform {
    app: AndroidApp,
    dispatcher: Arc<AndroidDispatcher>,
    foreground: ForegroundExecutor,
    text_system: Arc<CosmicTextSystem>,
    gpu: GpuContext,
    window: RefCell<Option<(AnyWindowHandle, Rc<WindowState>)>>,
    quit: Cell<bool>,
}

impl AndroidPlatform {
    pub fn new(app: AndroidApp) -> Result<Rc<Self>> {
        let dispatcher = AndroidDispatcher::new(app.create_waker());
        let text_system = Arc::new(CosmicTextSystem::new_without_system_fonts("IBM Plex Sans"));
        let mut fonts: Vec<std::borrow::Cow<'static, [u8]>> = vec![FALLBACK_FONT.into()];
        fonts.extend(
            FONTS
                .iter()
                .filter_map(|path| std::fs::read(path).ok().map(Into::into)),
        );
        text_system.add_fonts(fonts)?;
        Ok(Rc::new(Self {
            foreground: ForegroundExecutor::new(dispatcher.clone()),
            app,
            dispatcher,
            text_system,
            gpu: GpuContext::default(),
            window: RefCell::default(),
            quit: Cell::new(false),
        }))
    }

    fn screen(&self) -> Rc<dyn PlatformDisplay> {
        let scale = self.app.config().density().map_or(1.0, |dpi| dpi as f32 / 160.0);
        let (width, height) = self.app.native_window().map_or((360, 640), |window| {
            (window.width(), window.height())
        });
        Rc::new(Screen(Bounds::new(
            point(px(0.), px(0.)),
            size(px(width as f32 / scale), px(height as f32 / scale)),
        )))
    }

    fn current_window(&self) -> Option<Rc<WindowState>> {
        self.window.borrow().as_ref().map(|(_, state)| state.clone())
    }

    /// One turn of the looper: lifecycle, input, main-thread tasks.
    fn turn(&self, timeout: Option<Duration>) {
        self.app.poll_events(timeout, |event| {
            let PollEvent::Main(event) = event else {
                return;
            };
            if matches!(event, MainEvent::Destroy) {
                self.quit.set(true);
            }
            let Some(window) = self.current_window() else {
                return;
            };
            match event {
                MainEvent::InitWindow { .. } => window.surface_created(),
                MainEvent::TerminateWindow { .. } => window.surface_destroyed(),
                MainEvent::WindowResized { .. } | MainEvent::ConfigChanged { .. } => {
                    window.resized()
                }
                MainEvent::GainedFocus => window.set_active(true),
                MainEvent::LostFocus => window.set_active(false),
                _ => {}
            }
        });
        self.read_input();
        self.dispatcher.run_main_tasks();
    }

    fn read_input(&self) {
        let Some(window) = self.current_window() else {
            return;
        };
        let Ok(mut events) = self.app.input_events_iter() else {
            return;
        };
        // Back and volume keys stay with the system.
        while events.next(|event| {
            let InputEvent::MotionEvent(motion) = event else {
                return InputStatus::Unhandled;
            };
            let pointer = motion.pointer_at_index(0);
            match motion.action() {
                MotionAction::Down => window.touch_down(pointer.x(), pointer.y()),
                MotionAction::Move => window.touch_move(pointer.x(), pointer.y()),
                MotionAction::Up => window.touch_up(pointer.x(), pointer.y()),
                MotionAction::Cancel => window.touch_cancel(),
                _ => {}
            }
            InputStatus::Handled
        }) {}
    }
}

impl Platform for AndroidPlatform {
    fn platform_info(&self) -> gpui::PlatformInfo {
        gpui::PlatformInfo {
            os: gpui::OperatingSystem::Android,
            target: gpui::PlatformTarget::Native,
        }
    }
    fn foreground_executor(&self) -> ForegroundExecutor {
        self.foreground.clone()
    }
    fn text_system(&self) -> Arc<dyn PlatformTextSystem> {
        self.text_system.clone()
    }

    fn run(&self, on_finish_launching: Box<dyn 'static + FnOnce()>) {
        // A window can be opened only after Android has made the surface.
        while self.app.native_window().is_none() && !self.quit.get() {
            self.turn(None);
        }
        if !self.quit.get() {
            on_finish_launching();
        }
        while !self.quit.get() {
            // About one frame at 60 Hz while visible; the waker ends the wait early.
            let timeout = self
                .app
                .native_window()
                .map(|_| Duration::from_millis(16));
            self.turn(timeout);
            if let Some(window) = self.current_window() {
                window.frame();
            }
        }
    }

    fn quit(&self) {
        self.quit.set(true);
    }
    fn restart(&self, _binary_path: Option<PathBuf>, _arguments: Vec<OsString>) {}
    fn activate(&self, _ignoring_other_apps: bool) {}
    fn hide(&self) {}
    fn hide_other_apps(&self) {}
    fn unhide_other_apps(&self) {}

    fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>> {
        vec![self.screen()]
    }
    fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        Some(self.screen())
    }
    fn on_displays_changed(&self, _callback: Box<dyn FnMut()>) {}
    fn active_window(&self) -> Option<AnyWindowHandle> {
        self.window.borrow().as_ref().map(|(handle, _)| *handle)
    }
    fn open_window(
        &self,
        handle: AnyWindowHandle,
        _options: WindowParams,
    ) -> Result<Box<dyn PlatformWindow>> {
        if self.window.borrow().is_some() {
            return Err(anyhow!("Android shows one window"));
        }
        let state = WindowState::new(self.app.clone(), self.gpu.clone())?;
        *self.window.borrow_mut() = Some((handle, state.clone()));
        Ok(Box::new(AndroidWindow {
            state,
            display: self.screen(),
        }))
    }
    fn window_appearance(&self) -> WindowAppearance {
        WindowAppearance::Dark
    }

    fn open_url(&self, _url: &str) {}
    fn on_open_urls(&self, _callback: Box<dyn FnMut(Vec<String>)>) {}
    fn register_url_scheme(&self, _url: &str) -> Task<Result<()>> {
        Task::ready(unsupported())
    }
    fn prompt_for_paths(
        &self,
        _options: PathPromptOptions,
    ) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>> {
        let (sender, receiver) = oneshot::channel();
        sender.send(unsupported()).ok();
        receiver
    }
    fn prompt_for_new_path(
        &self,
        _directory: &Path,
        _suggested_name: Option<&str>,
    ) -> oneshot::Receiver<Result<Option<PathBuf>>> {
        let (sender, receiver) = oneshot::channel();
        sender.send(unsupported()).ok();
        receiver
    }
    fn can_select_mixed_files_and_dirs(&self) -> bool {
        false
    }
    fn reveal_path(&self, _path: &Path) {}
    fn open_with_system(&self, _path: &Path) {}

    fn on_quit(&self, _callback: Box<dyn FnMut() -> bool>) {}
    fn on_reopen(&self, _callback: Box<dyn FnMut()>) {}
    fn on_system_sleep(&self, _callback: Box<dyn FnMut()>) {}
    fn on_system_wake(&self, _callback: Box<dyn FnMut()>) {}
    fn set_menus(&self, _menus: Vec<Menu>, _keymap: &Keymap) {}
    fn set_dock_menu(&self, _menu: Vec<MenuItem>, _keymap: &Keymap) {}
    fn on_app_menu_action(&self, _callback: Box<dyn FnMut(&dyn Action)>) {}
    fn on_will_open_app_menu(&self, _callback: Box<dyn FnMut()>) {}
    fn on_validate_app_menu_command(&self, _callback: Box<dyn FnMut(&dyn Action) -> bool>) {}

    fn thermal_state(&self) -> ThermalState {
        ThermalState::Nominal
    }
    fn on_thermal_state_change(&self, _callback: Box<dyn FnMut()>) {}
    fn prevent_idle_sleep(&self, _reason: &str) -> Task<Result<ActivityGuard>> {
        Task::ready(unsupported())
    }
    fn app_path(&self) -> Result<PathBuf> {
        unsupported()
    }
    fn path_for_auxiliary_executable(&self, _name: &str) -> Result<PathBuf> {
        unsupported()
    }
    fn set_cursor_style(&self, _style: CursorStyle) {}
    fn hide_cursor_until_mouse_moves(&self) {}
    fn is_cursor_visible(&self) -> bool {
        false
    }
    fn should_auto_hide_scrollbars(&self) -> bool {
        true
    }
    fn read_from_clipboard(&self) -> Option<ClipboardItem> {
        None
    }
    fn write_to_clipboard(&self, _item: ClipboardItem) {}
    fn write_credentials(&self, _url: &str, _username: &str, _password: &[u8]) -> Task<Result<()>> {
        Task::ready(unsupported())
    }
    fn read_credentials(&self, _url: &str) -> Task<Result<Option<(String, Vec<u8>)>>> {
        Task::ready(unsupported())
    }
    fn delete_credentials(&self, _url: &str) -> Task<Result<()>> {
        Task::ready(unsupported())
    }
    fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout> {
        Box::new(Layout)
    }
    fn keyboard_mapper(&self) -> Rc<dyn PlatformKeyboardMapper> {
        Rc::new(DummyKeyboardMapper)
    }
    fn on_keyboard_layout_change(&self, _callback: Box<dyn FnMut()>) {}
}
