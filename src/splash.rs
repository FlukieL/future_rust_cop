//! The window shown at start: what happens until the game's own window opens (looking for the
//! game, copying it from a CD image, compiling), or why the game cannot start; the text goes to
//! stderr too. Windows: a plain Win32 window on its own thread, so it keeps answering while we
//! work. Linux: winit allows one event loop a process, and the game's window needs it, so the
//! window is a second fcop process (`fcop --splash`) that reads the texts from its stdin.
//! None with FCOP_BATCH set (tests).

#[cfg(windows)]
mod win {
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
    use std::sync::Mutex;
    use std::thread::JoinHandle;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    static WINDOW: AtomicIsize = AtomicIsize::new(0);
    static TEXT: AtomicIsize = AtomicIsize::new(0);
    static BUTTON: AtomicIsize = AtomicIsize::new(0);
    static BAR: AtomicIsize = AtomicIsize::new(0);
    /// the bar's fill in 1/1000, u32::MAX: no bar
    static FILL: AtomicU32 = AtomicU32::new(u32::MAX);
    /// we close it (the game starts, or the player read an error): not the player quitting
    static OURS: AtomicBool = AtomicBool::new(false);
    static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

    const CLOSE_ID: usize = 1;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    pub fn show() {
        let mut t = THREAD.lock().unwrap();
        if t.is_some() || std::env::var_os("FCOP_BATCH").is_some() {
            return;
        }
        let (ready, wait) = std::sync::mpsc::channel();
        *t = Some(std::thread::spawn(move || unsafe { run(ready) }));
        let _ = wait.recv();
    }

    pub fn status(text: &str) {
        let h = TEXT.load(Ordering::Acquire);
        if h != 0 {
            let w = wide(text);
            unsafe { SetWindowTextW(h as HWND, w.as_ptr()) };
        }
    }

    /// The bar: `fill` 0.0 to 1.0, None hides it.
    pub fn bar(fill: Option<f32>) {
        let v = fill.map_or(u32::MAX, |f| (f.clamp(0.0, 1.0) * 1000.0) as u32);
        if FILL.swap(v, Ordering::AcqRel) == v {
            return;
        }
        let h = BAR.load(Ordering::Acquire) as HWND;
        if !h.is_null() {
            unsafe {
                ShowWindow(h, if fill.is_some() { SW_SHOWNA } else { SW_HIDE });
                InvalidateRect(h, std::ptr::null(), 0);
            }
        }
    }

    pub fn close() {
        OURS.store(true, Ordering::Release);
        let h = WINDOW.load(Ordering::Acquire);
        if h != 0 {
            unsafe { PostMessageW(h as HWND, WM_CLOSE, 0, 0) };
        }
    }

    /// Show an error with a Close button and wait until the player closes it; false without a
    /// window.
    pub fn fail(text: &str) -> bool {
        show();
        if WINDOW.load(Ordering::Acquire) == 0 {
            return false;
        }
        OURS.store(true, Ordering::Release);
        bar(None);
        status(text);
        unsafe { ShowWindow(BUTTON.load(Ordering::Acquire) as HWND, SW_SHOW) };
        if let Some(t) = THREAD.lock().unwrap().take() {
            let _ = t.join();
        }
        true
    }

