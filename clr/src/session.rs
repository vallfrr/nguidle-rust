//! A complete, safe way to host the game: [`Session`] implements [`platform_api::Engine`].
//!
//! This is the entry point for a new port written in Rust. It owns the engine state (no globals of its
//! own), turns a host's input into the engine's, steps game time, and exposes the frame to draw. The
//! C ABI in [`crate::capi`] is the same service for C hosts and keeps the host's own time slicing (see `HostTuning`).
//!
//! ```no_run
//! use clr::session::{Session, SessionConfig};
//! use platform_api::{Engine, TriangleList};
//!
//! let mut session = Session::open(SessionConfig::new("prepared/ngu", "profile", 960, 600))?;
//! let mut frame = TriangleList::default();
//! session.advance(1.0 / 60.0);
//! session.draw(&mut frame);
//! assert!(!frame.vertices.is_empty());
//! # Ok::<(), clr::session::SessionError>(())
//! ```
//!
//! Limits: the engine reads the prepared game data through a process-wide location
//! ([`crate::assets::init`]), so open one session per process. The game's save files live in the
//! session's save directory, which the engine reads and writes directly.
#![deny(missing_docs)]

use crate::console_mode::{self, Pad, Phase};
use crate::gamepad::Decoder;
use crate::render::{Renderer, Tex, ATLAS_SIZE};
use crate::{focus, unity_api, Vm};
use platform_api::{
    Action, DrawTarget, Engine, FixedStep, MouseButton, Pointer, TextRequest, Texture, GAME_HEIGHT,
    GAME_WIDTH, STEP_SECONDS, TEXTURE_ATLAS,
};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;

/// Where the game's data and the player's profile are, and how large the output is.
#[derive(Clone, Debug)]
pub struct SessionConfig {
    /// Folder prepared with `ngu-prepare export` from the player's own game files; it also holds
    /// `Assembly-CSharp.dll` (or an `ngu.pak` that contains it).
    pub data_dir: PathBuf,
    /// Folder for the player's saves. Created if missing.
    pub save_dir: PathBuf,
    /// Output width in device pixels.
    pub width: u32,
    /// Output height in device pixels.
    pub height: u32,
    /// Runs on the engine after it is created and before the home screen opens, for platform features that must be
    /// enabled first (a port whose saves live on a host, such as the browser, turns on the hosted save mode here). `None` for most ports.
    pub before_home: Option<fn(&mut Vm)>,
}

impl SessionConfig {
    /// A configuration for the given folders and output size.
    pub fn new(
        data_dir: impl Into<PathBuf>,
        save_dir: impl Into<PathBuf>,
        width: u32,
        height: u32,
    ) -> Self {
        Self {
            data_dir: data_dir.into(),
            save_dir: save_dir.into(),
            width,
            height,
            before_home: None,
        }
    }
}

/// Why a session could not be opened. Each message says what to do next.
#[derive(Debug)]
pub enum SessionError {
    /// `Assembly-CSharp.dll` is not in the data folder: prepare the player's game files first
    /// (`docs/PORTING.md`, "Prepare the data").
    MissingAssembly(PathBuf),
    /// The scene or sprites could not be loaded: the data folder was prepared by another engine
    /// revision, or is incomplete. Prepare it again with the tools of this engine revision.
    Scene(String),
    /// The save menu could not start; the save folder may be unwritable.
    SaveMenu(String),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SessionError::MissingAssembly(dir) => write!(
                f,
                "Assembly-CSharp.dll not found in {}: prepare the game data first (docs/PORTING.md, \"Prepare the data\").",
                dir.display()
            ),
            SessionError::Scene(reason) => write!(
                f,
                "the game scene could not be loaded ({reason}): prepare the data again with this engine revision's tools."
            ),
            SessionError::SaveMenu(reason) => write!(f, "the save menu could not start ({reason}): check the save folder."),
        }
    }
}

impl std::error::Error for SessionError {}

