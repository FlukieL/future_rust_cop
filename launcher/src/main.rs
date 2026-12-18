//! fcop's launcher (egui): installs the game from a disc image, edits the game's settings
//! (`game_files/FCopLAPD/registry.txt`), backs up saves, runs the texture and sound tools and
//! starts the game. Its own settings in `fcop-launcher.cfg` beside it (`fcop::launcher`).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod theme;

use eframe::egui::{self, ComboBox, RichText, Sense, vec2};
use fcop::launcher::{self, Settings};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};
use theme::{button, display, pill, section};

const TABS: [&str; 6] = ["General", "Video", "Audio", "Gamepad", "Saves", "Tools"];
const MSAA: [(u32, &str); 4] = [(0, "Off"), (2, "2x"), (4, "4x"), (8, "8x")];
const FILTER: [(u32, &str); 6] = [(0, "Original"), (1, "Trilinear"), (2, "Anisotropic 2x"), (4, "Anisotropic 4x"), (8, "Anisotropic 8x"), (16, "Anisotropic 16x")];
const GAME: &str = if cfg!(windows) { "fcop.exe" } else { "fcop" };

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(concat!("Future Cop: L.A.P.D. - Launcher v", env!("CARGO_PKG_VERSION")))
            .with_inner_size([780.0, 620.0])
            .with_min_inner_size([700.0, 560.0])
            .with_icon(fcop::icon::rgba().map(|(rgba, width, height)| egui::IconData { rgba, width, height }).unwrap_or_default()),
        ..Default::default()
    };
    eframe::run_native("fcop-launcher", options, Box::new(|cc| {
        theme::install(&cc.egui_ctx);
        Ok(Box::new(App::new(&cc.egui_ctx)))
    }))
}

/// The launcher's folder: its settings, backups and the game program beside it.
fn launcher_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_else(|| PathBuf::from("."))
}

/// The folder holding `game_files` (the launcher's, else the current folder when that has one).
fn root() -> PathBuf {
    let dir = launcher_dir();
    if !dir.join("game_files").is_dir() && Path::new("game_files").is_dir() { PathBuf::from(".") } else { dir }
}

fn game_dir() -> PathBuf {
    root().join("game_files").join("FCopLAPD")
}

/// The game's settings the launcher edits (registry.txt).
struct Game {
    size: u32,
    rate: u32,
    msaa: u32,
    filter: u32,
    vsync: bool,
    show_fps: bool,
    fullscreen: bool,
    skip_intro: bool,
    /// Vibration, Vibration2, AdvancedRumble, AdvancedRumble2
    rumble: [bool; 4],
    steam_input: bool,
    /// effects, music, movies (0...127, the game's Settings key)
    volume: [u32; 3],
    /// menu music tracks: name, on
    tracks: Vec<(String, bool)>,
}

impl Game {
    fn load(game: &Path) -> Result<Game, String> {
        let values = launcher::game_registry(game).map_err(|e| format!("Cannot read the game's settings: {e}"))?;
        let audio = launcher::game_registry_section(game, "Settings").map_err(|e| format!("Cannot read the audio settings: {e}"))?;
        let get = |k: &str, d| values.get(k).copied().unwrap_or(d);
        let on = |k: &str, d| get(k, d) & 0xff != 0;
        let volume = |k: &str| audio.get(k).copied().unwrap_or(63).min(127);
        let tracks = fcop::platform::menumusic::catalog(game)
            .into_iter()
            .map(|(name, default)| {
                let on = get(&fcop::platform::menumusic::key(&name).to_ascii_lowercase(), default as u32) != 0;
                (name, on)
            })
            .collect();
        Ok(Game {
            size: get("rendersize", 0),
            rate: get("framerate", 0),
            msaa: get("msaa", 4),
            filter: get("texturefilter", 16),
            vsync: on("vsync", 1),
            show_fps: on("showfps", 0),
            fullscreen: on("fullscreen", 0),
            skip_intro: on("skipintro", 0),
            rumble: [on("vibration", 1), on("vibration2", 1), on("advancedrumble", 0), on("advancedrumble2", 0)],
            steam_input: on("steaminputcompatibility", 0),
            volume: [volume("sfxvolume"), volume("musicvolume"), volume("movievolume")],
            tracks,
        })
    }