    unsafe fn run(ready: std::sync::mpsc::Sender<()>) {
        unsafe {
            // as winit does: the game's window must see the display's real pixels
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let px = |v: i32| v * GetDpiForSystem() as i32 / 96;
            let inst = GetModuleHandleW(std::ptr::null());
            let class = wide("FcopSplash");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc_),
                hInstance: inst,
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                // the program's icon, resource 1 (assets/fcop.rc)
                hIcon: LoadIconW(inst, 1 as _),
                hbrBackground: (COLOR_BTNFACE + 1) as usize as HBRUSH,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
            let bar_class = wide("FcopSplashBar");
            let wc = WNDCLASSW { lpfnWndProc: Some(bar_proc), lpszClassName: bar_class.as_ptr(), hbrBackground: std::ptr::null_mut(), ..wc };
            RegisterClassW(&wc);
            let (w, h) = (px(560), px(340));
            let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let title = wide("Future Cop: L.A.P.D.");
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
                (sw - w) / 2,
                (sh - h) / 2,
                w,
                h,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                inst,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                let _ = ready.send(());
                return;
            }
            let font = |size: i32, weight: i32| {
                let face = wide("Segoe UI");
                CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr())
            };
            let (big, normal) = (font(22, 600), font(15, 400));
            let child = |class: &str, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32, id: usize, f: HFONT| {
                let (c, t) = (wide(class), wide(text));
                let c = CreateWindowExW(
                    0,
                    c.as_ptr(),
                    t.as_ptr(),
                    WS_CHILD | style,
                    px(x),
                    px(y),
                    px(w),
                    px(h),
                    hwnd,
                    id as HMENU,
                    inst,
                    std::ptr::null(),
                );
                SendMessageW(c, WM_SETFONT, f as WPARAM, 1);
                c
            };
            // SS_NOPREFIX: an & in a path is not an underline; SS_EDITCONTROL: long paths wrap
            child("STATIC", "Future Cop: L.A.P.D.", WS_VISIBLE | 0x80, 20, 16, 510, 32, 0, big);
            let text = child("STATIC", "Starting...", WS_VISIBLE | 0x80 | 0x2000, 20, 58, 510, 140, 0, normal);
            let fill = FILL.load(Ordering::Acquire) != u32::MAX;
            let bar = child("FcopSplashBar", "", if fill { WS_VISIBLE } else { 0 }, 20, 210, 510, 20, 0, normal);
            BAR.store(bar as isize, Ordering::Release);
            let button = child("BUTTON", "Close", BS_DEFPUSHBUTTON as u32 | WS_TABSTOP, 430, 255, 100, 28, CLOSE_ID, normal);
            TEXT.store(text as isize, Ordering::Release);
            BUTTON.store(button as isize, Ordering::Release);
            WINDOW.store(hwnd as isize, Ordering::Release);
            SetForegroundWindow(hwnd);
            let _ = ready.send(());
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            WINDOW.store(0, Ordering::Release);
            TEXT.store(0, Ordering::Release);
            BAR.store(0, Ordering::Release);
            DeleteObject(big as HGDIOBJ);
            DeleteObject(normal as HGDIOBJ);
        }
    }

    /// The bar: a frame, filled from the left in the selection colour.
    unsafe extern "system" fn bar_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            if msg != WM_PAINT {
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut r);
            FillRect(dc, &r, GetSysColorBrush(COLOR_BTNSHADOW));
            let inner = RECT { left: r.left + 1, top: r.top + 1, right: r.right - 1, bottom: r.bottom - 1 };
            FillRect(dc, &inner, GetSysColorBrush(COLOR_WINDOW));
            let fill = FILL.load(Ordering::Acquire).min(1000) as i32;
            let done = RECT { right: inner.left + (inner.right - inner.left) * fill / 1000, ..inner };
            FillRect(dc, &done, GetSysColorBrush(COLOR_HIGHLIGHT));
            EndPaint(hwnd, &ps);
            0
        }
    }

    unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                WM_COMMAND if wp & 0xffff == CLOSE_ID => {
                    DestroyWindow(hwnd);
                    0
                }
                WM_CLOSE => {
                    DestroyWindow(hwnd);
                    0
                }
                WM_DESTROY => {
                    if !OURS.load(Ordering::Acquire) {
                        // the player closed it while we were starting
                        std::process::exit(0);
                    }
                    PostQuitMessage(0);
                    0
                }
                _ => DefWindowProcW(hwnd, msg, wp, lp),
            }
        }
    }
}

/// Linux and macOS: a second process (`fcop --splash`), as winit allows one event loop a
/// process. Android: only the error, in the app's own process (the game never opens its window
/// then).
#[cfg(unix)]
mod unix {
    use crate::platform::dialog::draw::{glyph, text_width};
    use crate::platform::gl::Gl;
    #[cfg(not(target_os = "android"))]
    use std::io::Write;
    #[cfg(not(target_os = "android"))]
    use std::process::{ChildStdin, Command, Stdio};
    #[cfg(not(target_os = "android"))]
    use std::sync::Mutex;
    #[cfg(not(target_os = "android"))]
    use std::sync::atomic::{AtomicBool, Ordering};
    #[cfg(not(target_os = "android"))]
    use std::thread::JoinHandle;
    use winit::application::ApplicationHandler;
    use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
    use winit::event_loop::ActiveEventLoop;
    #[cfg(not(target_os = "android"))]
    use winit::event_loop::EventLoop;
    use winit::window::{Window, WindowId};

