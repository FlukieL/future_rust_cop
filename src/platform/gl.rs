//! OpenGL: the context of the game window and what it shows. A shown picture is either a 2D
//! frame (DirectDraw: menus, the software renderer) uploaded as a texture, or a texture
//! something else rendered (the Glide scene); a video and the dialog overlay go on top.

use glow::HasContext;
#[cfg(not(target_os = "android"))]
use glutin::context::GlProfile;
use glutin::context::{ContextApi, ContextAttributesBuilder, NotCurrentGlContext, PossiblyCurrentContext, PossiblyCurrentGlContext, Version};
use glutin::config::GlConfig;
use glutin::display::{GetGlDisplay, GlDisplay};
use glutin::surface::{GlSurface, Surface, SwapInterval, WindowSurface};
use glutin_winit::GlWindow;
use raw_window_handle::HasWindowHandle;
use std::num::NonZeroU32;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes};

/// GLSL for desktop OpenGL 3.3 core, on Android OpenGL ES 3.2 (types without a default
/// precision given one; `noperspective` is taken out in `compile`: every vertex has w = 1, so
/// it changes nothing).
#[cfg(not(target_os = "android"))]
pub const GLSL: &str = "#version 330 core\n";
#[cfg(target_os = "android")]
pub const GLSL: &str = "#version 320 es\nprecision highp float;\nprecision highp int;\nprecision highp sampler2D;\n\
    precision highp sampler2DArray;\nprecision highp sampler2DShadow;\nprecision highp sampler2DMS;\n";

pub struct Gl {
    pub gl: glow::Context,
    /// None while Android has taken the window away (the app in the background: `suspend`)
    surface: Option<Surface<WindowSurface>>,
    context: PossiblyCurrentContext,
    /// for a new surface at `resume`
    config: glutin::config::Config,
    blit: glow::Program,
    vao: glow::VertexArray,
    frame: glow::Texture,
    overlay: glow::Texture,
    has_overlay: bool,
    /// Independent widescreen menu background, lazily created when selected.
    menu_shell: Option<glow::Texture>,
    menu_shell_active: bool,
    menu_progress: Option<super::alternative_menu::Progress>,
    menu_section: Option<super::alternative_menu::Section>,
    menu_stats_page: super::alternative_menu::StatsPage,
    menu_hint: u8,
    menu_quit_focus: bool,
    menu_help_focus: bool,
    raw_frame: Option<Vec<u32>>,
    /// FCOP_STATS' display (`stats.rs`), made at its first picture
    stats: Option<glow::Texture>,
    toast: Option<(glow::Texture, &'static str)>,
    /// the touch controls' picture (`touchpad.rs`), made at their first picture
    touch: Option<glow::Texture>,
    video: glow::Texture,
    /// where the video is shown: x, y, width, height as parts of the 4:3 picture
    video_size: Option<(u32, u32)>,
    /// what is shown: a texture, its size, whether its pixels are 0RGB/ARGB words (2D frames:
    /// the bytes are B G R A), and the gamma to show it with
    pub shown: (glow::Texture, u32, u32, bool, f32),
    /// V-Sync is on (the swap interval set last)
    vsync: bool,
}

thread_local! {
    static UNIFORMS: std::cell::RefCell<std::collections::HashMap<(glow::Program, &'static str), Option<glow::UniformLocation>>> = Default::default();
}

/// A uniform's location in program `p`, asked of the driver once (asking for each in every
/// picture cost the effects' passes ~0.2 ms).
pub fn uniform(gl: &glow::Context, p: glow::Program, name: &'static str) -> Option<glow::UniformLocation> {
    UNIFORMS.with_borrow_mut(|u| u.entry((p, name)).or_insert_with(|| unsafe { gl.get_uniform_location(p, name) }).clone())
}

/// Deletes program `p` and forgets its uniforms (a new program may get its number).
pub fn delete_program(gl: &glow::Context, p: glow::Program) {
    UNIFORMS.with_borrow_mut(|u| u.retain(|k, _| k.0 != p));
    unsafe { gl.delete_program(p) };
}

thread_local! {
    /// Inside `optional`: whether a shader failed there (`compile` then does not panic).
    static SOFT: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Makes something whose shaders a device's driver may refuse (an effect): None when one of
/// them was not compiled or linked (logged), and the game goes on without it.
pub fn optional<T>(make: impl FnOnce() -> T) -> Option<T> {
    let outer = SOFT.replace(Some(false));
    let made = make();
    let failed = SOFT.replace(outer) == Some(true);
    (!failed).then_some(made)
}

/// A shader not taken: a panic, or inside `optional` logged and noted.
fn refused(what: &str, log: String) {
    match SOFT.get() {
        Some(_) => {
            super::log!("warn: {what} not taken by the driver: {log}");
            SOFT.set(Some(true));
        }
        None => panic!("{what}: {log}"),
    }
}

pub fn compile(gl: &glow::Context, vs: &str, fs: &str) -> glow::Program {
    unsafe {
        let p = gl.create_program().expect("GL program");
        for (kind, src) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
            let s = gl.create_shader(kind).expect("GL shader");
            let src = if cfg!(target_os = "android") { src.replace("noperspective ", "") } else { src.to_string() };
            // FCOP_SHADER_DUMP=<folder>: every shader as compiled (to check them against GLSL ES)
            if let Some(dir) = std::env::var_os("FCOP_SHADER_DUMP") {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                src.hash(&mut h);
                let ext = if kind == glow::VERTEX_SHADER { "vert" } else { "frag" };
                let _ = std::fs::write(std::path::Path::new(&dir).join(format!("{:016x}.{ext}", h.finish())), &src);
            }
            gl.shader_source(s, &format!("{GLSL}{src}"));
            gl.compile_shader(s);
            if !gl.get_shader_compile_status(s) {
                refused("shader", gl.get_shader_info_log(s));
                return p;
            }
            gl.attach_shader(p, s);
        }
        gl.link_program(p);
        if !gl.get_program_link_status(p) {
            refused("shader program", gl.get_program_info_log(p));
        }
        p
    }
}

/// A texture with nearest or linear filtering, clamped.
pub fn texture(gl: &glow::Context, linear: bool) -> glow::Texture {
    unsafe {
        let t = gl.create_texture().expect("GL texture");
        gl.bind_texture(glow::TEXTURE_2D, Some(t));
        let f = if linear { glow::LINEAR } else { glow::NEAREST } as i32;
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, f);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, f);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        t
    }
}