struct Press {
    at: (f32, f32),
    from_device: bool,
    down: bool,
    /// Unity mouse button: 0 left, 1 right, 2 middle.
    button: i32,
    /// A key the game reads as held during the click (console mode's shortcuts), 0 for none.
    key: i32,
}

/// A text field the game asks the player to fill in, with its place on screen.
#[derive(Clone, Debug)]
pub struct TextField {
    /// Current content.
    pub value: String,
    /// Maximum length in characters.
    pub max: i32,
    /// Only a number is accepted.
    pub numeric: bool,
    /// Left, top, right and bottom in game coordinates.
    pub rect: [f32; 4],
}

/// A control the player can reach with the focus, for tests.
#[derive(Clone, Debug)]
pub struct InspectedControl {
    /// The text under the control.
    pub label: String,
    /// Left, top, right and bottom in game coordinates.
    pub rect: [f32; 4],
    /// The kind of control (button, toggle, field...).
    pub kind: &'static str,
}

/// What the player can see and reach right now, for tests of a port.
#[derive(Clone, Debug)]
pub struct Inspection {
    /// Every menu root with `true` when the port hides it.
    pub menus: Vec<(String, bool)>,
    /// Visible texts with their rectangle in game coordinates.
    pub text: Vec<([f32; 4], String)>,
    /// The controls the focus can reach.
    pub controls: Vec<InspectedControl>,
}

/// The running game. See the [module documentation](self).
pub struct Session {
    vm: Vm,
    renderer: Renderer,
    size: (u32, u32),
    clock: FixedStep,
    pointer: Pointer,
    presented: (f32, f32),
    using_focus: bool,
    presses: VecDeque<Press>,
    texture: Option<Rc<Tex>>,
    gamepad: Decoder,
    held_key: i32,
    console: bool,
}

impl Session {
    /// Load the game and open its home screen.
    pub fn open(config: SessionConfig) -> Result<Session, SessionError> {
        let dir = config.data_dir.to_string_lossy().to_string();
        crate::assets::init(&dir);
        let dll = crate::assets::read("Assembly-CSharp.dll")
            .ok_or_else(|| SessionError::MissingAssembly(config.data_dir.clone()))?;
        let mut vm = Vm::from_bytes(dll);
        vm.eng.screen = (GAME_WIDTH as i32, GAME_HEIGHT as i32);
        vm.eng.save_dir = config.save_dir.to_string_lossy().to_string();
        let _ = std::fs::create_dir_all(&vm.eng.save_dir);
        vm.eng.desktop_panels = true;
        vm.eng.desktop_layout.pc_resolutions = true;
        vm.eng.hover_always = true;
        unity_api::load_prefs(&mut vm);
        vm.load_scene(&dir).map_err(SessionError::Scene)?;
        vm.awake_all();
        vm.enable_visual_motion();
        if let Some(hook) = config.before_home {
            hook(&mut vm);
        }
        vm.start_desktop_save_picker()
            .map_err(SessionError::SaveMenu)?;
        let mut session = Session {
            vm,
            renderer: Renderer::new(1, 1),
            size: (0, 0),
            clock: FixedStep::default(),
            pointer: Pointer::NONE,
            presented: (-1.0, -1.0),
            using_focus: false,
            presses: VecDeque::new(),
            texture: None,
            gamepad: Decoder::default(),
            held_key: 0,
            console: false,
        };
        session.resize(config.width.max(1), config.height.max(1));
        Ok(session)
    }

    /// The engine state, for tools and tests that need to look inside (for example the scripted steps of
    /// [`crate::script`]). A port does not need it.
    pub fn vm(&mut self) -> &mut Vm {
        &mut self.vm
    }

    /// A resolution change the game requested (`width`, `height`, `fullscreen`), if any. Honouring it
    /// is the port's choice; the game also works at any size.
    pub fn take_resolution_request(&mut self) -> Option<(u32, u32, bool)> {
        self.vm
            .eng
            .resolution_req
            .take()
            .map(|(w, h, fullscreen, _)| (w as u32, h as u32, fullscreen))
    }

