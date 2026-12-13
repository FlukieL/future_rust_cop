# Plan — what is done, what is open

Updated 2026-10-26. Details on how things work: CLAUDE.md.

## Done

- [x] Finding the code: 2176 functions incl. 147 extra entry points (`src/discover.rs`)
- [x] x86 -> Cranelift for every instruction in the EXE (`src/lift.rs`)
- [x] x87 FPU incl. rounding modes, 24-bit precision (renderer), fild/fistp qword shadow
- [x] MMX moves, port I/O (gameport: nothing connected), push/pop es
- [x] Self-modifying code of the renderer (`src/smc.rs`)
- [x] Events (imports, traps) with a clean stop out of guest code
- [x] Tests without game files (`cargo test --release`)
- [x] Differential test against Unicorn: 1978 of 2176 functions agree, 6 expected
      differences, 189 untested (fault in Unicorn from random states)
- [x] Platform layer, first stage (`src/platform/`): the game starts, runs its C runtime
      start-up, reads the registry, passes the CD check, loads its menu graphics and shows
      the main menu (2026-10-26)

## Open

### 1. Platform layer (in progress)

The game calls Windows and DirectX through its import table (200 imports from 10 DLLs,
`examples/imports.rs`); each has a Rust implementation in `src/platform/`.

Done:
- [x] Process start: EXE loaded, TIB/FS, main stack, guest heap, imports bound to thunks
- [x] kernel32 (C runtime start-up, heap, files, events/mutexes/threads, TLS, time)
- [x] Files and the CD check (volume label FCOP_CD on D:, paths `D:\FCopLAPD\...`)
- [x] Threads take turns (one guest thread at a time, handed over at every import call)
- [x] Registry in `registry.txt` (readable text); default renderer `Group` = Software
- [x] Window, mouse and keyboard (winit), frames shown with softbuffer, scaled with aspect
- [x] DirectDraw 2D: surfaces, Blt/BltFast/Flip/Lock, colour keys, 555 pixels; the menu
      layer (always 640x480 16-bit) works through this
- [x] Main menu shown (`FCOP_SHOT=file.png` writes the shown frame)
- [x] Scripted input `FCOP_INPUT` (clicks, keys at fixed times); START in the menu starts
      the first mission, which runs with the game's software renderer, keypad controls work
- [x] Spin-waits: generated code checks `rt::POLL` at loop heads and hands the turn over
- [x] Sound: DirectSound buffers and PlaySoundA (WAVE resources) mixed on cpal; positions
      advance in real time (the music is streamed); music and effects confirmed by ear
- [x] Dialogs: the game's RT_DIALOG templates run by its own dialog procedures, drawn by us
      as an overlay in the menu's style (Preferences, Audio, Controller Configuration incl.
      rebinding keys through the game's keyboard hook, Load/Save, the pause bar, the quit
      box); `dialog/extend.rs` adds our own settings (first: Renderer in Preferences)