    fn save(&self, game: &Path) -> Result<(), String> {
        let mut values: Vec<(String, u32)> = [
            ("RenderSize", self.size),
            ("FrameRate", self.rate),
            ("Msaa", self.msaa),
            ("TextureFilter", self.filter),
            ("VSync", self.vsync as u32),
            ("ShowFps", self.show_fps as u32),
            ("Fullscreen", self.fullscreen as u32),
            ("SkipIntro", self.skip_intro as u32),
            ("Vibration", self.rumble[0] as u32),
            ("Vibration2", self.rumble[1] as u32),
            ("AdvancedRumble", self.rumble[2] as u32),
            ("AdvancedRumble2", self.rumble[3] as u32),
            ("SteamInputCompatibility", self.steam_input as u32),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        values.extend(self.tracks.iter().map(|(name, on)| (fcop::platform::menumusic::key(name), *on as u32)));
        let values: Vec<_> = values.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        launcher::write_game_settings(game, &values).map_err(|e| format!("Cannot save the game's settings: {e}"))?;
        let audio = [("SfxVolume", self.volume[0]), ("MusicVolume", self.volume[1]), ("MovieVolume", self.volume[2])];
        launcher::write_game_settings_section(game, "Settings", &audio).map_err(|e| format!("Cannot save the audio volumes: {e}"))
    }
}

/// What a background task reports.
enum Msg {
    Progress(String),
    Done(String),
    Launched,
    Discovered(PathBuf),
}

/// An action waiting for the player's yes.
#[derive(Clone, Copy)]
enum Ask {
    Reload,
    Restore,
    ResetPad,
    Import,
}

struct App {
    tab: usize,
    settings: Settings,
    game: Option<Game>,
    resolutions: Vec<(u32, String)>,
    backups: Vec<String>,
    backup: usize,
    status: String,
    busy: bool,
    launched: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    ctx: egui::Context,
    ask: Option<Ask>,
    report: Option<String>,
}

impl App {
    fn new(ctx: &egui::Context) -> App {
        let (tx, rx) = channel();
        let settings = Settings::load(&launcher_dir());
        let mut app = App {
            tab: 0,
            settings,
            game: None,
            resolutions: Vec::new(),
            backups: Vec::new(),
            backup: 0,
            status: "Ready.".into(),
            busy: false,
            launched: false,
            tx,
            rx,
            ctx: ctx.clone(),
            ask: None,
            report: None,
        };
        app.reload();
        app.refresh_backups();
        if app.settings.iso.is_empty() {
            let (tx, ctx) = (app.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                if let Ok((Some(pc), _)) = fcop::setup::discover_launcher_images(&launcher_dir()) {
                    let _ = tx.send(Msg::Discovered(pc));
                    ctx.request_repaint();
                }
            });
        }
        app
    }

    fn reload(&mut self) {
        // before the first start too: the folder the game will be installed in (defaults while
        // it has no registry.txt; made when the settings are saved, the install keeps them)
        match Game::load(&game_dir()) {
            Ok(g) => {
                self.resolutions = resolutions(g.size);
                self.game = Some(g);
            }
            Err(e) => {
                self.game = None;
                self.status = e;
            }
        }
    }

    fn refresh_backups(&mut self) {
        self.backups = launcher::list_backups(&launcher_dir().join(launcher::BACKUP_DIR));
        self.backup = self.backup.min(self.backups.len().saturating_sub(1));
    }

    fn save(&mut self) -> bool {
        if let Err(e) = self.settings.save(&launcher_dir()) {
            self.status = format!("Cannot save the launcher's settings: {e}");
            return false;
        }
        if let Some(g) = &self.game {
            if let Err(e) = std::fs::create_dir_all(game_dir()) {
                self.status = format!("Cannot make {}: {e}", game_dir().display());
                return false;
            }
            if let Err(e) = g.save(&game_dir()) {
                self.status = e;
                return false;
            }
        }
        self.status = "Settings saved.".into();
        true
    }

    /// A task on its own thread; its result comes back as `Msg`.
    fn run(&mut self, what: &str, task: impl FnOnce(&Sender<Msg>, &egui::Context) -> Result<Msg, String> + Send + 'static) {
        self.busy = true;
        self.status = what.into();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let msg = task(&tx, &ctx).unwrap_or_else(Msg::Done);
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
    }