    /// Like [`Session::take_resolution_request`], but ignores requests made in the first `guard_frames`
    /// frames (the game asks for its saved size at start-up) and maps the size to the desktop profiles.
    pub fn take_resolution_request_after(&mut self, guard_frames: u64) -> Option<(u32, u32, bool)> {
        let (w, h, fullscreen, at) = self.vm.eng.resolution_req.take()?;
        if at <= guard_frames {
            return None;
        }
        let (w, h) = crate::desktop_layout::pc_resolution(w, h);
        Some((w as u32, h as u32, fullscreen))
    }

    /// The text field the game is asking the player to fill in, if any. `rect` is in game coordinates.
    pub fn text_field(&self) -> Option<TextField> {
        let r = self.vm.eng.text_req.as_ref()?;
        let rect = focus::node_rect(&self.vm, &crate::unity::go_of(&r.comp))?;
        Some(TextField {
            value: r.text.clone(),
            max: r.max,
            numeric: r.numeric,
            rect,
        })
    }

    /// Run scripted steps (the format of [`crate::script`]), for tests of a port.
    pub fn run_script(&mut self, steps: &[String]) {
        crate::script::run_steps(&mut self.vm, steps);
    }

    /// The menus, texts and controls on screen, for tests of a port.
    pub fn inspect(&mut self) -> Inspection {
        let menus = crate::dev::menu_roots(&self.vm)
            .iter()
            .filter_map(|node| crate::unity::with_go(node, |go| (go.name.clone(), go.port_hidden)))
            .collect();
        let text = focus::visible_texts(&mut self.vm);
        let controls = focus::collect(&mut self.vm)
            .into_iter()
            .map(|node| InspectedControl {
                label: node.label,
                rect: node.rect,
                kind: node.kind,
            })
            .collect();
        Inspection {
            menus,
            text,
            controls,
        }
    }

    /// Whether the home (save picker) screen is showing.
    pub fn at_home(&self) -> bool {
        self.vm.at_desktop_start()
    }

    // Hosted saves: the host keeps the player's saves (for example a server) and leases slots to the
    // engine. Enable the mode with `SessionConfig::before_home` and `Vm::enable_hosted_saves`.

    /// The host's connection state and the bit set of slots locked elsewhere changed.
    pub fn hosted_profile_changed(&mut self, online: bool, locked: u8, reload: bool) {
        self.vm.hosted_profile_changed(online, locked, reload)
    }

    /// The host answers a lease request made by the game (`hosted_requested_slot`).
    pub fn hosted_finish_request(&mut self, granted: bool) -> Result<(), String> {
        self.vm.hosted_finish_request(granted)
    }

    /// The slot the game wants the host to lease, if any.
    pub fn hosted_requested_slot(&self) -> Option<usize> {
        self.vm.hosted_requested_slot()
    }

    /// The slot of the running game, if any.
    pub fn hosted_active_slot(&self) -> Option<usize> {
        self.vm.hosted_active_slot()
    }

    /// A file the game wants the host to import into or export from a slot, once.
    pub fn hosted_file_request(&mut self) -> Option<(&'static str, Option<usize>)> {
        self.vm.hosted_file_request()
    }

    /// The import button: its slot and its rectangle in game coordinates.
    pub fn hosted_import_control(&self) -> Option<(usize, [f32; 4])> {
        self.vm.hosted_import_control()
    }

    /// Show a message from the host in the save screen.
    pub fn hosted_save_notice(&mut self, message: String) {
        self.vm.hosted_save_notice(message)
    }

    /// Replace the last line of the in-game autosave label.
    pub fn hosted_autosave_label(&mut self, message: &str) {
        self.vm.hosted_autosave_label(message)
    }

    /// Make the game's augment catch-up charge what the running game charges (ADR 0017). The browser host turns it on, and `ngu_init` for the console.
    pub fn set_live_augment_costs(&mut self, on: bool) {
        self.vm.eng.live_augment_costs = on;
    }

    /// Install the staged upload `name` into the empty numbered `slot`.
    pub fn import_hosted_save(&mut self, name: &str, slot: usize) -> Result<(), String> {
        self.vm.import_hosted_save(name, slot)
    }