Next:
- [x] Gamepads (`dinput.rs`, 2026-10-27): DirectInput 5 on gilrs, up to 2 pads (player 1/2).
      The game's joystick profile 1 is a modern layout through our button order (RT gun, LT
      heavy, A jump, B special, X action, Y target, LB/RB jink, Back map, R3 camera, Start
      pause), D-pad as buttons 11...14. Checked by the user with an Xbox controller. Fixed after
      that: rebinding needed long presses (presses are kept until read), L3 and higher could not
      be bound (joy_capture hooked). Each assigned stick direction now scales movement, turning,
      and jinking after its dead zone and blends with simultaneous movement (single-player and
      split screen; network input has no magnitude field).
      Right-stick directions can be assigned too and persist in controls.txt.
      Menus and dialogs by pad (issue #8, 2026-11-01, `menupad.rs`): D-pad / left stick go
      from item to item with a gold frame (the cursor hides until the mouse moves), A clicks,
      skips videos; in dialogs left/right move sliders, A opens combo boxes, B is Esc, a
      Controller dialog box takes a pad button only after a click on it (mouse or A), a pad
      save to an unused slot is named "Save <slot>". Checked by the user (menu and dialogs;
      fixed after the first test: OK/Cancel reachable, combo boxes no longer keep left/right,
      the waiting box no longer takes the first move).
      Part 2 (2026-11-01, `gamepad.rs`): pads plugged in while the game runs work (the game
      always sees two pads, the real ones are chosen at every read); the pad has its own
      bindings besides controls.txt (gamepad.txt, default Xbox profile; pad 1 player 1, pad 2
      player 2, a single pad only player 1), set with our "Gamepad" buttons in Preferences and
      the pause bar (the Controller dialog on them, keys not taken). Checked by script (pad
      forward analog and A jump with keyboard bindings; gamepad.txt saved, controls.txt kept).
      Checked by the user. After that the Controller dialog is called "Keyboard": no pad
      input and only the Keyboard profile there (the pad profiles in Gamepad).
- [x] First mission played 90 s by script (walking, turning, all weapons, jump, pause bar):
      no crash; the game keeps running when the window loses the focus
- [x] Presentation through OpenGL (glutin + glow): 2D frames, the dialog overlay, 3D scenes
- [x] Glide 2.x on OpenGL (`glide.rs`, the default renderer; Software stays selectable):
      combine units, blending, chroma key with soft edges when filtered, textures in TMU
      memory, clip window, gamma. THRASH is left out (the game gives it ARGB4444 textures)
- [x] Hooks: a game function can be replaced by a Rust function that calls the original
      (`jit::compile(.., hooks)`, `rt::call_original`, `platform::HOOKS`)
- [x] Glide precise mode (`walker.rs`): vertices in 2560x1920 units instead of rounded
      pixels, frames 4:3 (no 5:4 stretch at 1280x960), HUD text next to its icons
- [x] Widescreen (Hor+) in Glide missions (`wide.rs`, `walker.rs`): the frame takes the
      window's aspect, more world at the sides, HUD groups at the left/centre/right edge,
      target markers in place, dialogs stay 4:3. Tested forced 16:9 and 21:9
      (`FCOP_WIDE=<aspect>`, `FCOP_WIDE=0` off)
- [x] Alt+Enter: borderless fullscreen (checked by the user on a real display, widescreen
      included, 2026-10-26)
- [x] "Widescreen" box in Preferences (3DFX Options, `dialog/extend.rs`): REG_DWORD
      `Widescreen` in the game's key (default on), applies at OK
- [x] Widescreen checked by the user: split screen, fullscreen, fast movement (2026-10-26)
- [ ] PlayStation look in Glide (`light.rs`, 2026-11-04; to be checked by the user):
  - Texture Coloring: light above the texture's own brightness (byte 0x80 = 1.0, up to
    2.0: lamps, flashes) as the software renderer and the PlayStation show it; the game's
    Glide walker (and its THRASH/D3D one, 0x456270) clamped it at 1.0. The lamp's warm pool
    on the wall at the first mission's start comes back; flat RGB (0x30) and untextured
    records left as they are (the game's flat untextured colours wrap above 0x7f)
  - PlayStation Colors (instead of a lowered gamma, which made it darker than the PS1;
    compared with the user's PS1 screenshot and disc): only M2C's textures were recoloured
    for the PC; a fitted colour polynomial (cubic; a matrix dulled saturated colours) gives them the PS1's colours (mean 65, 64, 47 against
    the PS1's 62, 60, 47 at M2C's start; the floor still a little brighter than the PS1's)
  - PlayStation Shading: the software renderer's contrast (the user: it looks right, 3Dfx
    "not remotely"). The game's Glide gamma starts at 1.25; shown 0.25 lower, Glide's blocks
    are the software renderer's brightness in dark and bright places alike. Left: texture
    filtering (block contrast 8.7 against 10.2, 9.8 with the game's Filtering box off). The
    robot's shadow (solid in software, a soft blob in Glide) was not it (user)
- [x] Split screen (Crime War): both players share one health bar and die together: the
      original's design (Precinct Assault has separate bars; checked by the user)
- [ ] Widescreen with the software renderer (not planned yet: Glide is the default)
- [ ] Glide: other resolutions, filtering off, split screen checked with precise mode
- [x] Default keys for player 1 without a keypad (`user32::single_player_keys`): arrows,
      A/D jink, X action, S change target; player 2 keeps the game's keypad profile
- [x] Other missions: all played by the user, they work (2026-10-27)
- [ ] Later: a native Glide backend (a 64-bit glide2x.dll such as dgVoodoo2's), behind the
      same Glide layer
- [x] Videos (`dshow.rs`, `src/mpeg/`): EA logo, intro, briefing play with sound, Space skips;
      all 27 files decode like ffmpeg; all videos checked by the user (2026-10-27); shown
      centred and as large as the window allows with their aspect, not where the game placed
      them (briefings 512x288 high up in 640x480) (2026-10-31)
- [x] Performance at high frame rates: Glide batches across combine/constant/texture
      changes (texture array), the frame wait sleeps; 300 fps hold in the first mission
- [x] High frame rates by interpolated pictures (`fps.rs`): logic at 8 ticks, the render
      block drawn again in between with actors and camera interpolated (one frame late);
      the per-system fixes (weapon, robot physics, hover, camera turn, effects) and the
      frame limit fields are gone. Measured 144 fps, same kills as the original, camera
      moves evenly. Not yet: software renderer
- [x] Smooth model animations (issue #65, 2026-12-05, `anim.rs`): poses blended between a
      record's last two animation frames in pictures in between (parts' channels, vertex
      lists). Open: a look by eye at soldiers and other missions' vertex-animated models;
      models drawn outside model_draw (0x429830's glow points) are not blended
- [x] Frame rate in split screen (2-player co-op on one computer, 2026-10-28): pictures draw
      both views of 0x4076d0, both cameras interpolated. Measured at 144: ~141 fps (one view
      151), both cameras move evenly (128 units a tick in frames and pictures alike).
      Checked by the user: works
- [x] Frame rate: checked by the user by eye, all smooth (2026-10-27)

### 2. The user's goals after that

- [ ] Quit option and preferences menu (controls, graphics, resolution): our own settings
      go into the game's dialogs through `dialog/extend.rs` (renderer, MSAA, resolution, ...)
- [x] High resolution (Glide): missions are drawn as tall as the window (fullscreen: the
      display's resolution), widescreen as wide as its aspect. Tested 1904x984
- [x] Resolution list in Preferences (Glide): "Desktop" and the display's modes instead of
      the game's list (`display.rs`, REG_DWORD `RenderSize`); a window takes the size,
      fullscreen scales it to the display
- [x] "Fullscreen" box in Preferences (Glide; the game hides its own): REG_DWORD
      `Fullscreen`, applies at OK and at start; Alt+Enter saves it too
- [x] Graphics settings during a mission (2026-10-31): "Display" in the pause bar opens
      Preferences without what needs a restart (Renderer) or belongs to the pause bar
      already; all of it applies at once, gamma too (the game set it only at Glide's start)
- [x] High resolution: lines (the laser sight) grow with the resolution (Glide: quads, a
      pixel per 720 lines, 2026-10-27)
- [ ] The software renderer stays at the game's resolution
- [x] MSAA (Glide, 2026-10-27): drawn into a multisampled framebuffer, resolved at
      grBufferSwap; "Anti-alias" in Preferences (Off, 2x, 4x, 8x; REG_DWORD `Msaa`,
      default 4x), `FCOP_MSAA=<n>`. No measurable cost at 8x (~500-650 fps)
- [x] Camera close behind the robot (user, 2026-10-27; `camera.rs`), after the game's
      seven on the camera key; the laser line to the target is left out, the target markers
      stay. Looks good (user). `FCOP_CAMERA=behind`
- [ ] First-person camera: built (`FCOP_CAMERA=first`, robot hidden) but off the camera key:
      "lots of problems" (user), and the game crashed with it twice (2026-10-27): "guest
      memory read at 0x376 in the function at 0x452de0" (the terrain visibility pass) and
      "read at 0x4140a2a in 0x457340 project_points". Probably looking ahead makes the
      visibility pass (0x452880 ff.) reach cells beyond what it was made for (the map's edge,
      far distances). Also to look at: the near plane, the draw distance, eye height
- [x] Cameras: own names in the HUD ("Chase Camera", "First Person Camera"; 2026-10-27)
- [x] Linux (Android later). Runs (2026-10-27, CachyOS VM, Wayland and X11): menu and
      missions fine. Done: SIGSEGV/SIGBUS report like Windows' (`catch_faults`), files not
      needed deleted (no recycle bin), the window kept opaque (0RGB frames have alpha 0, which
      Wayland blended with the desktop). Sound checked. CI builds and releases it
      (0.2.0). Start window: a second process
      `fcop --splash` (checked in the VM). Gamepads checked (Xbox controller,
      wireless dongle with CachyOS' xone-dkms). Network play between Linux and Windows works
      both ways (user, 2026-10-28)
- [ ] Android (in three stages; branch feat/android)
  - [x] Stage 1, it runs (2026-12-07, Galaxy S23 Ultra, Adreno 740, OpenGL ES 3.2):
        `android/` (cdylib `libfcop_android.so`, NativeActivity, no Java then), `src/android.rs`
        (logcat and fcop.log, `fcop.env` for FCOP_ switches, android_main's stack 256 MB
        through RUST_MIN_STACK set when the library loads: the window's events may be taken
        only on that thread, and a stack switch (stacker) made ART report a stack overflow
        at JNI calls), `src/start.rs` (the start, shared with main.rs), the game files in
        `Android/data/io.github.future_rust_cop.fcop/files/game_files` (pushed by adb or
        copied over USB; a CD image there is unpacked as on the desktop). GLES 3.2 context
        (`gl.rs`, shaders checked with glslangValidator: `FCOP_SHADER_DUMP=<folder>`),
        `glTexStorage2DMultisample` for the depth attachment, `window::open` waits for the
        window (Android gives it only once resumed), touch = left mouse button, Back = Escape.
        `tools/android-apk.sh` builds the APK (cargo-ndk, aapt2, zipalign -P 16, debug key).
        Compiling takes 1.7 s on the phone. Menu, intro videos and the first mission run.
  - [x] The 3D picture black (or without models) with the depth buffer and MSAA both on, on
        Adreno; with AO a GPU fault (2026-12-07). The depth attachment beside the picture:
        with MSAA Adreno takes none of more than 4 bytes a sample there (RG32F, RGBA16F,
        RGBA32F broke it; R32F and RG16F did not; the RGBA16F picture with HDR is fine). On
        OpenGL ES it is RGBA8 now: 8 / z as 24 bits in RGB, the mask in A, blended apart
        (`glide::GDEPTH_PACKED`, read by `ao::COMMON`'s G()). Checked on the phone: depth
        buffer, AO, lights, HDR with MSAA 4x, the depth (`FCOP_GBUFFER=depth`) smooth.
  - [x] Other phones (2026-12-07, without devices to test): the Depth Buffer is off by default
        on Android (all effects off then); a driver refusing something turns only that off
        (logged once): an effect's shaders (`gl::optional`, `glide::effect`), the RGBA16F
        target (no HDR), the multisampled one (no MSAA), the depth attachment (no depth
        effects). README asks for issues with fcop.log (it names the GPU).
  - [x] An error before the window (no game files...) is shown (2026-12-07): the start
        window's error screen (`splash.rs`, as Linux draws it) in the app's own process, its
        only event loop then; Close (tap) or Back ends the app. Checked on the phone.
  - [ ] Stage 2:
    - [x] Gamepads (2026-12-07): gilrs has no Android backend and winit made a stick's motion
          events touches. Our winit (`vendor/winit`, only in android/Cargo.toml's
          `[patch.crates-io]`, PATCH-NOTES.md) offers each input event to a hook first;
          `platform/android_pad.rs` takes pads' events (sticks X/Y, Z/RZ, triggers, hat, button
          keys; Back stays the phone's) and `dinput::hid_pads` lists them as it lists the
          DualSense over HID. Checked with `adb shell input joystick motionevent` / `input
          gamepad keyevent`: menu navigation, walking forward, the gun. Not with a real pad
          (none here). Open: unplugged pads stay listed (Android says nothing without Java),
          names are "Gamepad n", Sony pads not known as such.
    - [x] Pause/resume (2026-12-07): in the background (winit's `suspended`) the EGL surface
          goes (`Gl::suspend`, the context and its textures stay), the game waits in
          `window::pump` (`background`), sound halts where it is (`dsound::halt`: silence, no
          play cursor moves) and the guest clocks stand still (`kernel32::set_guest_us`). Back
          (`resumed`): a new surface on the new window (`Gl::resume`), the last picture shown.
          Checked on the phone: in the menu (twice) and in the first mission (it goes on where
          it was). A new activity in the same process still ends the process (Android starts
          the app afresh).
    - [x] A file picker for the CD image (2026-12-07): one Java class after all
          (`android/java/.../FcopActivity.java`, extends NativeActivity: the picker's result
          comes only to onActivityResult; built by javac and d8 in `tools/android-apk.sh`).
          The error screen without game files has "Choose CD Image..." (`splash::choose_image`,
          on the game's event loop through `window::pump_with`: one event loop a process);
          the picker's file descriptor goes to `setup::from_picked` (`Iso::from_file`, no copy
          of the image) in a thread, then the game starts. JNI (`jni` 0.22) in `android.rs`:
          `pickImage`, the static `picked`, `end` (finish; ANativeActivity_finish got a JNI
          reference instead of the ANativeActivity). Checked on the phone with the US image
          from Downloads: extracted in under 3 s, the intro plays; cancelling shows the error
          again, Close ends the app. A file in a cloud (no seekable descriptor) gets an error
          asking to copy it onto the phone (not tried).
  - [ ] Stage 3: touch controls for missions, effects by GPU, vibration.
    - [x] Touch controls (2026-12-07, `platform/touchpad.rs`): while a mission is played and no
          dialog is open, fingers are a gamepad: a floating stick on the left, a drag on the
          right as the right stick, buttons Fire, Heavy, Special, Jump, Target, Action and a top
          row Pause, Map, View, Morph (the bottom right corner stays free for the HUD's weapon
          picture). Merged into player 1's pad in `dinput::update` (or a pad "Touch" of its
          own), so gamepad.txt's bindings apply. Drawn by `Gl::draw_touch` from a picture at
          half the window's size, made again only on a change; a real pad's input hides it.
          REG_DWORD `TouchControls` (default on on Android), `FCOP_TOUCH=0/1`. Checked on the
          phone: walking, firing.
    - [ ] Vibration: the touch pad's motors go to the phone's vibrator (`touchpad::rumble`,
          `FcopActivity.vibrate`, VIBRATE permission). Built, not felt yet.
    - [x] Effects by GPU (2026-12-13, `platform/gpu.rs`): the GL renderer string gives a class
          (Adreno 730+ / 8xx, Immortalis, Mali-G710+ High; Adreno 640...725, Mali-G77/G78/G6xx,
          Xclipse Mid; the rest and unknown Low; unit tested), which sets the defaults only
          (registry.txt and FCOP_ switches stay above them): High the desktop's (depth buffer,
          MSAA 4x, anisotropic 16x), Mid depth buffer, MSAA 2x, 4x, Low none, trilinear. The
          effects stay off by default everywhere. Measured on the Adreno 740 (1544x720, M2C
          start, V-Sync off, ms a picture): no depth buffer 1.4, depth buffer 2.3, on top of it
          lights 3.6, tonemap AgX 3.9, perspective 4.8, bloom 5.0, shadow map (Medium) 5.3, AO
          7.2, screen-space shadows 7.6, heat 2.4, all 12.4 (81 fps); the phone warms up, a
          few tenths are noise. Mid and Low are guesses (no devices).
    - [x] Frame rate on Adreno (2026-12-07): ~33 fps standing in the first mission even
          with no effects (14 in fights, the user). simpleperf (the app is `profileable`;
          `CARGO_PROFILE_RELEASE_STRIP=false` keeps the symbols) showed the game thread
          waiting for the GPU 40% of its time in `Glide::flush`: glBufferSubData into the
          vertex buffer the GPU still drew from. On Android each batch gets new storage
          (glBufferData): 121 fps unlimited (the display's 120 Hz). Allocating that storage was
          ~11% of the thread's busy time: since 2026-12-13 a ring of buffers (`glide::Ring`,
          one a batch, written again once a fence says the GPU finished the picture that drew
          from it; it grows while none is free): flush 4.7% -> 1.3% of the thread, allocation
          gone (60 fps, standing at the M2C start). A range mapped with MAP_UNSYNCHRONIZED
          in one buffer was tried first: Adreno still waited (flush 44%). Fights not measured.
- [ ] Texture quality (options in Preferences through `dialog/extend.rs`). The source has
      no more colour than Glide gets: mission files hold each 256x256 page as a `Cbmp`
      resource with `PX16` (16-bit PlayStation 1555 pixels), a 256-entry 16-bit palette
      `PLUT` and a lookup table `LkUp`. Ideas, most useful first:
  - [x] Mipmaps and anisotropic filtering (2026-10-27): textures premultiplied by their
        coverage, filtered by the GPU (trilinear, anisotropic up to 16x); a primitive samples
        inside its texture rectangle, at most at the level where that spans 4 texels (pages
        are atlases). "Textures" in Preferences (REG_DWORD `TextureFilter`). Checked by the
        user in motion (2026-10-27)
  - [x] Debanding: tried and dropped (2026-10-27). A flash3kyuu-style filter (4 samples a
        few texels away, their mean where all are within ~1 step) wiped out the textures'
        fine 1-step grain (grass, ramps) and found no real bands: the game's textures are
        grainy by design, not smooth gradients. Only worth another look where banding is seen
  - [ ] An upscaling filter such as xBRZ (sharper edges than bilinear; a matter of taste)
- [x] Replacement textures (HD textures, 2026-10-28; `hd.rs`): every download (a whole page,
      or a band of rows the game changes later) is known by a hash of its texels; a PNG named
      by it in `game_files/Textures` replaces it: RGBA8, straight alpha as coverage (soft
      edges), up to 4x (all scaled to the largest's scale). Kept in their own texture array
      (32 layers of up to 1024x1024, mipmaps), the rest of a page that has replacements is the
      original scaled up on the GPU; the texel alpha the game blends with stays the original's.
      `FCOP_DUMP_TEXTURES=1` writes the originals to `Textures/dump`, `FCOP_HD=0` off.
      Measured in the first mission: 15 pages at start (all downloaded twice), then only the
      HUD's message icon (rows 208-255 of the page at TMU 0x1a0000, composed anew ~10 times a
      second, rarely the same: replaced only where a band repeats). Tested with all pages
      4x (lanczos, and tinted to see them used). Checked by the user (the robot painted pink)
- [x] Making replacement textures (2026-10-28; `export.rs`, `mission.rs`): the pictures of a
      page are not in the page; edge detection cut signs apart, the rectangles drawn at run
      time are only parts. The mission files tell what uses which part: models (`Cobj`, freely
      mapped sheets: the robot's upper body, M2C model 018, is one picture) and terrain
      (`Ctil`: its tiles take windows anywhere in large painted areas; joining windows that
      share 30% chained over whole pages, 90% gave thousands of windows, so close parts are
      one picture, mostly most of a page). `fcop export` cuts every page into these pictures
      (`pieces/<mission>_page<n>_<hash>/<what>_x_y_wxh.png`, `layout.png`), `fcop import`
      puts changed ones back (any size up to 4x; only changed ones, pictures overlap) into
      `<mission>_page<n>_<hash>.png`; the hash comes from the mission file. Checked: the robot's
      picture 4x and recoloured, imported: recoloured in the game; put back, import removed the
      page. A first try filtered skewed texture coordinates: it dropped 202 of 471 faces of
      the robot's page (user: "the robot's front has no rectangles"); only terrain is filtered
      now (garbage coordinates on tiles drawn in a colour). Upscaling alone is not enough
      (user): the textures are to be made anew
- [x] `<piece>.json` beside each piece (2026-10-28): its faces' corners as texture coordinates
      in the piece (0...1) and, for models, their positions on the model, for an AI to make the
      texture anew (user). Model y is up (the robot's legs, M2C model 019, lie below the origin;
      the world's y is up); a face once, a face a line
- [x] `tools/texview` (2026-10-28): navigator for the pieces' folders (user: hard to find
      one's way in them; the layout stays). Its own crate (egui, own Cargo.lock, not linked to
      fcop): folders | thumbnails | piece with UV grid, original beside it, place on the page,
      JSON; changed = differs from page.png as `fcop import` decides; files polled every second.
      Later perhaps: a 3D view of a model with its pieces, a button for `fcop import`
- [x] Sound export (2026-10-30; `sounds.rs`, `mission::streams`): `fcop export-sounds` writes
      the mission files' sounds to `game_files/Sounds/`, each different one once (1226 in all,
      644 different: every mission carries its own copy, often under another number; named
      `<first mission>_<name>.wav`, `sounds.txt` lists who uses each): effects (`Cwav`, already
      WAV files, 16-bit mono 22050 Hz, `wav<n>.wav`), spoken messages (`snds` after a `SWVR`
      naming the stream: u32 sample count, 8-bit mono 22050 Hz, `1_01_04.wav`) and the music
      (`MSIC` chunks outside the SHOCs: u16 block count, u16 block, u32 frames, 8-bit stereo
      interleaved, 14260 Hz: the game's buffer format, logged). LAX1, M4A1, OV, Un have no
      voices or music. Existing files are kept. No import yet
- [ ] Export: sprites, effects, the HUD (not in models or terrain), the other vertex lists of
      animated models
- [ ] Replacement textures: a switch in Preferences

- [x] German version (2026-11-02): recognised by SHA-256, US addresses moved by
      `data/map-de.txt` (`src/ver.rs`, `examples/vermap.rs`); UDF CD images (`src/iso.rs`).
      Plays like the US one (menu, missions, graphics, sound, input)
- [x] French version (2026-12-09): SHA-256 and `data/map-fr.txt`; installs from its CD image
      (launcher too), first mission plays. Its save dialog's unused slot "-VIDE-"
- [ ] German / French version: check our rows in Preferences / pause bar with the longer German
      texts; save games and network play between German and US untested (network likely
      incompatible)
- Languages (looked at 2026-12-07, nothing built, the user's choice): the "USA, Europe" CD
  (same files as the US ISO) is English only, its EXE has only `Legal_e.bmp` and no language
  switch. Each language was its own CD: the German one has its own EXE, febmp.bin, missions
  (German voices in `snds`, same chunks) and loading pictures; the videos are the same.
  A language choice would only pick between versions the player has.

### 2a. Modern graphics effects (Glide only, planned 2026-11-04)

The user's wish: ambient occlusion, dynamic lights, dynamic shadows, more to follow. Each is
a switch in our Advanced Graphics dialog (`extend::template`, button in 3DFX Options; REG_DWORD, an
`FCOP_...` override), off keeps the PlayStation look. The software renderer gets none.

**What the renderer has to work with.** The display list records (`walker.rs`) hold only
screen x/y (s16, 2560x1920 units) and colours; the walker gives every Glide vertex oow = 1.0
(0x439456: textures are affine, as on the PS1). There is no depth per vertex, no normal, no
world position, no depth buffer: the list is sorted in depth buckets, farthest first. Known:
the projection `sx = 1280 + x * 4096 / z` (times k for widescreen, `wide.rs`), its three
functions 0x453740 terrain vertex, 0x457340 object points (in place: {x, y, z, _} s16, z
probably left), 0x457140 sprites (all hooked already), a record's depth key at +0 until the
sort, the camera [0x511f48] (`fps.rs`, up to +0x88), the actors (0x50e428).

#### Step 0: depth and normals (needed by all three)

- [x] Camera-space z per vertex (2026-11-04, `ao.rs`): the simpler way, a table screen (x, y)
      -> z filled by the projection hooks, looked up per Glide vertex (~97% found; clipped
      vertices take the primitive's others; sprites none). Checked with `FCOP_GBUFFER=depth`.
      Original idea: find the code that copies projected points into records
      (callers of 0x457340 / 0x453740, writes at record +0x28...) and keep z beside each
      record: a parallel array indexed by (record - [0x499b0c]) / 0x38, 4 z values. Simpler
      first try, if that is too spread out: the projection hooks fill a table screen (x, y)
      -> z, and the Glide draw looks each vertex up (precise mode passes the record's units
      unchanged); vertices made by clipping or not found take the record's depth key.
      Check: a picture of the depth (`FCOP_GBUFFER=depth` shows it instead of the frame,
      read back with FCOP_SHOT).
- [x] Depth into a second attachment (RG32F: depth, mask; multisampled with MSAA), written by
      opaque and alpha-blended 3D batches (the game's solid geometry is SRC_ALPHA blended with
      alpha 1), the mask by additive / blended ones. No normals stored: the AO takes them from
      the depth. Planned at first: z as a vertex
      attribute; second and third colour attachments of the target (and of the MSAA
      buffer): view-space depth (R32F) and a normal (RG16F, octahedral), written only by
      opaque 3D records (`glColorMaski`, `glEnablei`/`glDisablei(BLEND, i)`, GL 3.0), not by
      blended ones or the HUD. Normals: per triangle on the CPU in `add` (three view-space
      points: x = (sx - 1280) * z / 4096 / k, y likewise), a flat attribute. A fourth
      attachment: the unlit texture colour (albedo, for step 2) and a mask where additive /
      transparent things were drawn (they should not be darkened or lit afterwards).
- [x] The hook point (`glide::post_3d` after the walker's 3D pass, per view in its clip
      window). Planned: the effects are applied to the 3D picture when the HUD starts (the
      walker reaches bucket 0, `walker.rs` draws it in its own calls), once per view (split
      screen: each half by its clip window), in `fps.rs`'s pictures too. A
      `glide::post_3d()` runs the passes on the target, the HUD is drawn over the result.
- [x] Bonus: perspective-correct textures (2026-11-06; box "Perspective-Correct Textures" in
      Advanced Graphics, REG_DWORD `PerspectiveTextures` default off: the affine warping is
      part of the PS1 look; `FCOP_PERSPECTIVE=0/1`). The vertex shader passes s/z, t/z, 1/z
      (noperspective), the fragment shader divides; only for textured primitives of the 3D
      picture whose vertices are all projected points (`ao::depths` says so; a clipped
      vertex borrows its z from the others and would warp the texture), flagged in the
      vertex mode (bit 3 of `vmode.z`). Seen at M2C's start: walls, trees, boxes and fences
      shift by a texel or so (the high camera makes the affine error small); no warping.
      Open: the user's look in motion, near the camera (walls, ramps).

#### Step 1: ambient occlusion (SSAO)

- [x] Done 2026-11-04 (`ao.rs`): half resolution, 12 samples on a disc (radius 400 object
      units, at most a quarter of the height in pixels), occlusion by how far each rises above
      the surface's plane, depth-aware blur and upsampling, full strength (made stronger after the user saw it: 2026-11-04). Planned: a
      full-screen pass at half resolution: per pixel ~12-16 samples in a hemisphere
      around its normal, compared with the depth texture (radius in world units, ~0.5 of a
      robot's height; fades with distance), then a depth-aware blur (two passes), then
      colour *= mix(1, ao, strength * (1 - mask)) on the full-resolution target.
- [x] Setting: Ambient Occlusion box in Advanced Graphics (REG_DWORD `AmbientOcclusion`,
      default off; later Low / High); `FCOP_SSAO=0/1`; `FCOP_GBUFFER=ao` shows it alone.
- [ ] Check at the M2C start and in a city mission with FCOP_SHOT (on/off pairs), at
      1920x1080 and 4K; cost with FCOP_FPS (aim: well under 1 ms). Done for M2C at 1920x1080:
      contact shadows at walls, under people and robots; ~0.4 ms (965 -> 690 fps unlimited).
      Open: a city mission, 4K, split screen, the user's look (strength, radius); foliage
      (keyed trees) is noisy
- Risks: z wrong where vertices were clipped at the near plane (holes, halos at the screen's
  edge); terrain tiles with the game's baked shading get darker on top of it (strength).

#### Step 2: dynamic lights

- [x] Done 2026-11-04 (`lights.rs`), as planned below; depth of glows that are sprites from
      the sprite projection 0x457140. The robots' police lights now colour the ground, walls and
      robot red/blue, muzzle flashes and rocket trails orange. Planned: sources without reverse
      engineering: every additive Glide primitive of the 3D picture
      (blend ONE, ONE or SRC_ALPHA, ONE: muzzle flashes, explosions, shots, glows) becomes a
      point light at its centre and depth, its colour = average texture colour times vertex
      colour, its strength and radius by its area. Merged when close, the strongest 32-64
      kept. They come and go with the game's effects, fps.rs's pictures included.
- [x] The pass after the AO; no albedo buffer: the picture itself stands in for it (times 1 +
      1.6 L), plus 0.12 L for dark surfaces; no tiles (32 lights at most). Planned: deferred
      lighting pass after SSAO: per pixel colour += albedo * Σ light * atten *
      max(N·L, 0), not where the mask is set; lights sorted into screen tiles if there are
      many. Strength setting.
- [ ] Later, with reverse engineering: lights the game knows itself (the robot's lights in
      its data +0x1c4 per `fps.rs`, street lamps, vehicles' headlights as cones), and a
      flicker for fires.
- [x] Setting: Dynamic Lights box in Advanced Graphics (REG_DWORD `DynamicLights`, default off);
      `FCOP_LIGHTS=0/1`; `FCOP_GBUFFER=lights`. Police lights flash red and blue (the game
      draws only red glows; blue added, own 0.25 s rhythm). Open: the user's look (strength, reach),
      explosions and other missions checked, split screen.

#### Step 3: dynamic shadows

- [x] Done 2026-11-04 (`shadows.rs`): sun shadows in the AO's half-resolution pass (16 steps,
      900 units, thickness max(220, 2% of z), 45% darker, blurred and applied with the AO), the
      strongest 8 dynamic lights blocked in the lights' pass (16 steps, fully, not faded toward the light). Sun toward (0.45, 1,
      -0.3) in the world, turned by the camera's matrix +0x58 (rows right / up / forward,
      16.16), noted per view by the projection hooks. One box "Shadows" (REG_DWORD `Shadows`,
      default off, `FCOP_SHADOWS=0/1`, `FCOP_GBUFFER=shadows`). Checked at the M2C start: the
      robot's shadow, the ramp's and walls' on the ground; 300 fps held at 1920x1080 with AO,
      lights and shadows. Open: the user's look (direction, length, strength), a sun per
      mission, the keyed trees are speckled (as with the AO), split screen.
      Planned: screen-space shadows. Per pixel a short ray march in view space toward the
      light through the depth texture (16 steps, a thickness assumed); shadowed: colour *=
      1 - strength. For a sun (a direction per mission, a table with a default from above;
      the camera's matrix turns it into view space) and for the 2-4 strongest dynamic
      lights of step 2 (explosions throw shadows). Contact shadows under robots, at walls and
      buildings. Limits: no shadows from things off screen or hidden behind others.
- [x] Shadow map for the sun (2026-11-14, `shadows.rs`; the user: the ray march's shapes could
      not be made out): the game's own triangles on screen with depth, drawn from the sun into
      a 4096² depth texture, looked up per pixel (3x3 PCF) in the AO's last pass; as
      nuclear_rust_strike's, without its ring. No cost measured (~640 fps either way, M2C
      start, 1920x1080). Open: things off screen cast nothing (nuclear_rust_strike's ring: the
      game's object lists drawn again zoomed out), the user's look (strength, softness).
      Ring step 1 done (2026-11-14, `shadows::actors_draw`): actors off the screen drawn
      again zoomed out, only casting; no cost measured. The user has not yet looked in the
      game whether shadows still pop in at the edge.
- [x] Ring step 2 (2026-11-15, `shadows::static_objects`): the static objects of 2 cells
      around the view's 5x5 window and the window's objects the game left out, drawn with
      model_draw alone (zoomed, only casting); details in CLAUDE.md.
      The user (2026-11-15): enemies off the screen cast no shadow. The zoom 0.5 reached only
      0.47 below the middle (y / z) and the game draws a face only with a point on the screen:
      now the ring's object test takes what casts into the view (sphere moved away from the
      sun) and its faces count as on the screen. ~3% cost at the M2C start. Still left out:
      faces with a point beside the camera at x / z > ~15 (s16), and objects at or behind
      the near plane.
      Next step maybe: effects/objects_draw 0x42dd90 (things in flight) in the ring.
- [x] 2026-11-19: `FAR` 12000 -> 40000 (the fade covered the upper half of the usual view:
      shadows faded in walking forward); cast-only records were culled by the screen's box in
      `walk.rs` (no off-screen caster ever reached the map); terrain ring (`terrain::ring`,
      cells of groups left out); cast-only records drawn last, caster buffer kept (~250 -> ~400
      fps with the map, Ultra, the user's savestate).
- [ ] Shadow map, open (2026-11-19, the user wants them noted; 1 and 2 first, together, both
      in `ShadowMap::render`, compared with the user's savestate before/after):
  1. [x] Edges crawled while moving (2026-11-20): the rect was fitted to the casters' bounds
     every picture. Now a square in steps of 2^(1/4), its corner on whole texels of a grid
     fixed in the world (the view's translation, camera +0x4c, taken out; camera space is
     20.12, object units / 16) and its axes fixed in the world (made in world space, taken
     into view space by the camera's matrix, x / k for widescreen): moving and turning alike.
  2. [x] Blurrier than needed (2026-11-20): x/y fitted to the casters' corners on the screen
     (the receivers), depth from every caster. On the user's savestate texels 2.8 instead of
     ~4.4 x 4.9 units; the far top of the picture still spans ~11600 units: cascades would
     be the next step.
  3. Nothing at or before the near plane casts (not projected); seldom with the camera from
     above (tall things close to it).
  4. The rings stop at 3/4 of the display list (`shadows::room`): in large scenes casters go
     missing unseen. A list of our own for the casters would end that.
  5. Faster: the cast-only records still go record -> walker -> `glide::add` -> depth lookup;
     the terrain ring knows the camera-space places exactly and could write its triangles
     straight into the casters (~0.05 ms now, small gain).
  Risk to watch: flat ground-layer tiles never cast (`terrain::ground`); where a step has no
  wall tile a shadow could have a hole.
- [ ] The sun's strength and direction: the user cannot judge them without seeing the
      differences. Planned: a comparison sheet, the same scene (shadow map, Ultra) rendered
      with several strengths (`SUN_STRENGTH` now 0.45) and sun directions (`SUN` now
      (0.45, 1, -0.3)) side by side; needs test keys for both.
      Switches there (2026-11-21): in a `--features cheats` build Shift+F11 / F12 step through 6 directions / 5 strengths while playing
      (`shadows::SUNS` / `STRENGTHS`, the choice logged). The user's pick per Crime War level
      is `shadows::LEVEL_SUNS` (by mission file; Precinct Assault keeps `SUN`); the cheats step
      on from a level's own until the next mission.
      Models' faces turned away from the camera cast too (2026-11-14, the user saw what
      nuclear_rust_strike had: the game culls them; `shadows::nclip`, ~300 a picture, cost
      within the measurement's noise of 0-15%). The dynamic lights keep the ray march. The user: a depth buffer (as
      nuclear_rust_strike's `zbuffer.rs`) not needed.
- [ ] Earlier ideas for shadow maps, two ways:
  - the game draws the scene a second time from a camera above the player along the sun
    (as `fps.rs` already reruns the render block, with the same care for random generators,
    visibility leftovers and the display list), its depth is the shadow map; per pixel the
    view-space position goes to world space (the camera's inverse) and into the sun's view.
    Costs a second game render per frame; the visibility pass culls by that camera
  - or our own: terrain (`Ctil`) and models (`Cobj`, placed by the actors' matrix +0x2c and
    position +0x50) drawn by us into a shadow map; independent of the game's renderer, but
    animated models (several vertex lists) and every kind of object have to be right
- [x] The game's own round shadows under objects (blend ZERO, 1 - SRC_ALPHA, one texture)
      are left out of the 3D picture while Shadows is on (`glide::add`, 2026-11-04).
- [x] Setting (2026-11-14, the user): Shadows Off / Screen-Space / Shadow Map (combo,
      `FCOP_SHADOWS=0/1/2`; the old box's on is Screen-Space) and Shadow Quality Low / Medium /
      High / Ultra as nuclear_rust_strike's (`FCOP_SHADOW_QUALITY`).

#### Step 4: knowing the effects (needed by steps 5-9)

- [x] Which primitive is which effect (2026-11-05, `effects.rs`): by its display list record,
      not by screen heuristics. In precise mode a record's x/y pairs (+0x28) are exactly the
      vertices `glide::add` gets; the walker hands the 3D picture's records over in order and
      each primitive finds its own by its first vertex (looking a few records ahead). Byte +6
      is the blend: 0 opaque, 1 alpha, 2 additive, 3 darkening. Effects are 2 and 3: a line
      is the laser, untextured ones glows (0x5b/0x5c: muzzle and lamp glows, vertex colours),
      textured ones by their texture rectangle's mean colour smoke (grey, or darkening:
      0xbc puffs, 0xdc rocket trail), fire (warm: fireballs) or energy (cool: muzzle flashes,
      the blue shock wave). A flat vertex attribute `effect` to the shader. No hash table
      needed so far; police lights still by `lights::police`'s pure red.
- [ ] Not all opaque / alpha-blended geometry finds its record (up to ~40% in some pictures:
      drawn split or clipped otherwise); effects did in the tests. Needed only if a later step
      wants the record of geometry.
- [ ] Reverse engineering, as far as needed: the game's particle/effect system (who adds the
      effect records; the emitter's place, speed, age). Needed for step 5's extra particles
      and for rockets' direction in step 7.
- [x] `FCOP_GBUFFER=effects` colours each kind (smoke grey, fire orange, glow yellow, laser
      magenta, energy cyan; the rest dark grey). Seen in the first mission. Open: the player's
      robot keeps some colour there (drawn outside the classified pass?).
- Learned 2026-11-05: a census by texture rectangle caught mostly models drawn again
  additively and the laser; "no corner is a projected point" caught level geometry. Type 5
  records (0x35, sprites in 640x480 units) are not the glows. The replay of a recording
  (`FCOP_INPUT=@file`) drifts (loading times shift the input; the robot gets stuck at
  walls): test with short scripts standing still, or the user plays with `FCOP_EFFECT_LOG=1`
  (records, blends and texture rectangles of blended primitives to `Textures/effects/`).

#### Step 5: better particles, soft particles, smoke

- [-] Soft particles: tried 2026-11-05 and dropped (the user agreed). Built with the depth
      attachment read while drawing (glTextureBarrier), effects faded by
      clamp((scene z - z) / reach, 0, 1). The game draws without a depth test (far to near), so
      its effects never cut hard lines into the ground or walls: nothing to soften. Its
      explosions sit right on the wall they hit, and those faded away nearly whole, even with a
      reach of 60. (A variant could hide effects the game sorts in front of a wall they are
      behind; not seen to happen.)
- [-] Smoke: tried 2026-11-07 and dropped (the user: it brings nothing). Effects of kind
      Smoke times a value-noise fbm made in the fragment shader, in their texture rectangle,
      turning and drifting. Learned: the game's smoke is small on the screen and already
      blotchy, so noise over it is hardly seen; a seed from the depth changed with every move
      (it flickered: seed by something that stays); octaves finer than ~2 pixels flicker on
      small puffs; a round edge of our own took away too much smoke, the large fog sprites
      most.
- [ ] More particles: our own extra smoke and sparks at the game's emitters (explosions,
      burning wrecks, rocket trails), simulated in Rust per game frame (`fps.rs` timing:
      by game time, so pictures in between move them evenly), drawn as sprites with the
      depth test of step 0. Count and lifetime by a setting (Off / Low / High).
- Order: sprites are blended in the game's depth order, ours have to go in by their z
  (drawn into the list's buckets, or sorted with the game's blended records at the HUD's
  start).

#### Step 6: lit smoke

- [x] Done 2026-11-05 (`glide.rs` fragment shader; box "Lit Smoke" in Advanced Graphics,
      REG_DWORD `LitSmoke` default on, `FCOP_LIT_SMOKE=0/1`, works only with Dynamic Lights):
      the game's smoke is additive (blend SRC_ALPHA, ONE; the alpha-blended textured records
      are level geometry: windows, railings, signs), so "lit" means tinted: an effect of kind
      Smoke (`effects.rs`) times 1 + `lights::SMOKE_STRENGTH` (4.0) * the light reaching it, by
      distance (falloff (1 - d/r)², no normal) plus half as much from lights behind it within
      1.5 reach sideways (forward scattering). The lights are the view's merged list of its
      last picture (`Lighting::run` gives them back, `Glide::smoke_lights` by scissor box), so
      a picture late. Seen on rocket trails (their puffs are Smoke: redder near the red
      ribbon, orange near explosions); grey explosion smoke was rare in the first mission.
      `effects::wanted` is on with the lights (the records give the kind).
- [x] Police lights as sources: done in step 2 (`lights::police`).
- [ ] Strongest in dark missions: a light's strength against the picture's brightness
      (the scene's mean, measured on a small mip of the target).
- [ ] Check in a mission with burning wrecks / lots of grey smoke.

#### Step 7: heat shimmer / distortion

- [x] Done 2026-11-05 (`heat.rs`; box "Heat Distortion" in Advanced Graphics, REG_DWORD
      `HeatDistortion` default off, `FCOP_HEAT=0/1`). No buffer of its own: the sources are
      a list, like the lights. Every effect of kind Fire, warm Glow (explosions' fireballs are
      untextured glows: yellow to orange vertex colours: not muzzle flashes, police lights, or
      lamps. A size limit (110 units) failed: lamps' glows measure 62 ... 121 units, a young
      fireball 18; telling them by colour (a lamp's stays, a fireball's fades) the user did
      not want. By where they come from: every glow is drawn by 0x4271c0; lamps' by a model's
      face primitive 0x428690 (a lamp post's light), explosions' by 0x43cbc0, 0x418080,
      0x418de0... (found by hooking every function that adds display list records). The hook
      `effects::glow_draw` marks the records a model's call adds: lights, not heat)
      or Smoke of a rocket's trail (records 0xd_, its 3D ribbon; grey clouds and fog, sprites
      0xbc, shimmered too: the user saw fog waver) with a depth gives one in `glide::add` (centre, z, radius 0.4 x its diagonal, at most 120
      units in the world: large smoke clouds shimmer only around their middle); ones at nearly
      the same place are one, the largest 32 kept (merging into one larger circle grew to
      half the screen). Pass at the HUD's start after the lights: the view's part of the
      picture copied (blit, resolved with MSAA), each pixel near a source reads the copy up to
      1/130 of the target's height off (two scrolling sine waves per axis, about 1.5 Hz, placed
      relative to the source's centre: fixed on the screen they ran past a moving source and
      looked faster in motion, and a phase by the source's place in the sorted list jumped;
      above fire the shimmer sits higher, is taller and rises), weight (1 - d/r)², not where the pixel's
      geometry is in front of the source, not from a sample much nearer than the pixel;
      pixels with less than 0.3 px offset are discarded (MSAA kept there).
- [ ] Explosion rings (a shock ring growing for ~0.3 s, then a fading shimmer): needs an
      explosion's age (a fire source appearing where none was, kept in world space).
- [ ] The user checks it in motion (stills show little); strength and size tuned then.

#### Step 8: height fog

- [-] Tried 2026-11-06 and dropped (the user: looked bad). Built in the drawing fragment
      shader: world height from the fragment's view-space position, exponential density above
      the mission's most common terrain height, closed-form integral, colour = the last
      frame's mean (the game clears to black, little sky). With the game's high camera looking
      down it was mostly a grey veil over the far half and low places. Learned: the camera's
      world -> view matrix is +0x58 (column 1 = world up in view space, stays when the camera
      turns; +0x28 turns with it), view space = world (20.12) >> 4, the camera ~3000 object
      units above the ground at M2C's start (ground -736).
#### Step 9: subtle bloom

- [x] First version 2026-11-06 (`bloom.rs`; box "Bloom" in Advanced Graphics, REG_DWORD
      `Bloom` default off, `FCOP_BLOOM=0/1`, `FCOP_GBUFFER=bloom` the glow alone): without
      HDR. In `glide::post_3d` after the heat shimmer: the view's picture copied, its bright
      part at half resolution (soft threshold 0.72, knee 0.2; where the depth attachment's
      mask says an additive effect was drawn the threshold goes down to 0.5 (0.3: the robot's transformation, drawn with additive effects over it, glowed whole); each pixel
      weighted 1 / (1 + brightness) against flicker), 6 levels down (13 taps), back up (3x3
      tent, each larger level weighted 1.45x more (1.6 was too much over all): the glow reaches around a bright thing, at first it stayed on the explosion itself), added at 0.35 of the bright part (0.12 too subtle, 0.6 and 0.45 too strong). Seen at M2C's start: the wall lamp and the robot's police
      lights glow. Open: the user's look in motion (explosions), strength; cost.
- [x] Brightness first: the target in RGBA16F (HDR, Texture Coloring's up to 2x not clipped
      before the end), else bloom has nothing above white to work with. Done with tone mapping
      (2026-11-14, `tonemap.rs`): Off / Soft / AgX / ACES in Advanced Graphics, the pass before
      the HUD ~39 µs, output 8-bit for every monitor; PlayStation Colors works with it too
      (first off with it; the user wanted it in, 2026-11-14). Seen at
      M2C's start: the wall lamps' pools stay orange instead of white. Open: the user's choice
      and look in motion; the dialog checked by hand.
- [ ] Source: the bright part of the 3D picture (soft threshold) plus the glowing effects
      (step 4's mask, so explosions and police lights bloom, bright walls barely). A mip
      chain down (5-6 levels, 13-tap filter) and back up (tent filter), added at low
      strength; HUD not bloomed. Then the shown frame's gamma as before.
- [ ] Setting: Bloom Off / On; `FCOP_BLOOM=0/1`.

#### Order of the post passes (at the HUD's start)

While drawing (per fragment): soft particles, lit smoke, height fog. At the HUD's start, over
the finished 3D picture (blended effects included, so these use step 0's mask to leave them
alone): SSAO -> dynamic lights -> shadows -> distortion -> bloom. Then the HUD, then the
gamma at the frame shown.

#### Performance of the effects (the user, 2026-11-05: the CPU is overloaded)

With AO, lights and shadows on, the CPU side cost far more than the GPU passes.
Measured 2026-11-05 (`FCOP_FPS=1 FCOP_PHASES=1`: µs a frame per phase; first mission at
1920x1080, unlimited frame rate, walking and shooting rockets): projected points kept ~130,
`glide::add` ~480 of which `ao::depths` ~240, `post_3d` (CPU side of the passes) ~260, lights
from glows up to ~180 in explosions; ~0.9 ms a picture in all. After the fixes below ~0.55 ms
(timers included); standing still 640-670 fps with the effects (was ~625), 750 without (the
rest of the gap is the GPU's passes).
- [x] `ao::point` / `ao::depths`: one thread-local table (the hooks and `glide::add` run on
      the game's thread), a fast hash instead of SipHash, no Mutex; `depths` writes into a
      buffer kept by `Glide` (no Vec per primitive).
- [x] `ao::depth_near`: the points sorted into cells of 160 units at the first call of a
      frame; it looks in the 3x3 cells around.
- [x] `ao::sprite_at`: the same table, no lock (sprites are few).
- [x] Uniform locations asked once per program (`gl::uniform`; ~37 driver calls a picture).
- [x] `glow_colour` / `Texture::average`: the mean per texture rectangle cached until the
      texture's next download.
- [ ] `post_3d` still ~190 µs: the driver's work for 5 draws with framebuffer switches.
- [ ] Projected points still ~100 µs (thousands of hook calls a frame, the hook overhead
      included).
- [ ] Lights: merging is bounded by 32 kept lights (O(n * 32)); fine so far.
- [ ] Pictures between frames (`fps.rs`): the projected points of the game's frame could be
      kept and moved instead of recomputed, or the effects' CPU work skipped for pictures
      when the frame rate is high (above the refresh rate the extra pictures are not seen).
- [x] Effects (step 4): classified only when `effects::wanted` (the walker hands records
      over only then).

#### Speed of the game thread (2026-11-13, tools and first steps from recomp_kit)

Measured with `FCOP_SAMPLE=1` (where the game thread spends its time) and `FCOP_STATS=1` (frames
a second and frame times in the window). The frame rate varies by about 10% from run to run:
small gains are measured with timers in the code, not by fps.
- [x] Sampler and frame time display (`sample.rs`, `stats.rs`).
- [x] Display list walker 0x4393e0 in Rust (`walk.rs`): the game's took ~25% of the game
      thread; ~490 -> ~645 fps standing in the first mission; `FCOP_WALK=check` compared 65536
      lists without a difference.
- [x] Glide vertices in one buffer filled through unsynchronized maps: `flush` ~185 -> ~155 µs
      a picture.
- [x] Guest memory at a fixed base (a constant in the code) and the hook index in the stub,
      from recomp_kit: ~657 -> ~688 fps.
- [x] Terrain pass in Rust (`terrain.rs`: 0x4534f0, 0x453740, 0x4537f0, 0x453930, 0x453e90):
      ~675 -> ~729 fps; `FCOP_TERRAIN=check` compared 524288 groups without a difference.
- [x] Bloom's levels attached in turn to one framebuffer (a framebuffer each: ~7 µs of the
      driver per switch): ~135 -> ~114 µs a picture.
- [-] The kit's x87 work (rounding inline, register cache): `rt_fpu_round` is not among the
      top 25 of the profile; not worth the lifter's changes here.
- [-] Present thread from recomp_kit (pictures shown by a thread of ours): slower here (692 ->
      638 fps), dropped.
- [-] NVIDIA's "Vulkan/OpenGL present method: prefer layered on DXGI swapchain" for fcop.exe
      (2026-11-14): slower, 792 -> 517 fps, the game thread then waited ~39% in SwapBuffers
      (was ~14%). Left on Auto.
- [ ] Left: SwapBuffers ~11%, `flush`'s
      state ~57 µs a picture (unchanged state sent again), the game's own code ~15-20% (the kit's
      fixed memory base and x87 work).

#### Depth buffer and AO noise (2026-11-17, in progress, branch feat/depth-buffer)

- [x] AO: AO and the screen-space sun in two channels (RG8), each blurred along its surface
      (1/z predicted by its slope), upsampled without mixing across depth edges; normals from
      the side whose two pixels continue best (decals' rims gave a dark ring); occluders read
      from a quarter-size nearest-depth map (lattices flickered). The user: still noisy "vorne
      am Gebäude" (the building's front) in motion; not seen in our stills. Next idea: temporal
      accumulation with reprojection (camera [0x511f48] matrix and position per view).
- [x] `zbuffer.rs`: a real GPU depth test (REG_DWORD `DepthBuffer`, default on, Advanced
      Graphics, `FCOP_ZBUFFER`), terrain records drawn first (`walker.rs`), writers' depth
      0.1% farther (`FCOP_ZSLACK`). Fixed the decal wedge in the user's savestate (oil stain,
      `savestate.bin` 2026-11-17 21:55, the first mission's start area; test: fresh start
      "8000:click@484,303 16000:load 17000:Up*2500", FCOP_NO_VIDEO=1).
- [ ] **The user still sees Z-fighting** (2026-11-17, not located yet: ask for the place or a
      savestate there). Suspects: coplanar model faces (writers, LEQUAL with slack), test-only
      primitives with borrowed depth, terrain records drawn first now covering things the
      game drew under them on purpose, MSAA sample depth vs. the depth-only pass.
- [x] Found one (2026-11-17, savestate turning right): the pipe into the green pool was cut
      at the liquid. Semi-transparent terrain tiles (alpha 0x80 = 0.502) passed the depth-only
      pass's alpha >= 0.5 and wrote depth; the pipe's end lies 1-5% of its depth below the
      surface. Threshold now 0.75: translucent surfaces only test.
- [x] Second (2026-11-17, savestate beside the pickup box, only at high frame rates): a ground
      vertex and a box vertex projected to the same 2560x1920 unit; `ao::depths` gave the ground
      triangle the box's z (nearer the reference), it tipped forward and painted over the box's
      front for a picture. Points now carry ground/model; the primitive's sure corners decide.
- [x] Third: the fog by the pool turned the picture dark walking toward it (green mean 76
      instead of 82). Not the depth test (off per blend: no change) but terrain first: the
      game draws the fog's semi-transparent layers before the near ground, which painted over
      them; moved behind all the ground they lay over it. Semi-transparent records (type bit
      3) now keep their place among the terrain's (81.8). Vertex alpha says nothing: nearly
      every primitive has some below 255.
- [x] Fourth: that made oil on the ground flicker (a decal of semi-transparent records, 0xac,
      painted over by the ground the buckets put after it). The real cause of the dark fog:
      `effects::record_of` looked only 16 records ahead; with the terrain moved first the
      fog's smoke records lay farther and were not found, so Lit Smoke left them unlit (with
      lights or lit smoke off the order made no difference). Now a sorted index finds the
      first ahead; everything but the terrain goes after it again (fog 85.3 as without the
      depth buffer, oil whole in every picture).
- [x] Savestates load however the mission was started (FCOPSAV3: object kinds and sound
      buffer table; files and events adopt the saved handles; FCOPSAV2 still loads).
- [ ] First person (`FCOP_CAMERA=first`): the user expects the depth buffer to fix its drawing
      problems; one short run did not crash. Still off the camera key.
- Tried and dropped: ground tiles sorted by their farthest corner (`terrain.rs`): "richtige
  Z-Probleme" (the user).

#### Ideas after these (the user: "more to come")

Tone mapping (with step 9's HDR target), FXAA/SMAA as an alternative to MSAA, colour grading,
motion blur from the interpolated actors, sharper sprites (perspective-correct, replacement
textures), wet streets / reflections in dark missions.

### 3. Smaller open points

- [x] Gamepad vibration (issue #62, the user 2026-12-02; done 2026-12-03, `rumble.rs`). The PC
      version has none to restore: joy_init 0x412590 asks each pad for DIDC_FORCEFEEDBACK (flag
      [0x49fe38]); 0x4128a0 makes three DirectInput effects, but nothing ever starts them. So it
      is the PS1 version's, from its EXE (SLUS_007.39 on the user's PS1 image, the same SHA-256
      as the community reference `FutureCop-PS1-Rumble-Reference`, checked against it): only
      the transform (small motor) and damage (h, decayed by the camera, large motor h + 90)
      turn a motor on, plus the Vibration option's moment; a 1 s deadline per request; pause
      stops all. No gunfire rumble (the review was wrong: the PS1 sends zeros while firing).
      Checked by script: `hurt` gives h 450 and requests 524, 508 ... down 16 a frame, then
      0 after the overshoot; a transform keeps small on 51 frames (1.36 s; the PS1 1.30 s); a
      hit during a transform waits for its end (special camera, as the reference's C03).
      Not yet tried on a real pad (gilrs' force feedback for Xbox and others, the DualSense's
      output report over USB and Bluetooth). Perhaps later: a strength setting.
      Advanced Rumble (the user 2026-12-03, ours, off by default): explosions (area_damage
      0x42f170) and firing (player_weapon_fire 0x458ed0), by the weapon's reload time, four
      weapons by their id. Destroyed things (actor_destroy 0x41a2c0, the user: buildings
      blowing up on their own do no area damage) by their max health and distance. All 12 weapons fired by script (unlock cheat, the menu's arrows)

- [x] Debug cheats (`cheats.rs`, 2026-10-27): `win`, `lose`, `health`, `ammo` by name in
      FCOP_INPUT and on Shift+F1...F4 in a `--features cheats` build. Ideas: invulnerable
- [x] Test cheats (`--features cheats`, 2026-11-18): `pa_win` (Shift+F9, Precinct Assault won
      by player 1, score screen and next level as the game does) and `unlock` (Shift+F10, in the
      menu: every Precinct Assault level up to 10 and every Crime War mission selectable)
- [x] Savestates, stage 1 (`savestate.rs`, 2026-11-06; test tool): cheats `save` / `load`
      (Shift+F7 / F8, or by name in FCOP_INPUT), one slot in memory, same mission and run.
      Guest memory (EXE pages, main stack and TIB, heap with its bookkeeping: 22 MB in the first
      mission, 3 ms / 1 ms), registers, the guest's clock; in the frame wait, where the host's
      call chain is the same each frame. Checked by script: the robot is back where saved,
      twice, and plays on. Not kept: Glide's textures, sounds playing, kernel objects, files.
      Stage 2 (2026-11-06): written to `savestate.bin` in the game folder, loads after a
      restart when the mission started the same way: a fingerprint of the host's state at the
      mission's first frame (heap blocks, kernel objects, sound buffers, Glide textures) must
      match. Checked by script: saved in one run, loaded in a fresh one (twice). Not yet tried:
      a mission reached another way (another menu path, a save game loaded): refused if the
      fingerprint differs; textures uploaded again would lift that

- [x] Bug (user, 2026-10-27): after a won level the menu was not drawn again (the mission's
      loading bar stayed on it; seen by the user as the pause menu's purple background too).
      The game redraws its menu at WM_PAINT after the reward video ends; we never sent
      WM_PAINT. Now `user32` keeps a dirty flag per window (fixed 2026-10-27)
- [x] Bug (user, 2026-10-27): saves had no name and showed as -EMPTY-: the slot combo box
      (CBS_DROPDOWN) is where the name is typed, and ours could not be typed into. Fixed
      2026-10-27; saving and loading checked by script (progress comes back)
- [x] Bug (issue #6, 2026-11-01): Precinct Assault's score screen in split screen with
      widescreen was cut to player 1's half. It is drawn in game state 0xd by 0x4080a0 and one
      0x40ca10(1) after the views; `walker.rs` gave its HUD the left half's view. In state 0xd
      the HUD now gets the centred 4:3 view. Reproduced with `poke@511fb8=d` in a 2-player
      Precinct Assault (menu: 5000 click 506,47 / 7000 click 506,77 / 9000 click 484,303)
- [x] Bug (user, 2026-11-03): with much text on screen in play the widescreen HUD went 4:3
      (centred): `hud_sides` kept everything centred from 64 glyphs on, meant for the score
      screen. Now only game state 0xd (the score screen) keeps the HUD centred
- [x] Network play (user, 2026-10-27): Host Game and Join Game. `dplay.rs`: IDirectPlay4A
      from CoCreateInstance, sessions found by UDP (broadcast, this computer, or the address
      typed into our field in the Join dialog), messages over TCP through the host. Checked
      2026-10-27 with two instances on one computer: hosting, finding, joining (also by typed
      address), the shared menu (Precinct Assault, 2 players), the mission on both, the host
      back at its dialog when the other leaves
- [x] Network play between two computers: works (user, 2026-10-27). Windows asks to let
      the host through its firewall (TCP and UDP port 47624) the first time it listens
- [x] Network play follows the Frame Rate setting (2026-10-27): `fps.rs` also draws in
      the network loop's waits (0x406b20, the joiner's wait for the host's frame too) and
      knows its two-view frame 0x4076d0; two instances unlimited: ~950 / ~1600 fps instead of 75.
      Pictures are placed by game time (the network game's frames come in pairs, 8+0 / 7+1
      ticks; between frames the client's pictures stood still and felt like 37 fps, user):
      measured, the robot's speed per tick is now even on both sides. A pair's frames do not
      move things in step with their ticks (a 1-tick frame hardly moves them), which showed
      as ghosting on the host, worse at 300 fps (user): only frames 8 ticks after the last
      kept are kept. Measured at 300 fps: robot and camera speed within 1-2% of the
      neighbouring pictures, host and client
- [x] Walls and terrain shook on the host (user, 2026-10-27: static things only, robots and
      vehicles fine): the two-view frame 0x4076d0 runs the visibility pass 0x452880 before the
      render block, with the real camera, then draws with the shown (interpolated) one; its own
      picture now runs the pass again (what it leaves for the logic put back at 0x4114c0)
- [x] The client looked like a low frame rate, blurred (user): in a network game each computer
      shows only its own player's view ([0x511fa0] & 0xf, 0x40ca10 skips the other's display
      list); the client's is view 1. Its pictures drew view 0 (no triangles at all, the last
      frame stayed), and its own frames' view 1 was not interpolated. Now the local view
      (checked by reading the rendered frame back: the client's picture moves every frame)
- [x] A dialog list without items crashed on the arrow keys (clamp(0, -1))
- [x] Network play: "Lost Net Synchronization" (user, 2026-10-27, with the higher frame
      rate). The game compares the random generators' indices; pictures changed the
      generators' tables and the views' centres (0x4a39b8, from the visibility pass), which the
      next frame's logic uses to wake objects (0x42e570), so it depended on when pictures were
      drawn. Both kept now: two instances with movement and screenshots stayed identical for
      2779 frames (actors compared every frame). Before, the joining computer's picture
      alternated between two views after the loss

- [x] Effects volume 0 was still audible (user, 2026-10-27): the game's curve 0x4318e0 went
      only down to -16.7 dB. Hooked: amplitude in proportion, 0 silent (checked by ear)

- [ ] FPU exception bits (status word bits 0-5) are not modelled (0x47c070, 0x469f60)
- [ ] Difftest: Linux support (demand paging uses a Windows exception handler)
- [ ] Difftest: start from a memory snapshot of the running game, so the 189 untested
      functions get tested
- [ ] Difftest: trace mode that finds the first diverging instruction (the old project had one)
- [x] Start time (2026-10-28): functions compiled on every core (5.5 s -> 1.2 s), the machine
      code kept in `game_files/FCopLAPD/compiled.bin` (later starts ~0.13 s)
- [-] Performance: x87 TOP known at compile time, fewer flag/state stores: not worth it
      (2026-11-13, "Speed of the game thread": the FPU is hardly in the profile)