/// Upload 32-bit words (as their little-endian bytes, RGBA order) to a texture.
pub fn upload(gl: &glow::Context, t: glow::Texture, px: &[u32], w: u32, h: u32) {
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(t));
        let bytes = std::slice::from_raw_parts(px.as_ptr() as *const u8, px.len() * 4);
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            w as i32,
            h as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(bytes)),
        );
    }
}

const BLIT_VS: &str = r#"
uniform vec4 rect;
out vec2 uv;
void main() {
    vec2 c = vec2(gl_VertexID & 1, gl_VertexID >> 1);
    uv = vec2(c.x, 1.0 - c.y);
    gl_Position = vec4(mix(rect.xy, rect.zw, c), 0.0, 1.0);
}
"#;

const BLIT_FS: &str = r#"
uniform sampler2D tex;
uniform int words;
uniform int flip;
uniform float gamma;
in vec2 uv;
out vec4 color;
void main() {
    vec4 c = texture(tex, flip != 0 ? vec2(uv.x, 1.0 - uv.y) : uv);
    // 2D frames hold 0RGB/ARGB words: their bytes are B G R A
    if (words != 0) c = c.bgra;
    color = vec4(pow(c.rgb, vec3(1.0 / gamma)), c.a);
}
"#;

fn swap_interval(vsync: bool) -> SwapInterval {
    if vsync { SwapInterval::Wait(NonZeroU32::MIN) } else { SwapInterval::DontWait }
}