    /// The save text of `slot`, or of the running game for `None`.
    pub fn hosted_export(&mut self, slot: Option<usize>) -> Result<String, String> {
        self.vm.hosted_export(slot)
    }

    /// Device pixels per game pixel, and the empty device pixels above the picture. Follows the console mode's scale.
    pub fn view(&self) -> (f32, f32) {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        if self.console {
            let (scale, rows, _) = console_mode::view(&self.vm, w, h);
            return (scale, ((h - rows * scale) / 2.0).max(0.0));
        }
        let scale = (w / GAME_WIDTH).min(h / GAME_HEIGHT);
        (scale, (h - GAME_HEIGHT * scale) / 2.0)
    }

    /// Device pixels to game coordinates (y up), or off-screen.
    fn to_game(&self, x: f32, y: f32) -> (f32, f32) {
        let (scale, top) = self.view();
        let gy = (y - top) / scale;
        let width = self.size.0 as f32 / scale;
        if x >= 0.0 && x / scale < width && (0.0..GAME_HEIGHT).contains(&gy) {
            (x / scale, GAME_HEIGHT - gy)
        } else {
            (-1.0, -1.0)
        }
    }

    /// Follows the console mode setting and its scale.
    fn fit_view(&mut self) {
        let was = std::mem::replace(&mut self.console, console_mode::sync(&mut self.vm));
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        if self.console {
            let (_, _, width) = console_mode::fit_screen(&mut self.vm, w, h);
            self.vm.eng.desktop_layout.set_width(width);
        } else if was {
            self.gamepad.reset();
            self.vm.eng.desktop_layout.set_width(w / self.view().0);
        }
    }

    /// One frame of gamepad state: the button bits of [`crate::gamepad::button`] and the sticks in -1..1 (x to the right, y
    /// towards the bottom); `seconds` is the time since the previous call. The engine decodes taps, holds, repeats and dead
    /// zones, and drives the console mode or the plain focus navigation. Call it once per display frame while a gamepad is
    /// connected, and not while the host edits a text field.
    pub fn gamepad(&mut self, state: crate::gamepad::State, seconds: f32) {
        let dropdown = self.vm.dropdown_is_open();
        for pad in self.gamepad.update(state, seconds, dropdown, self.console) {
            match pad {
                _ if self.console => self.console_input(pad),
                Pad::Dir('u') => self.action(Action::Up),
                Pad::Dir('d') => self.action(Action::Down),
                Pad::Dir('l') => self.action(Action::Left),
                Pad::Dir(_) => self.action(Action::Right),
                Pad::Activate => self.action(Action::Activate),
                Pad::Back => self.action(Action::Back),
                Pad::Prev => self.action(Action::Prev),
                Pad::Next => self.action(Action::Next),
                Pad::Scroll(dx, dy) => self.scroll(dx, dy),
                _ => {}
            }
        }
    }

    fn console_input(&mut self, pad: Pad) {
        // the host edits a text: only the end of a held menu list still counts, or the list would stay open
        if self.vm.eng.text_req.is_some() && pad != Pad::HoldEnd {
            return;
        }
        let Some(mut console) = self.vm.eng.console.take() else {
            return;
        };
        let click = console.input(&mut self.vm, pad);
        self.vm.eng.console = Some(console);
        self.using_focus = true;
        if let Some(c) = click {
            let press = |down| Press {
                at: (c.x, c.y),
                from_device: false,
                down,
                button: c.button,
                key: c.key,
            };
            if c.phase != Phase::Release {
                self.presses.push_back(press(true));
            }
            if c.phase != Phase::Press {
                self.presses.push_back(press(false));
            }
        }
    }

    /// The item the controller holds goes back before a finger or a mouse button acts.
    fn put_back(&mut self) {
        if self
            .vm
            .eng
            .console
            .as_ref()
            .is_some_and(|console| console.carries())
        {
            self.console_input(Pad::Back);
        }
    }