    /// Install when needed, prepare the compiled game, start it.
    fn play(&mut self) {
        if !self.save() {
            return;
        }
        let options = self.settings.clone();
        self.run("Preparing game files...", move |tx, ctx| {
            let progress = |s: &str| {
                let _ = tx.send(Msg::Progress(s.into()));
                ctx.request_repaint();
            };
            let binary = launcher_dir().join(GAME);
            if !binary.is_file() {
                return Err(format!("Game program not found: {}", binary.display()));
            }
            let root = root().join("game_files");
            let exe = if root.join("FCopLAPD").join("FCopLAPD.exe").exists() {
                installed(&root)?
            } else {
                if options.iso.trim().is_empty() {
                    return Err("Choose a PC game disc image or folder first (General).".into());
                }
                progress("Installing the game...");
                fcop::setup::install_launcher_image(Path::new(&options.iso), &root)?
            };
            if options.music_enabled && !root.join("PS1").join("FE.MIS").is_file() {
                if options.music_path.trim().is_empty() {
                    return Err("Choose a PlayStation disc or FE.MIS, or switch the PlayStation music off (Audio).".into());
                }
                fcop::setup::install_launcher_music(Path::new(&options.music_path), &root)?;
            }
            progress("Checking the compiled game...");
            let validate = || run_command(&binary, &["--validate-cache".as_ref(), exe.as_os_str()]);
            if validate().is_err() {
                progress("Compiling the game, this takes a moment...");
                run_command(&binary, &["--prepare".as_ref(), exe.as_os_str()])?;
                validate().map_err(|e| format!("Compiling gave no usable result: {e}"))?;
            }
            let mut cmd = Command::new(&binary);
            cmd.arg("--cache-only").arg(&exe).env_remove("FCOP_COUNT");
            options.apply_env(&mut cmd);
            cmd.spawn().map_err(|e| format!("Cannot start the game: {e}"))?;
            Ok(Msg::Launched)
        });
    }

    fn tool(&mut self, command: &'static str) {
        self.run("Running...", move |_, _| {
            let root = root().join("game_files");
            let missions = installed(&root)?.parent().unwrap().join("missions");
            match command {
                "export" => fcop::export::export(&missions, &root.join("Textures"))?,
                "import" => fcop::export::import(&missions, &root.join("Textures"))?,
                _ => fcop::sounds::export(&missions, &root.join("Sounds"))?,
            }
            Ok(Msg::Done(match command {
                "export" => "Textures exported to game_files/Textures.".into(),
                "import" => "Textures imported.".into(),
                _ => "Sounds exported to game_files/Sounds.".into(),
            }))
        });
    }