impl Gl {
    /// Create the window with an OpenGL 3.3 context. `vsync` is passed in: the Linux start
    /// window (`fcop --splash`, a process of its own) has no game folder to read settings from.
    pub fn new(el: &ActiveEventLoop, attrs: WindowAttributes, vsync: bool) -> (Window, Gl) {
        let template = glutin::config::ConfigTemplateBuilder::new().with_alpha_size(8);
        // EGL: a config for ES 3 contexts (else creating the context fails with EGL_BAD_CONFIG)
        #[cfg(target_os = "android")]
        let template = template.with_api(glutin::config::Api::GLES3);
        let (win, config) = glutin_winit::DisplayBuilder::new()
            .with_window_attributes(Some(attrs))
            .build(el, template, |configs| configs.reduce(|a, b| if b.num_samples() < a.num_samples() { b } else { a }).unwrap())
            .expect("cannot create an OpenGL window");
        let win = win.expect("no window");
        let display = config.display();
        let handle = win.window_handle().ok().map(|h| h.as_raw());
        #[cfg(not(target_os = "android"))]
        let attrs = ContextAttributesBuilder::new()
            .with_context_api(ContextApi::OpenGl(Some(Version::new(3, 3))))
            .with_profile(GlProfile::Core)
            .build(handle);
        #[cfg(target_os = "android")]
        let attrs = ContextAttributesBuilder::new().with_context_api(ContextApi::Gles(Some(Version::new(3, 2)))).build(handle);
        let context = unsafe { display.create_context(&config, &attrs) }.expect("cannot create an OpenGL context (3.3, Android: ES 3.2)");
        let sattrs = win.build_surface_attributes(Default::default()).expect("surface attributes");
        let surface = unsafe { display.create_window_surface(&config, &sattrs) }.expect("cannot create the GL surface");
        let context = context.make_current(&surface).expect("cannot make the GL context current");
        // the game paces itself, with V-Sync up to the screen's rate (`fps::vsync`)
        match surface.set_swap_interval(&context, swap_interval(vsync)) {
            Ok(()) => super::log!("gl: V-Sync {}", if vsync { "on" } else { "off" }),
            Err(e) => super::log!("warn: V-Sync {}: {e}", if vsync { "on" } else { "off" }),
        }
        #[allow(unused_mut)]
        let mut gl = unsafe { glow::Context::from_loader_function_cstr(|s| display.get_proc_address(s)) };
        // FCOP_GL_DEBUG=1: the driver's own messages (errors, warnings) in the log, the first 200
        if std::env::var_os("FCOP_GL_DEBUG").is_some() && gl.supports_debug() {
            unsafe {
                gl.enable(glow::DEBUG_OUTPUT);
                gl.enable(glow::DEBUG_OUTPUT_SYNCHRONOUS);
                let left = std::sync::atomic::AtomicU32::new(200);
                gl.debug_message_callback(move |_source, kind, id, severity, text| {
                    if severity != glow::DEBUG_SEVERITY_NOTIFICATION && left.fetch_sub(1, std::sync::atomic::Ordering::Relaxed) > 0 {
                        super::log!("gl debug: type {kind:#x} id {id} severity {severity:#x}: {text}");
                    }
                });
            }
        }
        unsafe {
            let ext = gl.supported_extensions();
            let has = |e: &str| if ext.contains(e) { "yes" } else { "no" };
            let renderer = gl.get_parameter_string(glow::RENDERER);
            super::log!(
                "gl: {} ({}), float targets {}, float blending {}",
                renderer,
                gl.get_parameter_string(glow::VERSION),
                has("GL_EXT_color_buffer_float"),
                has("GL_EXT_float_blend")
            );
            // the defaults by GPU (`gpu.rs`): MSAA and filtering read again with them (not for
            // the error screen without game files: no registry then)
            if cfg!(target_os = "android") {
                super::gpu::set_renderer(&renderer);
                if super::GAME_DIR.get().is_some() {
                    super::glide::init();
                }
            }
        }
        let blit = compile(&gl, BLIT_VS, BLIT_FS);
        let vao = unsafe { gl.create_vertex_array() }.expect("GL vertex array");
        let frame = texture(&gl, false);
        upload(&gl, frame, &vec![0; 640 * 480], 640, 480);
        let overlay = texture(&gl, true);
        let video = texture(&gl, true);
        let g = Gl { gl, surface: Some(surface), context, config, blit, vao, frame, overlay, has_overlay: false, menu_shell: None, menu_shell_active: false, menu_progress: None, menu_section: None, menu_stats_page: super::alternative_menu::StatsPage::CrimeWar, menu_hint: 0, menu_quit_focus: false, menu_help_focus: false, raw_frame: None, stats: None, toast: None, touch: None, video, video_size: None, shown: (frame, 640, 480, true, 1.0), vsync };
        (win, g)
    }