    #[cfg(not(target_os = "android"))]
    /// we close it (the game starts, or the player read an error): not the player quitting
    static OURS: AtomicBool = AtomicBool::new(false);
    #[cfg(not(target_os = "android"))]
    static PIPE: Mutex<Option<ChildStdin>> = Mutex::new(None);
    #[cfg(not(target_os = "android"))]
    static WAITER: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

    #[cfg(not(target_os = "android"))]
    pub fn show() {
        let mut w = WAITER.lock().unwrap();
        if w.is_some() || std::env::var_os("FCOP_BATCH").is_some() {
            return;
        }
        // (macOS always has its window system, without these)
        if cfg!(not(target_os = "macos")) && std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_none() {
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        let Ok(mut child) = Command::new(exe).arg("--splash").stdin(Stdio::piped()).stdout(Stdio::null()).spawn() else { return };
        *PIPE.lock().unwrap() = child.stdin.take();
        *w = Some(std::thread::spawn(move || {
            let _ = child.wait();
            if !OURS.load(Ordering::Acquire) {
                // the player closed it while we were starting
                std::process::exit(0);
            }
        }));
    }

    #[cfg(not(target_os = "android"))]
    /// One line to the window: its kind (s status, f failure), then the text with its line
    /// breaks as U+001F.
    fn send(kind: char, text: &str) {
        if let Some(p) = PIPE.lock().unwrap().as_mut() {
            let _ = writeln!(p, "{kind}{}", text.replace('\n', "\u{1f}"));
        }
    }

    #[cfg(not(target_os = "android"))]
    pub fn status(text: &str) {
        send('s', text);
    }

    #[cfg(not(target_os = "android"))]
    pub fn close() {
        OURS.store(true, Ordering::Release);
        // the end of its input closes it
        PIPE.lock().unwrap().take();
    }

    #[cfg(not(target_os = "android"))]
    /// Show an error with Open Folder and Close buttons and wait until the player closes it.
    pub fn fail(text: &str) {
        show();
        OURS.store(true, Ordering::Release);
        send('f', text);
        PIPE.lock().unwrap().take();
        if let Some(w) = WAITER.lock().unwrap().take() {
            let _ = w.join();
        }
    }

    /// The picture is drawn at half the window's size and shown twice as large (the dialogs'
    /// 8x8 font).
    const W: i32 = 280;
    const H: i32 = 184;
    const BACK: u32 = 0x0a_1440;
    const TITLE: u32 = 0x7f_d0ff;
    const TEXT: u32 = 0xe8_f0ff;
    const EDGE: u32 = 0x3c_64d2;
    const FACE: u32 = 0x0c_1e5a;
    /// a button under the mouse
    const HOT: u32 = 0x1e_3c96;
    const CLOSE: &str = "Close";
    #[cfg(not(target_os = "android"))]
    const OPEN: &str = "Open Folder";
    #[cfg(target_os = "android")]
    const CHOOSE: &str = "Choose CD Image...";

    /// The error's buttons at the bottom right, each as wide as its label and some room: Close
    /// and `extra` left of it (Open Folder; Android: Choose CD Image, no file manager to open).
    fn buttons(extra: Option<&'static str>) -> Vec<([i32; 4], &'static str)> {
        let (y0, y1, gap) = (H - 32, H - 10, 8);
        let close = (text_width(CLOSE) + 28).max(64);
        let x1 = W - 10;
        let mut b = vec![([x1 - close, y0, x1, y1], CLOSE)];
        if let Some(label) = extra {
            let w = text_width(label) + 28;
            b.insert(0, ([x1 - close - gap - w, y0, x1 - close - gap, y1], label));
        }
        b
    }

    fn inside([x0, y0, x1, y1]: [i32; 4], (x, y): (i32, i32)) -> bool {
        (x0..x1).contains(&x) && (y0..y1).contains(&y)
    }

    /// (Android: none, its window only shows the error it was made with)
    #[cfg_attr(target_os = "android", allow(dead_code))]
    enum Msg {
        Status(String),
        Fail(String),
        End,
    }

    struct App {
        text: String,
        failed: bool,
        /// the button beside Close
        extra: Option<&'static str>,
        cursor: (f64, f64),
        window: Option<(Window, Gl)>,
    }

    #[cfg(not(target_os = "android"))]
    /// `fcop --splash`: the window, until its input ends or the player closes it.
    pub fn child() {
        #[allow(unused_mut)]
        let mut b = EventLoop::<Msg>::with_user_event();
        // (macOS: no second icon in the Dock beside the game's)
        #[cfg(target_os = "macos")]
        winit::platform::macos::EventLoopBuilderExtMacOS::with_activation_policy(&mut b, winit::platform::macos::ActivationPolicy::Accessory);
        let Ok(el) = b.build() else { return };
        let proxy = el.create_proxy();
        std::thread::spawn(move || {
            for line in std::io::stdin().lines() {
                let Ok(line) = line else { break };
                let text = line.get(1..).unwrap_or("").replace('\u{1f}', "\n");
                let _ = proxy.send_event(if line.starts_with('f') { Msg::Fail(text) } else { Msg::Status(text) });
            }
            let _ = proxy.send_event(Msg::End);
        });
        let mut app = App { text: "Starting...".into(), failed: false, extra: Some(OPEN), cursor: (0.0, 0.0), window: None };
        let _ = el.run_app(&mut app);
    }

    #[cfg(not(target_os = "android"))]
    /// The game files' folder in Finder (Linux: the file manager). This process is the same
    /// program in the same folder, so `setup::root` is the folder the error names.
    fn open_folder() {
        let dir = crate::setup::root();
        let _ = std::fs::create_dir_all(&dir);
        let tool = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        let _ = Command::new(tool).arg(&dir).spawn();
    }

    /// Lines of at most `width` pixels, broken at spaces (and inside words longer than that).
    fn wrap(text: &str, width: i32) -> Vec<String> {
        let mut lines = Vec::new();
        for para in text.split('\n') {
            let mut line = String::new();
            for word in para.split(' ') {
                let joined = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
                if text_width(&joined) <= width {
                    line = joined;
                    continue;
                }
                if !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                for ch in word.chars() {
                    line.push(ch);
                    if text_width(&line) > width {
                        line.pop();
                        lines.push(std::mem::replace(&mut line, ch.to_string()));
                    }
                }
            }
            lines.push(line);
        }
        lines
    }

    fn text(px: &mut [u32], x: i32, y: i32, s: &str, c: u32) {
        let mut x = x;
        for ch in s.chars() {
            let Some((g, l, w)) = glyph(ch) else {
                x += 3;
                continue;
            };
            for (row, bits) in g.iter().enumerate() {
                for col in l..l + w {
                    let (px_x, px_y) = (x + col - l, y + row as i32);
                    if bits >> col & 1 != 0 && (0..W).contains(&px_x) && (0..H).contains(&px_y) {
                        px[(px_y * W + px_x) as usize] = c;
                    }
                }
            }
            x += w + 1;
        }
    }

    impl App {
        fn draw(&mut self) {
            let mouse = self.at();
            let Some((win, gl)) = &mut self.window else { return };
            let mut px = vec![BACK; (W * H) as usize];
            text(&mut px, 10, 10, "Future Cop: L.A.P.D.", TITLE);
            let bottom = if self.failed { buttons(self.extra)[0].0[1] - 6 } else { H - 10 };
            for (i, line) in wrap(&self.text, W - 20).iter().enumerate() {
                let y = 30 + 11 * i as i32;
                if y + 8 > bottom {
                    break;
                }
                text(&mut px, 10, y, line, TEXT);
            }
            if self.failed {
                for (rect, label) in buttons(self.extra) {
                    let [x0, y0, x1, y1] = rect;
                    let face = if inside(rect, mouse) { HOT } else { FACE };
                    for y in y0..y1 {
                        for x in x0..x1 {
                            let edge = x == x0 || x == x1 - 1 || y == y0 || y == y1 - 1;
                            px[(y * W + x) as usize] = if edge { EDGE } else { face };
                        }
                    }
                    text(&mut px, (x0 + x1 - text_width(label)) / 2, (y0 + y1 - 8) / 2 + 1, label, TEXT);
                }
            }
            let size = win.inner_size();
            gl.frame(&px, W as u32, H as u32);
            gl.draw(size.width, size.height, false, false);
        }

        /// The button under the cursor (a click or tap there).
        fn click(&self) -> Option<&'static str> {
            let mouse = self.at();
            buttons(self.extra).into_iter().find(|&(r, _)| inside(r, mouse)).map(|(_, label)| label)
        }

        /// The window, when there is none (Android: at every resume).
        fn open(&mut self, el: &ActiveEventLoop) {
            if self.window.is_some() {
                return;
            }
            let attrs = crate::icon::with_icon(Window::default_attributes())
                .with_title("Future Cop: L.A.P.D.")
                .with_inner_size(winit::dpi::LogicalSize::new(2 * W, 2 * H))
                .with_resizable(false);
            self.window = Some(Gl::new(el, attrs, true));
        }

        fn redraw(&self) {
            if let Some((win, _)) = &self.window {
                win.request_redraw();
            }
        }

        /// A window event; the button clicked, CLOSE also for the window closed or Back.
        fn act(&mut self, e: WindowEvent) -> Option<&'static str> {
            match e {
                WindowEvent::CloseRequested => return Some(CLOSE),
                WindowEvent::Resized(s) => {
                    if let Some((_, gl)) = &self.window {
                        gl.resize(s.width, s.height);
                    }
                    self.draw();
                }
                WindowEvent::RedrawRequested => self.draw(),
                WindowEvent::CursorMoved { position, .. } => {
                    self.cursor = (position.x, position.y);
                    // (the button under the mouse lights up)
                    if self.failed {
                        self.redraw();
                    }
                }
                WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } if self.failed => return self.click(),
                // (Android: a finger lifted is the click)
                WindowEvent::Touch(t) if self.failed => {
                    self.cursor = (t.location.x, t.location.y);
                    if t.phase == TouchPhase::Ended {
                        return self.click();
                    }
                }
                // (Android's Back)
                WindowEvent::KeyboardInput { event, .. }
                    if self.failed
                        && event.state == ElementState::Released
                        && matches!(event.logical_key, winit::keyboard::Key::Named(winit::keyboard::NamedKey::BrowserBack | winit::keyboard::NamedKey::Escape)) =>
                {
                    return Some(CLOSE);
                }
                _ => {}
            }
            None
        }

        /// The cursor in picture pixels.
        fn at(&self) -> (i32, i32) {
            let Some((win, _)) = &self.window else { return (-1, -1) };
            let size = win.inner_size();
            let (ox, oy, s) = crate::platform::window::fit(W as u32, H as u32, size.width.max(1), size.height.max(1));
            (((self.cursor.0 - ox) / s) as i32, ((self.cursor.1 - oy) / s) as i32)
        }
    }

    #[cfg(not(target_os = "android"))]
    impl ApplicationHandler<Msg> for App {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            self.open(el);
        }

        fn user_event(&mut self, el: &ActiveEventLoop, m: Msg) {
            match m {
                Msg::Status(t) => self.text = t,
                Msg::Fail(t) => {
                    self.text = t;
                    self.failed = true;
                }
                // with an error it stays until the player closes it
                Msg::End if self.failed => return,
                Msg::End => return el.exit(),
            }
            self.redraw();
        }

        fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
            match self.act(e) {
                Some(CLOSE) => el.exit(),
                Some(_) => open_folder(),
                None => {}
            }
        }
    }

    /// Android: the error screen on the game's event loop (`window::pump_with`), until Close or
    /// Back; with `choose` also the system's file picker for a CD image, taken in a thread
    /// (`work`, its progress by `status`) while the screen shows it. Returns what `work` gave.
    #[cfg(target_os = "android")]
    pub fn screen<T: Send + 'static>(text: &str, choose: bool, work: fn(std::fs::File) -> Result<T, String>) -> Option<T> {
        struct Screen {
            app: App,
            resumed: bool,
            clicked: Option<&'static str>,
        }
        impl ApplicationHandler for Screen {
            fn resumed(&mut self, el: &ActiveEventLoop) {
                self.resumed = true;
                self.app.open(el);
                // (back from the picker: no event asks for a picture)
                self.app.draw();
            }
            fn suspended(&mut self, _: &ActiveEventLoop) {
                self.resumed = false;
                self.app.window = None;
            }
            fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
                if let Some(b) = self.app.act(e) {
                    self.clicked = Some(b);
                }
            }
        }
        let error = text.to_string();
        let app = App { text: error.clone(), failed: true, extra: choose.then_some(CHOOSE), cursor: (-1.0, -1.0), window: None };
        let mut s = Screen { app, resumed: false, clicked: None };
        let mut picking = false;
        let mut job: Option<std::thread::JoinHandle<Result<T, String>>> = None;
        let wait = std::time::Duration::from_millis(100);
        let done = loop {
            if !crate::platform::window::pump_with(&mut s, wait) {
                break None;
            }
            match s.clicked.take() {
                Some(CLOSE) => break None,
                Some(CHOOSE) if crate::android::pick_image() => {
                    picking = true;
                    s.app.failed = false;
                    s.app.text = "Choose the image of your Future Cop: L.A.P.D. CD (.iso or .bin)...".into();
                    s.app.redraw();
                }
                _ => {}
            }
            if picking {
                match crate::android::picked() {
                    None => {}
                    Some(None) => {
                        picking = false;
                        s.app.failed = true;
                        s.app.text = error.clone();
                        s.app.redraw();
                    }
                    Some(Some(file)) => {
                        picking = false;
                        set_status("Reading the CD image...");
                        job = Some(std::thread::spawn(move || work(file)));
                    }
                }
            }
            if let Some(j) = &job {
                let now = STATUS.lock().unwrap().clone();
                if now != s.app.text {
                    s.app.text = now;
                    s.app.redraw();
                }
                if j.is_finished() {
                    match job.take().unwrap().join() {
                        Ok(Ok(v)) => break Some(v),
                        Ok(Err(e)) => s.app.text = e,
                        Err(_) => s.app.text = "Reading the CD image failed.".into(),
                    }
                    s.app.failed = true;
                    s.app.redraw();
                }
            }
        };
        // the game's window comes next, on the same loop: it must know the activity is resumed
        crate::platform::window::set_resumed(s.resumed);
        done
    }

    /// Android: what the screen shows while it works (`status`).
    #[cfg(target_os = "android")]
    static STATUS: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

    #[cfg(target_os = "android")]
    pub fn set_status(text: &str) {
        *STATUS.lock().unwrap() = text.to_string();
    }

    #[cfg(target_os = "android")]
    pub fn fail(text: &str) {
        screen(text, false, |_| Ok(()));
    }
}