    fn confirmed(&mut self, ask: Ask) {
        let backups = launcher_dir().join(launcher::BACKUP_DIR);
        let result = match ask {
            Ask::Reload => {
                self.reload();
                Ok("Game settings read again.".into())
            }
            Ask::Restore => match self.backups.get(self.backup) {
                Some(name) => launcher::restore_backup(&backups, name, &game_dir())
                    .map(|n| format!("Restored {n} files; the previous ones were backed up.")),
                None => Ok("Choose a backup first.".into()),
            },
            Ask::ResetPad => launcher::reset_gamepad_bindings(&game_dir(), &backups).map(|n| format!("Reset {n} gamepad binding files.")),
            Ask::Import => {
                self.tool("import");
                return;
            }
        };
        self.status = result.unwrap_or_else(|e| format!("Failed: {e}"));
        self.refresh_backups();
        if matches!(ask, Ask::Restore) {
            self.reload();
        }
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(theme::spaced("Future Cop")).font(display(26.0)).color(egui::Color32::WHITE));
            ui.label(RichText::new(theme::spaced("L.A.P.D.")).font(display(26.0)).color(theme::CYAN));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(concat!("v", env!("CARGO_PKG_VERSION"))).font(display(12.0)).color(theme::TEXT_DIM));
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let w = (ui.available_width() - 8.0 * 5.0) / 6.0;
            for (i, name) in TABS.iter().enumerate() {
                if pill(ui, name, vec2(w, 32.0), self.tab == i).clicked() {
                    self.tab = i;
                }
            }
        });
    }

    fn general_tab(&mut self, ui: &mut egui::Ui) {
        section(ui, "Game");
        ui.label(RichText::new("PC disc image (.iso, .bin, .img) or a folder with the game (a copied CD, an installed game): installed at the first Play, never changed.").color(theme::TEXT_DIM));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.settings.iso).desired_width(ui.available_width() - 260.0).hint_text("No image or folder chosen"));
            if button(ui, "Image").clicked()
                && let Some(p) = rfd::FileDialog::new().add_filter("Disc image", &["iso", "bin", "img"]).pick_file()
            {
                self.settings.iso = p.display().to_string();
            }
            if button(ui, "Folder").clicked()
                && let Some(p) = rfd::FileDialog::new().pick_folder()
            {
                self.settings.iso = p.display().to_string();
            }
        });
        if game_dir().join("FCopLAPD.exe").is_file() {
            ui.label(RichText::new(format!("Installed in {}", game_dir().display())).color(theme::TEXT_DIM));
        } else {
            ui.label(RichText::new("Not installed yet: the settings in the other tabs can be made now, the game starts with them.").color(theme::TEXT_DIM));
        }
        ui.add_space(6.0);
        section(ui, "Start");
        if let Some(g) = &mut self.game {
            ui.checkbox(&mut g.skip_intro, "Skip the intro videos");
        }
        ui.checkbox(&mut self.settings.alternative_menu, "Modern UI (Preview)")
            .on_hover_text("Works better with controllers and handhelds.");
    }

    fn video_tab(&mut self, ui: &mut egui::Ui) {
        let Some(g) = &mut self.game else { return not_installed(ui) };
        section(ui, "Display");
        row(ui, "Resolution", |ui| {
            let shown = self.resolutions.iter().find(|r| r.0 == g.size).map_or("", |r| r.1.as_str()).to_string();
            ComboBox::from_id_salt("resolution").selected_text(shown).height(320.0).show_ui(ui, |ui| {
                for (v, name) in &self.resolutions {
                    ui.selectable_value(&mut g.size, *v, name);
                }
            });
        });
        row(ui, "Frame rate limit", |ui| {
            ComboBox::from_id_salt("rate").selected_text(rate_name(g.rate)).show_ui(ui, |ui| {
                for &r in fcop::platform::fps::CHOICES {
                    ui.selectable_value(&mut g.rate, r, rate_name(r));
                }
            });
        });
        row(ui, "", |ui| {
            ui.checkbox(&mut g.fullscreen, "Fullscreen");
            ui.add_space(24.0);
            ui.checkbox(&mut g.vsync, "V-Sync");
        });
        row(ui, "", |ui| {
            ui.checkbox(&mut g.show_fps, "Show frame rate");
        });
        ui.add_space(6.0);
        section(ui, "Quality");
        row(ui, "Anti-aliasing", |ui| choice(ui, "msaa", &mut g.msaa, &MSAA));
        row(ui, "Texture filtering", |ui| choice(ui, "filter", &mut g.filter, &FILTER));
        ui.label(RichText::new("More effects are in the game: Preferences, Advanced Graphics.").color(theme::TEXT_DIM));
    }

    fn audio_tab(&mut self, ui: &mut egui::Ui) {
        let Some(g) = &mut self.game else { return not_installed(ui) };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            section(ui, "Volume");
            for (i, name) in ["Sound effects", "Music", "Movies"].into_iter().enumerate() {
                row(ui, name, |ui| {
                    ui.add(egui::Slider::new(&mut g.volume[i], 0..=127).show_value(false));
                });
            }
            ui.add_space(6.0);
            section(ui, "Menu music");
            ui.label(RichText::new("The menus play the chosen tracks at random.").color(theme::TEXT_DIM));
            if g.tracks.is_empty() {
                ui.label(if game_dir().join("missions").is_dir() { "No tracks found." } else { "The tracks are listed once the game is installed." });
            }
            let half = g.tracks.len().div_ceil(2);
            ui.columns(2, |cols| {
                for (i, (name, on)) in g.tracks.iter_mut().enumerate() {
                    cols[if i < half { 0 } else { 1 }].checkbox(on, name.as_str());
                }
            });
            ui.add_space(6.0);
            section(ui, "PlayStation menu music");
            ui.checkbox(&mut self.settings.music_enabled, "Use the PlayStation menu track");
            ui.add_enabled_ui(self.settings.music_enabled, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.settings.music_path).desired_width(ui.available_width() - 150.0).hint_text("PS1 disc image or FE.MIS"));
                    if button(ui, "Browse").clicked()
                        && let Some(p) = rfd::FileDialog::new().add_filter("PS1 image or FE.MIS", &["iso", "bin", "img", "mis"]).pick_file()
                    {
                        self.settings.music_path = p.display().to_string();
                    }
                });
            });
        });
    }

    fn gamepad_tab(&mut self, ui: &mut egui::Ui) {
        let Some(g) = &mut self.game else { return not_installed(ui) };
        section(ui, "Vibration");
        egui::Grid::new("rumble").num_columns(3).spacing([28.0, 12.0]).show(ui, |ui| {
            ui.label("");
            ui.label(RichText::new("Player 1").color(theme::CYAN));
            ui.label(RichText::new("Player 2").color(theme::CYAN));
            ui.end_row();
            ui.label("Vibration (as on the PlayStation)");
            ui.checkbox(&mut g.rumble[0], "");
            ui.checkbox(&mut g.rumble[1], "");
            ui.end_row();
            ui.label("Advanced Rumble (explosions, firing)");
            ui.checkbox(&mut g.rumble[2], "");
            ui.checkbox(&mut g.rumble[3], "");
            ui.end_row();
        });
        ui.add_space(6.0);
        section(ui, "Controllers");
        ui.checkbox(&mut g.steam_input, "Steam Input: prefer non-Sony controllers");
        ui.label(RichText::new("Hides Sony pads while another pad is there (Steam's copy of the same pad).").color(theme::TEXT_DIM));
        ui.checkbox(&mut self.settings.pad_log, "Controller diagnostics (written to fcop.log)");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if button(ui, "Reset bindings").clicked() {
                self.ask = Some(Ask::ResetPad);
            }
            ui.label(RichText::new("Change single buttons in the game: Preferences, Gamepad.").color(theme::TEXT_DIM));
        });
    }

    fn saves_tab(&mut self, ui: &mut egui::Ui) {
        section(ui, "Backups");
        ui.label(RichText::new("Saves, settings and bindings, kept in fcop-backups beside the launcher. Close the game first.").color(theme::TEXT_DIM));
        ui.horizontal(|ui| {
            if button(ui, "Back up now").clicked() {
                let backups = launcher_dir().join(launcher::BACKUP_DIR);
                self.status = match launcher::backup_saves(&game_dir(), &backups) {
                    Ok(p) => format!("Backup made: {}", p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned())),
                    Err(e) => format!("Backup failed: {e}"),
                };
                self.refresh_backups();
                self.backup = 0;
            }
        });
        ui.horizontal(|ui| {
            let shown = self.backups.get(self.backup).cloned().unwrap_or_else(|| "No backups yet".into());
            ComboBox::from_id_salt("backups").selected_text(shown).width(320.0).show_ui(ui, |ui| {
                for (i, name) in self.backups.iter().enumerate() {
                    ui.selectable_value(&mut self.backup, i, name);
                }
            });
            ui.add_enabled_ui(!self.backups.is_empty(), |ui| {
                if button(ui, "Restore").clicked() {
                    self.ask = Some(Ask::Restore);
                }
            });
        });
        ui.add_space(6.0);
        section(ui, "Game folder");
        ui.horizontal(|ui| {
            if button(ui, "Open folder").clicked() {
                let game = game_dir();
                if !game.is_dir() {
                    self.status = "The game is not installed yet.".into();
                } else if let Err(e) = open_folder(&game) {
                    self.status = format!("Cannot open the folder: {e}");
                }
            }
            if button(ui, "Show game data").clicked() {
                self.report = Some(launcher::game_data_report(&game_dir()).unwrap_or_else(|e| format!("Cannot read the game data: {e}")));
            }
        });
    }

    fn tools_tab(&mut self, ui: &mut egui::Ui) {
        section(ui, "Textures");
        ui.label(RichText::new("Export the game's textures to game_files/Textures, edit them, import them as replacements.").color(theme::TEXT_DIM));
        ui.horizontal(|ui| {
            if button(ui, "Export textures").clicked() {
                self.tool("export");
            }
            if button(ui, "Import textures").clicked() {
                self.ask = Some(Ask::Import);
            }
        });
        ui.add_space(6.0);
        section(ui, "Sounds");
        ui.label(RichText::new("All sound effects, voices and music as WAV files in game_files/Sounds.").color(theme::TEXT_DIM));
        if button(ui, "Export sounds").clicked() {
            self.tool("export-sounds");
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if let Some(ask) = self.ask {
            let text = match ask {
                Ask::Reload => "Read the game's settings again? Changes not saved are lost.",
                Ask::Restore => "Close the game first. Restore this backup? The current files are backed up before.",
                Ask::ResetPad => "Close the game first. Reset the gamepad bindings to their defaults? The current files are backed up before.",
                Ask::Import => "Import the edited textures as replacement pages? Pages made before may be replaced.",
            };
            let mut answer = None;
            let modal = egui::Modal::new(egui::Id::unique("ask")).frame(modal_frame()).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new(theme::spaced("Please confirm")).font(display(14.0)).color(theme::CYAN));
                ui.add_space(8.0);
                ui.label(text);
                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if pill(ui, "Yes", vec2(110.0, 34.0), true).clicked() {
                        answer = Some(true);
                    }
                    if pill(ui, "No", vec2(110.0, 34.0), false).clicked() {
                        answer = Some(false);
                    }
                });
            });
            if modal.should_close() {
                answer = Some(false);
            }
            if let Some(yes) = answer {
                self.ask = None;
                if yes {
                    self.confirmed(ask);
                }
            }
        }
        if let Some(report) = &self.report {
            let mut close = false;
            let modal = egui::Modal::new(egui::Id::unique("report")).frame(modal_frame()).show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label(RichText::new(theme::spaced("Game data")).font(display(14.0)).color(theme::CYAN));
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                    ui.label(RichText::new(report).monospace());
                });
                ui.add_space(12.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = pill(ui, "Close", vec2(120.0, 34.0), true).clicked();
                });
            });
            if close || modal.should_close() {
                self.report = None;
            }
        }
    }
}