    /// Show a 2D frame of 0RGB pixels.
    pub fn frame(&mut self, px: &[u32], w: u32, h: u32) {
        self.raw_frame = (w == 640 && h == 480).then(|| px.to_vec());
        let composed = self.menu_section.and_then(|section| {
            if w != 640 || h != 480 { return None; }
            let progress = self.menu_progress.as_ref();
            super::alternative_menu::compose_scaled(
                px, section,
                progress.is_some_and(|p| p.sky_captain),
                progress.is_some_and(|p| p.single_player),
                progress, self.menu_stats_page,
            )
        });
        if let Some(frame) = &composed {
            let scale = super::alternative_menu::RENDER_SCALE;
            upload(&self.gl, self.frame, frame, w * scale, h * scale);
        } else {
            upload(&self.gl, self.frame, px, w, h);
        }
        self.shown = (self.frame, w, h, true, 1.0);
    }

    pub fn overlay(&mut self, o: Option<(&[u32], u32, u32)>) {
        self.has_overlay = o.is_some();
        if let Some((px, w, h)) = o {
            upload(&self.gl, self.overlay, px, w, h);
        }
    }

    /// Update the independent menu background when visibility or progress changes.
    pub fn set_menu_shell(&mut self, progress: Option<super::alternative_menu::Progress>) -> bool {
        let active = progress.is_some();
        let mut changed = self.menu_shell_active != active;
        self.menu_shell_active = active;
        let section = active.then(super::alternative_menu::section);
        let section_changed = self.menu_section != section;
        let sky_captain = progress.as_ref().is_some_and(|p| p.sky_captain);
        let old_sky_captain = self.menu_progress.as_ref().is_some_and(|p| p.sky_captain);
        let single_player = progress.as_ref().is_some_and(|p| p.single_player);
        let old_single_player = self.menu_progress.as_ref().is_some_and(|p| p.single_player);
        let hint = if active { super::alternative_menu::hint() } else { 0 };
        let page = if matches!(super::alternative_menu::stats_page(), super::alternative_menu::StatsPage::Achievements | super::alternative_menu::StatsPage::General) {
            super::alternative_menu::stats_page()
        } else {
            match progress.as_ref().map(|p| p.mode) {
                Some(super::alternative_menu::Mode::CrimeWar) => super::alternative_menu::StatsPage::CrimeWar,
                Some(super::alternative_menu::Mode::PrecinctAssault) => super::alternative_menu::StatsPage::PrecinctAssault,
                _ => super::alternative_menu::stats_page(),
            }
        };
        let progress_changed = self.menu_progress.as_ref() != progress.as_ref();
        let content_changed = (section == Some(super::alternative_menu::Section::Mission) && progress_changed)
            || (section == Some(super::alternative_menu::Section::Stats)
                && (progress_changed || self.menu_stats_page != page));
        if section_changed || (active && (sky_captain != old_sky_captain || single_player != old_single_player || hint != self.menu_hint || content_changed)) {
            self.menu_section = section;
            self.menu_stats_page = page;
            self.menu_hint = hint;
            if self.shown.0 == self.frame && self.shown.1 == 640 && self.shown.2 == 480 {
                if let Some(raw) = &self.raw_frame {
                    let composed = section.and_then(|s| {
                        super::alternative_menu::compose_scaled(raw, s, sky_captain, single_player, progress.as_ref(), page)
                    });
                    if let Some(frame) = &composed {
                        let scale = super::alternative_menu::RENDER_SCALE;
                        upload(&self.gl, self.frame, frame, 640 * scale, 480 * scale);
                    } else {
                        upload(&self.gl, self.frame, raw, 640, 480);
                    }
                }
            }
            changed = true;
        }
        if let Some(progress) = progress {
            let quit_focus = super::alternative_menu::quit_focus();
            let help_focus = super::alternative_menu::help_focus();
            if section_changed || self.menu_progress.as_ref() != Some(&progress) || self.menu_quit_focus != quit_focus || self.menu_help_focus != help_focus {
                self.menu_quit_focus = quit_focus;
                self.menu_help_focus = help_focus;
                let t = *self.menu_shell.get_or_insert_with(|| texture(&self.gl, true));
                let pixels = super::alternative_menu::background_scaled(&progress);
                let scale = super::alternative_menu::RENDER_SCALE;
                upload(&self.gl, t, &pixels, super::alternative_menu::WIDTH * scale, super::alternative_menu::HEIGHT * scale);
                self.menu_progress = Some(progress);
                changed = true;
            }
        }
        changed
    }

