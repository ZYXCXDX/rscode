//! The trial app: it proves drawing, system fonts, surface rebuild and touch on a real phone.

use android_activity::AndroidApp;
use gpui::{
    App, Application, Context, MouseButton, Render, Window, WindowOptions, div, prelude::*, px, rgb,
};

use crate::platform::AndroidPlatform;

struct Trial {
    taps: usize,
}

impl Render for Trial {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .bg(rgb(0x1f1f1f))
            .text_color(rgb(0xcccccc))
            .font_family("Roboto")
            .child(div().text_size(px(28.)).child("RSCode di Android"))
            .child(
                div()
                    .font_family("Droid Sans Mono")
                    .text_size(px(14.))
                    .child("fn main() { println!(\"halo\"); }"),
            )
            .child(
                div()
                    .px_6()
                    .py_3()
                    .rounded_md()
                    .bg(rgb(0x0078d4))
                    .text_color(rgb(0xffffff))
                    .child(format!("Ketuk: {}", self.taps))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.taps += 1;
                            cx.notify();
                        }),
                    ),
            )
    }
}

// SAFETY: `android-activity` looks up this exact symbol, and this crate is its only definition.
#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("RSCode"),
    );
    std::panic::set_hook(Box::new(|info| log::error!("{info}")));
    let platform = match AndroidPlatform::new(app) {
        Ok(platform) => platform,
        Err(error) => {
            log::error!("cannot start: {error:#}");
            return;
        }
    };
    Application::with_platform(platform).run(|cx: &mut App| {
        let opened = cx.open_window_sync(WindowOptions::default(), |_, cx| {
            cx.new(|_| Trial { taps: 0 })
        });
        if let Err(error) = opened {
            log::error!("cannot open the window: {error:#}");
        }
    });
}