fn modal_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::NAVY)
        .stroke(egui::Stroke::new(2.0, theme::BLUE))
        .corner_radius(12)
        .inner_margin(22)
}

fn not_installed(ui: &mut egui::Ui) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new("The game is not installed yet: choose its disc image in General and press Play.").color(theme::TEXT_DIM));
    });
}

/// The installed game's EXE (checked), when its files are all there.
fn installed(root: &Path) -> Result<PathBuf, String> {
    let game = root.join("FCopLAPD");
    let exe = game.join("FCopLAPD.exe");
    fcop::setup::check(&exe)?;
    if !game.join("febmp.bin").is_file() || !game.join("missions").is_dir() {
        return Err("The installed game is incomplete; it is not overwritten.".into());
    }
    Ok(exe)
}

/// Run fcop with `args` and wait (no window: FCOP_BATCH); the end of its errors when it fails.
fn run_command(binary: &Path, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let output = Command::new(binary)
        .args(args)
        .env("FCOP_BATCH", "1")
        .env_remove("FCOP_COUNT")
        .output()
        .map_err(|e| format!("Cannot run {}: {e}", binary.display()))?;
    if output.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&output.stderr);
    let tail: String = error.chars().rev().take(1200).collect::<String>().chars().rev().collect();
    Err(format!("Failed ({}): {}", output.status, tail.trim()))
}