    /// Whether the section UI is currently accepting input.
    pub fn menu_interactive(&self) -> bool {
        self.menu_section.is_some() && self.video_size.is_none()
            && self.shown.0 == self.frame && self.shown.1 == 640 && self.shown.2 == 480
    }

    /// Show a video frame (0RGB, w x h), or no video.
    pub fn video(&mut self, v: Option<(&[u32], u32, u32)>) {
        self.video_size = v.map(|v| (v.1, v.2));
        if let Some((px, w, h)) = v {
            upload(&self.gl, self.video, px, w, h);
        }
    }

    /// V-Sync: the swap waits for the screen's next refresh.
    pub fn set_vsync(&mut self, on: bool) {
        self.vsync = on;
        let Some(surface) = &self.surface else { return };
        if let Err(e) = surface.set_swap_interval(&self.context, swap_interval(on)) {
            super::log!("warn: V-Sync {}: {e}", if on { "on" } else { "off" });
        }
    }

    pub fn resize(&self, w: u32, h: u32) {
        if let (Some(s), Some(w), Some(h)) = (&self.surface, NonZeroU32::new(w), NonZeroU32::new(h)) {
            s.resize(&self.context, w, h);
        }
    }

    /// Android took the window's surface away (the app went into the background): the EGL
    /// surface goes too. The context and everything in it stay; nothing is drawn until `resume`.
    pub fn suspend(&mut self) {
        if self.surface.is_some() {
            let _ = self.context.make_not_current_in_place();
            self.surface = None;
        }
    }

    /// A new surface on the window's new one (Android, back from the background).
    pub fn resume(&mut self, win: &Window) {
        if self.surface.is_some() {
            return;
        }
        let made = win.build_surface_attributes(Default::default()).ok().and_then(|a| {
            let s = unsafe { self.config.display().create_window_surface(&self.config, &a) }.map_err(|e| super::log!("warn: GL surface: {e}")).ok()?;
            self.context.make_current(&s).map_err(|e| super::log!("warn: GL surface current: {e}")).ok()?;
            Some(s)
        });
        let Some(s) = made else { return };
        let _ = s.set_swap_interval(&self.context, swap_interval(self.vsync));
        self.surface = Some(s);
        let size = win.inner_size();
        self.resize(size.width, size.height);
    }

    /// There is a surface to draw into.
    pub fn has_surface(&self) -> bool {
        self.surface.is_some()
    }

