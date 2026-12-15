//! Future Cop: L.A.P.D. recompiled: compiles the player's FCopLAPD.exe and runs it.
//!
//!     fcop [path to FCopLAPD.exe]
//!     fcop export      the texture pages cut into their pictures (`export`)
//!     fcop import      changed pictures back into pages: replacement textures
//!     fcop export-sounds   the missions' sounds as WAV files (`sounds`)
//!
//! Without a path: the game files in `game_files` next to fcop.exe (see `setup`).
//!
//! A release build is a Windows program without a console window: its messages go to the
//! console it was started from, else to fcop.log next to fcop.exe.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(unix)]
use fcop::setup;
#[cfg(unix)]
use fcop::splash;
use fcop::start::{run, tool};
#[cfg(windows)]
use std::path::Path;

/// Without a console window of our own: messages to the console we were started from (or
/// wherever they were redirected), else to fcop.log next to fcop.exe.
#[cfg(windows)]
fn output() {
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::System::Console::*;
    unsafe {
        if !GetStdHandle(STD_ERROR_HANDLE).is_null() {
            return;
        }
        let out = if AttachConsole(ATTACH_PARENT_PROCESS) != 0 {
            std::fs::OpenOptions::new().write(true).open("CONOUT$").ok()
        } else {
            let log = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("fcop.log")));
            log.and_then(|p| std::fs::File::create(p).ok())
        };
        if let Some(f) = out {
            let h = f.into_raw_handle();
            SetStdHandle(STD_OUTPUT_HANDLE, h as _);
            SetStdHandle(STD_ERROR_HANDLE, h as _);
        }
    }
}

/// A macOS app started from Finder has no terminal: messages go to fcop.log in its folder.
#[cfg(unix)]
fn output() {
    use std::os::fd::AsRawFd;
    let Some(dir) = setup::app_folder() else { return };
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(f) = std::fs::File::create(dir.join("fcop.log")) {
        unsafe {
            libc::dup2(f.as_raw_fd(), 1);
            libc::dup2(f.as_raw_fd(), 2);
        }
    }
}

#[cfg(windows)]
fn launcher_env_missing(
    settings: &fcop::launcher::Settings,
    is_set: impl Fn(&str) -> bool,
) -> Vec<(&'static str, &'static str)> {
    settings.game_env().into_iter().filter(|(name, _)| !is_set(name)).collect()
}

#[cfg(windows)]
fn load_launcher_settings() {
    let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) else { return };
    if !dir.join(fcop::launcher::SETTINGS_FILE).is_file() { return; }
    let settings = fcop::launcher::Settings::load(&dir);
    if settings.pad_log && std::env::var_os("FCOP_PAD_LOG").is_none() {
        // Launcher settings are applied before any threads start.
        unsafe { std::env::set_var("FCOP_PAD_LOG", "1"); }
    }
    for (name, value) in launcher_env_missing(&settings, |name| std::env::var_os(name).is_some()) {
        // This occurs before threads are started.
        unsafe { std::env::set_var(name, value); }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn direct_launch_uses_saved_interface_settings_unless_overridden() {
        for enabled in [false, true] {
            let original = fcop::launcher::Settings {
                modern_ui: enabled,
                alternative_menu: enabled,
                ..Default::default()
            };
            let settings = fcop::launcher::Settings::parse(&original.to_text());
            let value = if enabled { "1" } else { "0" };
            let vars = launcher_env_missing(&settings, |_| false);
            assert!(vars.contains(&("FCOP_MODERN_UI", value)));
            assert!(vars.contains(&("FCOP_ALT_MENU", value)));
            let overridden = launcher_env_missing(&settings, |name| name == "FCOP_ALT_MENU");
            assert!(!overridden.iter().any(|(name, _)| *name == "FCOP_ALT_MENU"));
            assert!(overridden.contains(&("FCOP_MODERN_UI", value)));
        }
    }
}

fn main() {
    #[cfg(all(unix, not(target_os = "android")))]
    if std::env::args().nth(1).as_deref() == Some("--splash") {
        return splash::child();
    }
    output();
    if let Some(cmd @ ("export" | "import" | "export-sounds")) = std::env::args().nth(1).as_deref() {
        std::process::exit(tool(cmd));
    }
    #[cfg(windows)]
    if !matches!(std::env::args().nth(1).as_deref(), Some("--prepare" | "--validate-cache")) {
        load_launcher_settings();
    }
    // guest calls nest on the host stack like the original's: run on a thread with a large one
    // (macOS: windows only on the main thread, its stack made as large by build.rs)
    #[cfg(target_os = "macos")]
    let code = run(std::env::args().skip(1).collect());
    #[cfg(not(target_os = "macos"))]
    let code = std::thread::Builder::new().stack_size(256 << 20).spawn(|| run(std::env::args().skip(1).collect())).unwrap().join().unwrap();
    fcop::platform::kernel32::terminate(code);
}