    fn pointer_in_game(&self) -> (f32, f32) {
        if self.using_focus {
            console_mode::hover_point(&self.vm).unwrap_or((-1.0, -1.0))
        } else {
            self.to_game(self.pointer.x, self.pointer.y)
        }
    }

    fn tick(&mut self) {
        if self.held_key != 0 && !self.vm.eng.mouse_down {
            self.vm
                .eng
                .keys_down
                .remove(&std::mem::take(&mut self.held_key));
        }
        match self.presses.pop_front() {
            Some(press) => {
                if press.down && press.key != 0 {
                    self.held_key = press.key;
                    self.vm.eng.keys_down.insert(press.key);
                }
                self.vm.eng.mouse = if press.from_device {
                    self.to_game(press.at.0, press.at.1)
                } else {
                    press.at
                };
                self.vm.eng.mouse_button = press.button;
                self.vm.eng.mouse_down = press.down;
                self.vm.eng.mouse_down_edge = press.down;
                self.vm.eng.mouse_up_edge = !press.down;
            }
            None => self.vm.eng.mouse = self.pointer_in_game(),
        }
        self.vm.frame(STEP_SECONDS);
    }
}

impl Engine for Session {
    fn resize(&mut self, width: u32, height: u32) {
        if (width, height) == self.size {
            return;
        }
        self.size = (width, height);
        let (scale, _) = self.view();
        self.vm.eng.desktop_layout.set_width(width as f32 / scale);
        self.renderer.resize(width as usize, height as usize, false);
        self.fit_view();
        self.renderer.prepare_layout(&mut self.vm);
    }

    fn advance(&mut self, seconds: f32) {
        self.vm.host_frame(seconds.clamp(0.0, FixedStep::MAX_GAP));
        for _ in 0..self.clock.advance(seconds) {
            self.tick();
        }
        self.fit_view();
    }

    fn set_pointer(&mut self, pointer: Pointer) {
        if self.using_focus && (pointer.x, pointer.y) != (self.pointer.x, self.pointer.y) {
            focus::clear(&mut self.vm);
            self.using_focus = false;
        }
        if pointer.down && !self.pointer.down {
            self.put_back();
        }
        if pointer.down != self.pointer.down && self.presses.len() < 128 {
            self.using_focus = false;
            self.presses.push_back(Press {
                at: (pointer.x, pointer.y),
                from_device: true,
                down: pointer.down,
                button: 0,
                key: 0,
            });
        }
        self.pointer = pointer;
    }

    fn press(&mut self, x: f32, y: f32, button: MouseButton, down: bool) {
        if down {
            self.put_back();
        }
        if self.using_focus {
            focus::clear(&mut self.vm);
        }
        self.using_focus = false;
        self.pointer.x = x;
        self.pointer.y = y;
        if self.presses.len() < 128 {
            let button = match button {
                MouseButton::Primary => 0,
                MouseButton::Secondary => 1,
                MouseButton::Middle => 2,
            };
            self.presses.push_back(Press {
                at: (x, y),
                from_device: true,
                down,
                button,
                key: 0,
            });
        }
    }

    fn reset_input(&mut self) {
        self.presses.clear();
        self.gamepad.reset();
        if self
            .vm
            .eng
            .console
            .as_ref()
            .is_some_and(|console| console.holds())
        {
            self.console_input(Pad::Back); // closes a held menu list, puts a carried item back
            self.presses.clear();
        }
        self.using_focus = false;
        focus::clear(&mut self.vm);
        self.pointer = Pointer::NONE;
        self.vm.eng.keys_down.clear();
        self.vm.eng.keys_edge.clear();
        if self.vm.eng.mouse_down {
            let button = self.vm.eng.mouse_button;
            self.presses.push_back(Press {
                at: (-1.0, -1.0),
                from_device: true,
                down: false,
                button,
                key: 0,
            });
        }
    }