    /// Draw the shown picture and the overlay into the window (w x h), letterboxed; with `shot`,
    /// read back the picture's area as 0RGB pixels; with `stats`, the frame rate display on top
    /// (passed in, as `new`'s V-Sync: the start window has no settings).
    pub fn draw(&mut self, w: u32, h: u32, shot: bool, stats: bool) -> Option<(Vec<u32>, u32, u32)> {
        // (Android, in the background: nothing to draw into)
        self.surface.as_ref()?;
        let stats = stats.then(super::stats::pixels);
        let gl = &self.gl;
        let (tex, fw, fh, words, gamma) = self.shown;
        let pause_backdrop = self.video_size.is_none() && super::dialog::pause_backdrop();
        let (ox, oy, s) = if self.menu_shell_active && self.video_size.is_none() && words && fw == 640 && fh == 480 {
            super::window::menu_frame_fit(w, h)
        } else {
            super::window::fit(fw, fh, w, h)
        };
        let (x0, y0) = (ox / w as f64 * 2.0 - 1.0, 1.0 - oy / h as f64 * 2.0);
        let (x1, y1) = (x0 + fw as f64 * s / w as f64 * 2.0, y0 - fh as f64 * s / h as f64 * 2.0);
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(0, 0, w as i32, h as i32);
            gl.disable(glow::SCISSOR_TEST);
            if pause_backdrop {
                gl.clear_color(6.0 / 255.0, 14.0 / 255.0, 32.0 / 255.0, 1.0);
            } else {
                gl.clear_color(0.0, 0.0, 0.0, 1.0);
            }
            gl.clear(glow::COLOR_BUFFER_BIT);
            // the window stays opaque: 2D frames' 0RGB words have alpha 0, and a compositor that
            // blends windows by their alpha (Wayland) showed what is behind through the menu
            gl.color_mask(true, true, true, false);
            gl.use_program(Some(self.blit));
            gl.bind_vertex_array(Some(self.vao));
            gl.active_texture(glow::TEXTURE0);
            let u = |n: &'static str| uniform(gl, self.blit, n);
            // Background stays outside the game's unchanged 4:3 frame and input coordinates.
            if !pause_backdrop && self.menu_shell_active && self.video_size.is_none() && words && fw == 640 && fh == 480 {
                if let Some(shell) = self.menu_shell {
                    let (sx, sy, scale) = super::window::fit(super::alternative_menu::WIDTH, super::alternative_menu::HEIGHT, w, h);
                    let left = sx / w as f64 * 2.0 - 1.0;
                    let top = 1.0 - sy / h as f64 * 2.0;
                    let right = left + super::alternative_menu::WIDTH as f64 * scale / w as f64 * 2.0;
                    let bottom = top - super::alternative_menu::HEIGHT as f64 * scale / h as f64 * 2.0;
                    gl.uniform_4_f32(u("rect").as_ref(), left as f32, bottom as f32, right as f32, top as f32);
                    gl.uniform_1_i32(u("tex").as_ref(), 0);
                    gl.uniform_1_i32(u("words").as_ref(), 1);
                    gl.uniform_1_i32(u("flip").as_ref(), 0);
                    gl.uniform_1_f32(u("gamma").as_ref(), 1.0);
                    gl.disable(glow::BLEND);
                    gl.bind_texture(glow::TEXTURE_2D, Some(shell));
                    gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
                }
            }
            if !pause_backdrop {
                gl.uniform_4_f32(u("rect").as_ref(), x0 as f32, y1 as f32, x1 as f32, y0 as f32);
                gl.uniform_1_i32(u("tex").as_ref(), 0);
                gl.disable(glow::BLEND);
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.uniform_1_i32(u("words").as_ref(), words as i32);
                // rendered scenes have their first row at the bottom, uploaded frames at the top
                gl.uniform_1_i32(u("flip").as_ref(), !words as i32);
                gl.uniform_1_f32(u("gamma").as_ref(), gamma);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
            // dialogs stay 4:3 over a wide picture
            let (sx, sw) = super::window::overlay_span(fw, fh);
            let (ox0, ox1) = (x0 + (x1 - x0) * sx as f64 / fw as f64, x0 + (x1 - x0) * (sx + sw) as f64 / fw as f64);
            // videos fill the window as far as their aspect allows, centred (the game placed
            // them in its 640x480 screen, briefings small and high up)
            if let Some((vw, vh)) = self.video_size {
                gl.clear(glow::COLOR_BUFFER_BIT);
                let (vx, vy, s) = super::window::fit(vw, vh, w, h);
                let (ax, ay) = (vx / w as f64 * 2.0 - 1.0, 1.0 - vy / h as f64 * 2.0);
                let (bx, by) = (ax + vw as f64 * s / w as f64 * 2.0, ay - vh as f64 * s / h as f64 * 2.0);
                gl.uniform_4_f32(u("rect").as_ref(), ax as f32, by as f32, bx as f32, ay as f32);                gl.bind_texture(glow::TEXTURE_2D, Some(self.video));
                gl.uniform_1_i32(u("words").as_ref(), 1);
                gl.uniform_1_i32(u("flip").as_ref(), 0);
                gl.uniform_1_f32(u("gamma").as_ref(), 1.0);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
            if self.has_overlay {
                gl.uniform_4_f32(u("rect").as_ref(), ox0 as f32, y1 as f32, ox1 as f32, y0 as f32);
                gl.enable(glow::BLEND);
                gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                gl.bind_texture(glow::TEXTURE_2D, Some(self.overlay));
                gl.uniform_1_i32(u("words").as_ref(), 1);
                gl.uniform_1_i32(u("flip").as_ref(), 0);
                gl.uniform_1_f32(u("gamma").as_ref(), 1.0);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
                gl.disable(glow::BLEND);
            }
            gl.color_mask(true, true, true, true);
        }
        if let Some((name, elapsed)) = super::achievements::toast() {
            Self::draw_toast(gl, self.blit, self.vao, &mut self.toast, name, elapsed, w, h);
        }
        let out = shot.then(|| {
            // Include the independent shell in preview screenshots; otherwise capture the
            // original picture area as before.
            let (sx, sy, sw, sh) = if self.menu_shell_active && self.video_size.is_none() && words && fw == 640 && fh == 480 {
                let (x, y, scale) = super::window::fit(super::alternative_menu::WIDTH, super::alternative_menu::HEIGHT, w, h);
                (x, y, super::alternative_menu::WIDTH as f64 * scale, super::alternative_menu::HEIGHT as f64 * scale)
            } else {
                (ox, oy, fw as f64 * s, fh as f64 * s)
            };
            let (rx, ry) = (sx.round() as i32, sy.round() as i32);
            let (rw, rh) = (sw.round() as i32, sh.round() as i32);
            let mut buf = vec![0u8; (rw * rh * 4) as usize];
            unsafe {
                gl.read_pixels(rx, h as i32 - ry - rh, rw, rh, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut buf)));
            }
            let px = (0..rh)
                .rev()
                .flat_map(|y| (0..rw).map(move |x| (x, y)))
                .map(|(x, y)| {
                    let i = ((y * rw + x) * 4) as usize;
                    (buf[i] as u32) << 16 | (buf[i + 1] as u32) << 8 | buf[i + 2] as u32
                })
                .collect();
            (px, rw as u32, rh as u32)
        });
        if super::touchpad::shown() {
            self.draw_touch(w, h);
        } else {
            super::touchpad::not_shown();
        }
        if let Some(new) = stats {
            self.draw_stats(new, w, h);
        }
        if let Some(s) = &self.surface {
            let _ = s.swap_buffers(&self.context);
        }
        // 2D frames (menus, videos) with V-Sync: wait for the swap. The driver may queue several
        // swaps ahead of the screen, and the menu's highlight then followed the mouse that many
        // refreshes late (issue #57). 3D pictures are paced by `fps.rs` and left alone.
        if self.vsync && words {
            unsafe { self.gl.finish() };
        }
        out
    }

    /// Draw an achievement toast independently from the dialog overlay.
    fn draw_toast(gl: &glow::Context, blit: glow::Program, vao: glow::VertexArray, toast: &mut Option<(glow::Texture, &'static str)>, name: &'static str, elapsed: f32, w: u32, h: u32) {
        let (tex, old_name) = toast.get_or_insert_with(|| (texture(gl, true), ""));
        if *old_name != name {
            upload(gl, *tex, &super::achievements::toast_pixels(name), 480, 108);
            *old_name = name;
        }
        let scale = (h as f32 / 1080.0).min(w as f32 / 520.0);
        let (tw, th) = (480.0 * scale, 108.0 * scale);
        let visibility = (elapsed / 0.35).min((4.0 - elapsed) / 0.35).clamp(0.0, 1.0);
        let right = w as f32 - 16.0 * scale + (1.0 - visibility) * (tw + 16.0 * scale);
        let (x0, x1) = (2.0 * (right - tw) / w as f32 - 1.0, 2.0 * right / w as f32 - 1.0);
        let (y0, y1) = (1.0 - 2.0 * (16.0 * scale + th) / h as f32, 1.0 - 2.0 * 16.0 * scale / h as f32);
        unsafe {
            gl.color_mask(true, true, true, false);
            gl.use_program(Some(blit));
            gl.bind_vertex_array(Some(vao));
            gl.active_texture(glow::TEXTURE0);
            let u = |n: &'static str| uniform(gl, blit, n);
            gl.uniform_4_f32(u("rect").as_ref(), x0, y0, x1, y1);
            gl.uniform_1_i32(u("tex").as_ref(), 0);
            gl.uniform_1_i32(u("words").as_ref(), 1);
            gl.uniform_1_i32(u("flip").as_ref(), 0);
            gl.uniform_1_f32(u("gamma").as_ref(), 1.0);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.bind_texture(glow::TEXTURE_2D, Some(*tex));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.disable(glow::BLEND);
            gl.color_mask(true, true, true, true);
        }
    }

    /// The touch controls over the whole window (their picture is half its size).
    fn draw_touch(&mut self, w: u32, h: u32) {
        let gl = &self.gl;
        let t = *self.touch.get_or_insert_with(|| texture(gl, true));
        if let Some((px, tw, th)) = super::touchpad::pixels(w, h) {
            upload(gl, t, &px, tw, th);
        }
        unsafe {
            gl.color_mask(true, true, true, false);
            gl.use_program(Some(self.blit));
            gl.bind_vertex_array(Some(self.vao));
            gl.active_texture(glow::TEXTURE0);
            let u = |n: &'static str| uniform(gl, self.blit, n);
            gl.uniform_4_f32(u("rect").as_ref(), -1.0, -1.0, 1.0, 1.0);
            gl.uniform_1_i32(u("tex").as_ref(), 0);
            gl.uniform_1_i32(u("words").as_ref(), 1);
            gl.uniform_1_i32(u("flip").as_ref(), 0);
            gl.uniform_1_f32(u("gamma").as_ref(), 1.0);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.disable(glow::BLEND);
            gl.color_mask(true, true, true, true);
        }
    }

    /// FCOP_STATS' display in the top left corner, twice its size from 900 rows on (`new`: its
    /// pixels when they changed).
    fn draw_stats(&mut self, new: Option<Vec<u32>>, w: u32, h: u32) {
        let gl = &self.gl;
        let t = *self.stats.get_or_insert_with(|| texture(gl, false));
        if let Some(px) = new {
            upload(gl, t, &px, super::stats::W as u32, super::stats::H as u32);
        }
        let scale = if h >= 900 { 2.0 } else { 1.0 };
        let (x0, y0) = (-1.0 + 2.0 * 8.0 / w as f32, 1.0 - 2.0 * 8.0 / h as f32);
        let (x1, y1) = (x0 + 2.0 * super::stats::W as f32 * scale / w as f32, y0 - 2.0 * super::stats::H as f32 * scale / h as f32);
        unsafe {
            gl.color_mask(true, true, true, false);
            gl.use_program(Some(self.blit));
            gl.bind_vertex_array(Some(self.vao));
            gl.active_texture(glow::TEXTURE0);
            let u = |n: &'static str| uniform(gl, self.blit, n);
            gl.uniform_4_f32(u("rect").as_ref(), x0, y1, x1, y0);
            gl.uniform_1_i32(u("tex").as_ref(), 0);
            gl.uniform_1_i32(u("words").as_ref(), 1);
            gl.uniform_1_i32(u("flip").as_ref(), 0);
            gl.uniform_1_f32(u("gamma").as_ref(), 1.0);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.bind_texture(glow::TEXTURE_2D, Some(t));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.disable(glow::BLEND);
            gl.color_mask(true, true, true, true);
        }
    }
}