fn open_folder(dir: &Path) -> std::io::Result<()> {
    let program = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(program).arg(dir).spawn().map(drop)
}

/// A setting's row: its name in a column of its own, the control beside it.
fn row(ui: &mut egui::Ui, name: &str, control: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(200.0, 30.0), Sense::hover());
        ui.painter().text(rect.left_center() + vec2(4.0, 0.0), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(15.0), theme::TEXT);
        control(ui);
    });
}

fn choice(ui: &mut egui::Ui, id: &str, value: &mut u32, items: &[(u32, &str)]) {
    let shown = items.iter().find(|i| i.0 == *value).map_or("", |i| i.1);
    ComboBox::from_id_salt(id).selected_text(shown).show_ui(ui, |ui| {
        for &(v, name) in items {
            ui.selectable_value(value, v, name);
        }
    });
}

fn rate_name(r: u32) -> String {
    match r {
        0 => "Original (37.5 fps)".into(),
        fcop::platform::fps::UNLIMITED => "Unlimited".into(),
        _ => format!("{r} fps"),
    }
}

/// The Resolution list: the desktop's size (0), the display's modes from 640x480 up, largest
/// first, and `current` when the display does not offer it.
fn resolutions(current: u32) -> Vec<(u32, String)> {
    let (desktop, modes) = display_modes();
    let mut items = vec![(0, format!("Desktop ({}x{})", desktop.0, desktop.1))];
    items.extend(modes.iter().map(|&(w, h)| (w << 16 | h, format!("{w}x{h}"))));
    if current != 0 && !items.iter().any(|i| i.0 == current) {
        items.push((current, format!("{}x{}", current >> 16, current & 0xffff)));
    }
    items
}

