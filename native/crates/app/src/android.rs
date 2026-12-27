//! The Android entry. The APK carries the VS Code files the workbench reads as `vscode.tar`; this unpacks
//! them into the app's data folder, sets the environment the desktop code expects and runs it. There is no
//! console on a phone, so stderr goes to a file, and a start that failed shows that file on the next one.

use std::ffi::CString;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::Context as _;
use gpui::{Context, IntoElement, ParentElement, Render, Styled, Window, WindowOptions, div, prelude::*, px, rgb};
use gpui_platform::gpui_platform_android::{self, AndroidApp};

/// Set by the APK's build, so that a new APK unpacks its files again.
const BUILD: &str = match option_env!("RSCODE_ANDROID_BUILD") {
    Some(build) => build,
    None => "dev",
};

// SAFETY: `android-activity` looks up this exact symbol, and this is its only definition in the library.
#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    let Some(data) = app.internal_data_path() else { std::process::exit(1) };
    gpui_platform_android::init(app.clone());
    let log = data.join("rscode.log");
    // Present while a start is under way; still there at the next one when that start failed.
    let starting = data.join("starting");
    if starting.exists() {
        let _ = std::fs::remove_file(&starting);
        show_report(std::fs::read_to_string(&log).unwrap_or_default());
        std::process::exit(0);
    }
    if let Ok(file) = std::fs::File::create(&log) {
        // SAFETY: both descriptors are open, and stderr keeps its own duplicate of the file.
        unsafe { libc::dup2(file.as_raw_fd(), 2) };
    }
    let _ = std::fs::write(&starting, "");
    let marker = starting.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(10));
        let _ = std::fs::remove_file(marker);
    });
    let result = std::panic::catch_unwind(|| start(&app, &data));
    let failed = match result {
        Ok(Ok(())) => false,
        Ok(Err(error)) => {
            eprintln!("startup failed: {error:#}");
            true
        }
        Err(_) => true,
    };
    if failed {
        let _ = std::fs::write(&starting, "");
    } else {
        let _ = std::fs::remove_file(&starting);
    }
    // The workbench keeps process-wide state, so a new activity needs a new process.
    std::process::exit(0);
}

fn start(app: &AndroidApp, data: &Path) -> anyhow::Result<()> {
    eprintln!("RSCode Android build {BUILD}");
    let vscode = unpack(app, data).context("unpacking the VS Code files")?;
    let home = data.join("home");
    let temp = data.join("tmp");
    let project = home.join("project");
    std::fs::create_dir_all(&temp)?;
    if !project.exists() {
        std::fs::create_dir_all(&project)?;
        std::fs::write(project.join("halo.rs"), "fn main() {\n    println!(\"halo dari Android\");\n}\n")?;
        std::fs::write(project.join("README.md"), "# RSCode di Android\n\nBerkas contoh.\n")?;
    }
    // SAFETY: nothing of the app runs yet, and the activity's Java threads do not read these variables.
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::set_var("TMPDIR", &temp);
        std::env::set_var("VSCODE_SRC", &vscode);
        std::env::set_var("VSCODE_CWD", &project);
        std::env::set_var("RUST_BACKTRACE", "1");
    }
    let path = |path: std::path::PathBuf| path.to_string_lossy().into_owned();
    crate::run(vec![
        "rscode".into(),
        "--force-disable-user-env".into(),
        "--disable-workspace-trust".into(),
        "--user-data-dir".into(),
        path(data.join("user-data")),
        "--extensions-dir".into(),
        path(data.join("extensions")),
        path(project.clone()),
        path(project.join("halo.rs")),
    ])
}

/// The asset unpacked by the system's `tar`, once per build.
fn unpack(app: &AndroidApp, data: &Path) -> anyhow::Result<std::path::PathBuf> {
    let folder = data.join("vscode");
    let stamp = data.join("vscode.build");
    if std::fs::read_to_string(&stamp).is_ok_and(|build| build == BUILD) {
        return Ok(folder);
    }
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let name = CString::new("vscode.tar")?;
    let mut asset = app.asset_manager().open(&name).context("the APK has no vscode.tar")?;
    let mut tar = Command::new("/system/bin/tar").arg("-xf").arg("-").arg("-C").arg(&folder).stdin(Stdio::piped()).spawn()?;
    let mut input = tar.stdin.take().context("tar has no input")?;
    std::io::copy(&mut asset, &mut input)?;
    drop(input);
    let status = tar.wait()?;
    anyhow::ensure!(status.success(), "tar: {status}");
    std::fs::write(stamp, BUILD)?;
    Ok(folder)
}

struct Report(String);

impl Render for Report {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let lines: Vec<&str> = self.0.lines().collect();
        let first_error = lines.iter().position(|line| line.contains("panicked") || line.contains("failed")).unwrap_or(lines.len().saturating_sub(40));
        div()
            .size_full()
            .flex()
            .flex_col()
            .p_3()
            .pt_8()
            .bg(rgb(0x1f1f1f))
            .text_color(rgb(0xdddddd))
            .text_size(px(11.))
            .child("RSCode gagal dibuka. Screenshot layar ini, lalu buka aplikasi lagi untuk mencoba ulang.")
            .children(lines.first().map(|line| div().child(line.to_string())))
            .children(lines.iter().skip(first_error.max(1)).take(40).map(|line| div().child(line.to_string())))
    }
}

fn show_report(log: String) {
    gpui_platform::application().run(move |cx: &mut gpui::App| {
        let opened = cx.open_window_sync(WindowOptions::default(), |_, cx| cx.new(|_| Report(log)));
        if let Err(error) = opened {
            eprintln!("cannot show the report: {error:#}");
        }
    });
}