/// `fcop --splash`: the start window's own process (Linux).
#[cfg(all(unix, not(target_os = "android")))]
pub use unix::child;

/// Open the window (does nothing when it is open, or with FCOP_BATCH).
pub fn show() {
    #[cfg(windows)]
    win::show();
    #[cfg(all(unix, not(target_os = "android")))]
    unix::show();
}

/// What happens now.
pub fn status(text: &str) {
    eprintln!("{text}");
    #[cfg(target_os = "android")]
    unix::set_status(text);
    #[cfg(windows)]
    win::status(text);
    #[cfg(all(unix, not(target_os = "android")))]
    unix::status(text);
}

/// Progress: the text and a bar's fill (0.0 to 1.0), not on stderr (it comes often). Linux,
/// macOS and Android show the text only.
pub fn progress(text: &str, fill: f32) {
    #[cfg(windows)]
    {
        win::status(text);
        win::bar(Some(fill));
    }
    #[cfg(target_os = "android")]
    unix::set_status(text);
    #[cfg(all(unix, not(target_os = "android")))]
    unix::status(text);
    let _ = fill;
}

/// The game's window is there: close ours.
pub fn close() {
    #[cfg(windows)]
    win::close();
    #[cfg(all(unix, not(target_os = "android")))]
    unix::close();
}

/// Why the game cannot start: in the window (until the player closes it), else on stderr.
pub fn fail(text: &str) {
    eprintln!("{text}");
    #[cfg(windows)]
    win::fail(text);
    #[cfg(unix)]
    unix::fail(text);
}

/// Android: the error, with a button for the system's file picker; a CD image chosen goes to
/// `work` (in a thread, its progress shown). None when the player closed it.
#[cfg(target_os = "android")]
pub fn choose_image<T: Send + 'static>(text: &str, work: fn(std::fs::File) -> Result<T, String>) -> Option<T> {
    eprintln!("{text}");
    unix::screen(text, true, work)
}