#[cfg(windows)]
fn display_modes() -> ((u32, u32), Vec<(u32, u32)>) {
    use windows_sys::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
    let mut mode: DEVMODEW = unsafe { std::mem::zeroed() };
    mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
    let desktop = if unsafe { EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut mode) } != 0 {
        (mode.dmPelsWidth, mode.dmPelsHeight)
    } else {
        (1280, 960)
    };
    let mut modes = Vec::new();
    let mut n = 0;
    while unsafe { EnumDisplaySettingsW(std::ptr::null(), n, &mut mode) } != 0 {
        if mode.dmPelsWidth >= 640 && mode.dmPelsHeight >= 480 {
            modes.push((mode.dmPelsWidth, mode.dmPelsHeight));
        }
        n += 1;
    }
    modes.sort_unstable_by(|a, b| b.cmp(a));
    modes.dedup();
    (desktop, modes)
}

/// Elsewhere the usual sizes (the game's Preferences list the display's own).
#[cfg(not(windows))]
fn display_modes() -> ((u32, u32), Vec<(u32, u32)>) {
    ((1920, 1080), vec![(3840, 2160), (2560, 1440), (1920, 1200), (1920, 1080), (1600, 900), (1280, 960), (1280, 720), (1024, 768), (800, 600), (640, 480)])
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Progress(s) => self.status = s,
                Msg::Done(s) => {
                    self.status = s;
                    self.busy = false;
                }
                Msg::Launched => {
                    // The settings were saved before launch; do not overwrite changes made in-game.
                    self.launched = true;
                    self.busy = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Msg::Discovered(p) => {
                    if self.settings.iso.is_empty() {
                        self.settings.iso = p.display().to_string();
                    }
                }
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.busy {
                // the game starts or a tool runs: closing waits for it
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.status = "Please wait until this is done.".into();
            } else if !self.launched {
                let _ = self.settings.save(&launcher_dir());
            }
        }

        let full = ui.max_rect();
        theme::background(ui.painter(), full);
        let inner = full.shrink2(vec2(22.0, 16.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            ui.add_enabled_ui(!self.busy, |ui| {
                self.header(ui);
                ui.add_space(14.0);
                let rect = egui::Rect::from_min_max(ui.cursor().min, egui::pos2(inner.right(), inner.bottom() - 58.0));
                theme::panel(ui.painter(), rect);
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(24.0, 18.0))), |ui| match self.tab {
                    0 => self.general_tab(ui),
                    1 => self.video_tab(ui),
                    2 => self.audio_tab(ui),
                    3 => self.gamepad_tab(ui),
                    4 => self.saves_tab(ui),
                    _ => self.tools_tab(ui),
                });
            });
            let row = egui::Rect::from_min_max(egui::pos2(inner.left(), inner.bottom() - 40.0), inner.max);
            ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
                ui.horizontal(|ui| {
                    if self.busy {
                        ui.spinner();
                    }
                    ui.label(RichText::new(&self.status).color(theme::TEXT_DIM));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_enabled_ui(!self.busy, |ui| {
                            if pill(ui, "Play", vec2(150.0, 40.0), true).clicked() {
                                self.play();
                            }
                            ui.add_space(6.0);
                            if pill(ui, "Save", vec2(130.0, 40.0), false).clicked() {
                                self.save();
                            }
                            if self.tab < 4 && self.game.is_some() {
                                ui.add_space(6.0);
                                if pill(ui, "Reload", vec2(130.0, 40.0), false).clicked() {
                                    self.ask = Some(Ask::Reload);
                                }
                            }
                        });
                    });
                });
            });
        });
        self.dialogs(&ctx);
    }
}