    fn action(&mut self, action: Action) {
        if self.vm.eng.text_req.is_some() {
            return;
        }
        if self.console {
            return self.console_input(match action {
                Action::Up => Pad::Dir('u'),
                Action::Down => Pad::Dir('d'),
                Action::Left => Pad::Dir('l'),
                Action::Right => Pad::Dir('r'),
                Action::Activate => Pad::Activate,
                Action::Back => Pad::Back,
                Action::Prev => Pad::Prev,
                Action::Next => Pad::Next,
            });
        }
        self.using_focus = true;
        let (click, _) = focus::pad_action(&mut self.vm, action.code(), false);
        if let Some(at) = click {
            self.presses.push_back(Press {
                at,
                from_device: false,
                down: true,
                button: 0,
                key: 0,
            });
            self.presses.push_back(Press {
                at,
                from_device: false,
                down: false,
                button: 0,
                key: 0,
            });
        }
    }

    fn key(&mut self, key: i32, down: bool, repeat: bool) {
        let text_open = self.vm.eng.text_req.is_some();
        crate::input::update_key(&mut self.vm.eng, key, down, repeat, text_open);
    }

    fn wheel(&mut self, x: f32, y: f32, notches: f32) {
        self.vm.eng.mouse = self.to_game(x, y);
        let notches = notches.clamp(-30.0, 30.0);
        // console mode: a part it squeezed scrolls first (a game list keeps its own scrolling inside)
        if let Some(mut console) = self.vm.eng.console.take() {
            let (mx, my) = self.vm.eng.mouse;
            let taken = console.wheel(&mut self.vm, mx, my, notches);
            self.vm.eng.console = Some(console);
            if taken {
                return;
            }
        }
        self.vm.scroll_wheel(notches);
    }

    fn scroll(&mut self, dx: f32, dy: f32) {
        if self.console {
            return self.console_input(Pad::Scroll(dx, dy));
        }
        self.using_focus = true;
        focus::scroll(&mut self.vm, dx.clamp(-90.0, 90.0), dy.clamp(-90.0, 90.0));
    }

    fn draw(&mut self, target: &mut dyn DrawTarget) -> usize {
        let (scale, top) = self.view();
        let point = self.pointer_in_game();
        if self.presses.is_empty() && self.presented != point {
            self.presented = point;
            self.vm.eng.mouse = point;
            if !self.vm.eng.mouse_down
                || self.vm.pointer_holds_scroll_view()
                || self.vm.dropdown_is_open()
            {
                self.vm.pointer_update();
            }
            self.vm.update_color_picker_pointer();
        }
        self.renderer.set_subframe_time(self.clock.remainder());
        self.renderer.emit_frame(&mut self.vm, scale, 0.0, top);
        target.draw_quads(&self.renderer.quads);
        self.renderer.quads.len()
    }

    fn texture(&mut self, id: u32) -> Option<Texture<'_>> {
        if id == TEXTURE_ATLAS {
            return Some(Texture {
                width: ATLAS_SIZE as u32,
                height: ATLAS_SIZE as u32,
                rgba: self.renderer.atlas_pixels(),
            });
        }
        let tex = self.renderer.tex_load(id)?;
        let held = self.texture.insert(tex);
        Some(Texture {
            width: held.w as u32,
            height: held.h as u32,
            rgba: &held.px,
        })
    }

    fn atlas_changed(&mut self) -> bool {
        self.renderer.atlas_take_dirty()
    }

    fn release_texture(&mut self, id: u32) {
        self.renderer.tex_release(id);
    }

    fn take_text_request(&mut self) -> Option<TextRequest> {
        let request = self.vm.eng.text_req.as_mut().filter(|r| r.pending)?;
        request.pending = false;
        Some(TextRequest {
            text: request.text.clone(),
            max_len: usize::try_from(request.max).ok().filter(|max| *max > 0),
            numeric: request.numeric,
        })
    }

    fn submit_text(&mut self, text: Option<&str>) {
        if let Some(request) = self.vm.eng.text_req.take() {
            if let Some(text) = text {
                self.vm
                    .input_commit(&request.comp, &text.chars().take(1024).collect::<String>());
            }
        }
    }

    fn take_sounds(&mut self) -> Vec<String> {
        std::mem::take(&mut self.vm.eng.sound_queue)
    }
}
