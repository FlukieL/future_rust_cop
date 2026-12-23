//! Starting the game: find the game files, compile the EXE (or load the compiled code) and
//! run it. `main.rs` and the Android library (`android.rs`) both start here.

use crate::discover::{Code, Program};
use crate::image::{Image, load_functions};
use crate::jit::{compile_cached, load_cached_only};
use crate::setup;
use crate::smc::Smc;
use crate::splash;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// `fcop [path to FCopLAPD.exe]` and `--prepare` / `--cache-only` / `--validate-cache`, with
/// the arguments after the program's name.
pub fn run(args: Vec<String>) -> u32 {
    // first, before other allocations take its place
    crate::platform::reserve_memory();
    splash::show();
    splash::status("Looking for the game...");
    let mut args = args.into_iter();
    let first = args.next();
    let prepare = first.as_deref() == Some("--prepare");
    let validate = first.as_deref() == Some("--validate-cache");
    let explicit_cache = first.as_deref() == Some("--cache-only");
    let path = if prepare || validate || explicit_cache { args.next() } else { first };
    let cache_only = validate || explicit_cache;
    if args.next().is_some() || ((prepare || validate || explicit_cache) && path.is_none()) {
        splash::fail("Usage: fcop [path to FCopLAPD.exe]\n       fcop --cache-only|--prepare|--validate-cache <path to installed FCopLAPD.exe>");
        return 2;
    }
    let found = match path {
        Some(p) => setup::check(Path::new(&p)).map(|_| PathBuf::from(p)),
        None => setup::game_exe(&setup::root()),
    };
    let exe = match found {
        Ok(e) => e,
        // Android: the player can choose a CD image in the system's file picker
        #[cfg(target_os = "android")]
        Err(text) => match splash::choose_image(&text, |file| setup::from_picked(file, "The chosen file", &setup::root())) {
            Some(e) => e,
            None => return 2,
        },
        #[cfg(not(target_os = "android"))]
        Err(text) => {
            splash::fail(&text);
            return 2;
        }
    };
    // (loading it picks the version: `ver`)
    let img = Image::load(&exe).unwrap_or_else(|e| panic!("{}: {e}", exe.display()));
    let ranges = load_functions();
    if !prepare && !validate {
        crate::platform::dinput::start();
    }
    splash::status(if cache_only { "Loading compiled game..." } else { "Compiling the game..." });
    crate::jit::on_progress(compile_progress);
    let t = Instant::now();
    splash::progress("Decoding the game's functions...", 0.0);
    let mut code = Code::new(&img);
    let prog = Program::build(&mut code, &ranges);
    let smc = Smc::find(&prog, &mut code);
    let found = t.elapsed().as_millis();
    // the machine code is kept beside the EXE, for this program and this EXE
    let cache = exe.with_file_name(setup::COMPILED);
    let key = cache_key(&img);
    let hooks: Vec<_> = crate::platform::HOOKS.iter().map(|&(a, h)| (a.at(), h)).collect();
    let compiled = if cache_only {
        match key.and_then(|key| load_cached_only(&prog, &smc, &mut code, &hooks, (cache.as_path(), key))) {
            Some(compiled) => compiled,
            None => {
                splash::fail("No compatible compiled game cache was found. Prepare it with --prepare or the launcher.");
                return 2;
            }
        }
    } else {
        compile_cached(&prog, &smc, &mut code, &hooks, key.map(|k| (cache.as_path(), k)))
    };
    if prepare || validate {
        drop(compiled);
        splash::close();
        return 0;
    }
    let st = &compiled.stats;
    if st.cached {
        eprintln!("compiled code of {} functions loaded in {} ms", st.functions, t.elapsed().as_millis());
    } else {
        eprintln!(
            "compiled {} functions in {} ms (finding them {found}, lifting {}, compiling {})",
            st.functions,
            t.elapsed().as_millis(),
            st.lift_ms,
            st.compile_ms
        );
    }
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
    splash::progress("Starting the game...", 1.0);
    let code = crate::platform::run_game(&img, dir);
    drop(compiled);
    code
}

/// The start window's bar over compiling: decoding the functions takes about the first 15 %,
/// lifting the next 25 %, compiling on every core most of the rest (as measured on first
/// starts; linking the cached code is quick).
/// Only compiling counts the functions: lifting goes through the same ones before, and a count
/// in both looked as if it started again.
fn compile_progress(step: crate::jit::Step, done: usize, total: usize) {
    use crate::jit::Step;
    let part = done as f32 / total.max(1) as f32;
    let (text, fill) = match step {
        Step::Lift => ("Translating the game's code...".to_string(), 0.15 + 0.25 * part),
        Step::Compile => (format!("Compiling the game's code... {done} of {total} functions"), 0.40 + 0.57 * part),
        Step::Link => ("Linking the compiled code...".to_string(), 0.97),
    };
    splash::progress(&text, fill);
}

/// `fcop export` and `fcop import`: in `game_files/Textures`; `fcop export-sounds`: in
/// `game_files/Sounds`.
pub fn tool(cmd: &str) -> i32 {
    let root = setup::root();
    let exe = match setup::game_exe(&root) {
        Ok(e) => e,
        Err(text) => {
            eprintln!("{text}");
            return 2;
        }
    };
    let game = exe.parent().unwrap_or(Path::new("."));
    let missions = std::fs::read_dir(game)
        .ok()
        .and_then(|d| d.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("missions"))))
        .unwrap_or_else(|| game.join("missions"));
    let out = root.join(if cmd == "export-sounds" { "Sounds" } else { "Textures" });
    let done = match cmd {
        "import" => crate::export::import(&missions, &out),
        "export-sounds" => crate::sounds::export(&missions, &out),
        _ => crate::export::export(&missions, &out),
    };
    match done {
        Ok(()) => {
            eprintln!("written to {}", out.display());
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// What the compiled code depends on: this program (any change to the recompiler) and the
/// game's EXE. None when our own file cannot be read.
fn cache_key(img: &Image) -> Option<[u8; 32]> {
    use sha2::{Digest, Sha256};
    let own = std::fs::read(own_file()?).ok()?;
    let mut h = Sha256::new();
    h.update(&own);
    h.update(&img.data);
    // the guest memory's base, a constant in the code when fixed
    h.update(crate::lift::FIXED_BASE.load(std::sync::atomic::Ordering::Relaxed).to_le_bytes());
    Some(h.finalize().into())
}

/// Our own program file: fcop.exe, or on Android the library the app loaded (the process is
/// Android's app_process).
fn own_file() -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    unsafe {
        let mut info: libc::Dl_info = std::mem::zeroed();
        if libc::dladdr(own_file as *const libc::c_void, &mut info) == 0 || info.dli_fname.is_null() {
            return None;
        }
        let name = std::ffi::CStr::from_ptr(info.dli_fname).to_str().ok()?;
        return Some(PathBuf::from(name));
    }
    #[cfg(not(target_os = "android"))]
    std::env::current_exe().ok()
}
