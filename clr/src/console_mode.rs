//! Console mode (`docs/CONSOLE-MODE.md`): a gamepad-first presentation of the same game, shared by the console ports and
//! tried on PC. Settings > Page 2 > "Bloopydoops" holds its switch (off by default) and its scale (100 / 110 / 120 %),
//! built from the game's own setting buttons and kept in PlayerPrefs.
//!
//! The menu column is hidden: L / R change menu, holding L shows the menu list in place of the player column. The page is
//! laid out by the PC layout (`desktop_layout`) in the freed width. Above 100 % everything is drawn bigger and fewer game
//! rows fit on screen: `desktop_layout` squeezes empty bands, then shortens the game's own scroll views, and scrolls only
//! what still does not fit (`ScrollRegion`, with the game's scrollbar images). This module drives those scrolls from the
//! right stick, the mouse wheel and the selection.
use crate::desktop_layout::{ScrollRegion, COLUMN, LIST};
use crate::save_slots::{child, image, label, named_go, new_node, style, text, tr};
use crate::unity::*;
use crate::value::Value;
use crate::Vm;

const PREF: &str = "nguConsoleMode";
const SCALE_PREF: &str = "nguConsoleScale";
const MEMORY_PREF: &str = "nguRememberCursor";
/// Scale a console starts with when the player has not chosen one.
const DEFAULT_CONSOLE_SCALE: i32 = 120;
/// Scale steps, in percent of the PC size.
pub const SCALES: [i32; 3] = [100, 110, 120];
const TAG: &str = "PortConsoleMode";
/// Menu numbers (`MenuSwapper.swapMenu`) of Settings and of Info 'n Stuff.
const SETTINGS_MENU: i32 = 11;
const ADVENTURE_MENU: i32 = 3;
const INFO_MENU: i32 = 26;
/// Narrowest logical width the PC layout handles without squeezing the page sideways (player column + page).
const MIN_WIDTH: f32 = 834.0;
/// Margin kept around the selection when a part scrolls to it, and the step of a d-pad press at a scroll edge.
const MARGIN: f32 = 12.0;
const STEP: f32 = 40.0;

pub(crate) struct Switch {
    on: Value,
    off: Value,
    scales: Vec<(Value, i32)>,
    /// "Remember Cursor" On / Off
    memory: (Value, Value),
    /// the game's own setting button and caption these copy their look from (themes)
    sample: Value,
    sample_text: Value,
    captions: Vec<Value>,
    /// the shop button added to Info 'n Stuff, and the game's own one at the bottom of the menu list, hidden in console mode
    shop: Option<(Value, Value)>,
}

pub fn enabled(vm: &Vm) -> bool {
    crate::host_platform::host_tuning().console_always || matches!(vm.eng.prefs.get(PREF), Some(Value::I32(1)))
}

pub fn set_enabled(vm: &mut Vm, on: bool) {
    vm.eng.prefs.insert(PREF.into(), Value::I32(on as i32));
    crate::unity_api::save_prefs(vm);
    refresh(vm);
}

/// Whether the selected controls show their information (tooltips): always outside the console mode, with the triangle
/// toggle inside it.
pub fn tooltips_on(vm: &Vm) -> bool {
    vm.eng.console.as_ref().map_or(true, |c| c.info)
}

/// Where the pointer rests for the selection: on it, except in console mode with the information off (triangle), where the
/// selection hovers nothing (no tooltip covers the screen) unless an item is carried.
pub fn hover_point(vm: &Vm) -> Option<(f32, f32)> {
    // a challenge's description is shown by hovering it: the selection shows it before the second press asks to start
    let quiet = vm.eng.console.as_ref().is_some_and(|c| !c.info && c.carrying.is_none()) && !focus_in_panel(vm, "Challenges Panel");
    if quiet { None } else { crate::focus::pointer(vm) }
}

/// Whether the selected control sits directly in the panel of this name.
fn focus_in_panel(vm: &Vm, panel: &str) -> bool {
    let tr = crate::unity::with_go(&vm.eng.focus, |g| g.transform.clone()).unwrap_or_default();
    let parent = crate::unity::with_tr(&tr, |t| t.parent.clone()).unwrap_or_default();
    !parent.is_null() && crate::unity::with_go(&crate::unity::go_of(&parent), |g| g.name == panel).unwrap_or(false)
}

/// Whether each menu remembers where the selection was (on unless the player switched it off).
pub fn remember_cursor(vm: &Vm) -> bool {
    !matches!(vm.eng.prefs.get(MEMORY_PREF), Some(Value::I32(0)))
}

pub fn set_remember_cursor(vm: &mut Vm, on: bool) {
    vm.eng.prefs.insert(MEMORY_PREF.into(), Value::I32(on as i32));
    crate::unity_api::save_prefs(vm);
    refresh(vm);
}

/// The chosen scale in percent (100 when unset or not one of `SCALES`).
pub fn scale(vm: &Vm) -> i32 {
    match vm.eng.prefs.get(SCALE_PREF) {
        Some(Value::I32(s)) if SCALES.contains(s) => *s,
        _ if crate::host_platform::host_tuning().console_always => DEFAULT_CONSOLE_SCALE,
        _ => 100,
    }
}

pub fn set_scale(vm: &mut Vm, percent: i32) {
    vm.eng.prefs.insert(SCALE_PREF.into(), Value::I32(percent));
    crate::unity_api::save_prefs(vm);
    refresh(vm);
    vm.eng.desktop_layout.pans.clear();
}

/// Console presentation on a `w` x `h` screen: (screen pixels per game pixel, game rows shown, logical width).
/// At 100 % it is the PC fit; higher scales zoom in, capped where the page would have to be squeezed sideways.
/// The zoom is uniform (texts, buttons and titles keep their proportions) and the view always fills the whole screen: the
/// logical width follows the screen's aspect ratio and the page takes the room on the right, as on PC.
pub fn view(vm: &Vm, w: f32, h: f32) -> (f32, f32, f32) {
    let base = (w / 960.0).min(h / 600.0).max(1e-3);
    let cap = (w / (MIN_WIDTH * base)).max(1.0);
    let k = base * (scale(vm) as f32 / 100.0).min(cap);
    (k, (h / k).min(600.0), w / k)
}

/// Builds the settings once the settings menus exist (desktop builds only): Page 2's empty "Bloopydoops" column.
pub(crate) fn prepare(vm: &mut Vm) {
    if !vm.eng.desktop_panels || vm.eng.console_switch.is_some() {
        return;
    }
    // two "Settings Menu" objects exist (page 1 and page 2): the sample is page 1's Tooltips setting
    let sample_group = vm.eng.gos.iter().filter(|go| with_go(go, |g| g.name == "Settings Menu").unwrap_or(false))
        .map(|menu| child(&child(menu, "Settings Panel 2"), "Tooltips")).find(|g| !g.is_null()).unwrap_or_default();
    // the empty column of Settings page 2 (another node shares its name elsewhere)
    let under = |go: &Value, name: &str| {
        let mut t = with_go(go, |g| g.transform.clone()).unwrap_or_default();
        while !t.is_null() {
            if with_go(&go_of(&t), |g| g.name.trim() == name).unwrap_or(false) {
                return true;
            }
            t = with_tr(&t, |x| x.parent.clone()).unwrap_or_default();
        }
        false
    };
    let Some(panel) = vm.eng.gos.iter().find(|go| {
        with_go(go, |g| g.name == "Augment Settings 1").unwrap_or(false) && under(go, "Settings 2 Canvas")
    }).cloned() else { return };
    let (sample, sample_text) = (child(&sample_group, "On Button"), child(&sample_group, "Tooltips Text"));
    if sample.is_null() {
        return;
    }
    let frame = style(&sample, |k| match k { CK::Image(i) => Some(i.as_ref().clone()), _ => None });
    let sel = style(&sample, |k| match k { CK::Sel(s) => Some((s.colors, s.transition)), _ => None });
    let caption_style = style(&sample_text, |k| match k { CK::Text(t) => Some(t.as_ref().clone()), _ => None });
    let button_style = style(&child(&sample, "Text"), |k| match k { CK::Text(t) => Some(t.as_ref().clone()), _ => None });
    let mut captions = vec![];
    let mut caption = |vm: &mut Vm, name: &str, value: &str, y: f32| {
        let node = new_node(vm, name, &tr(&panel), [0.0, 1.0], y, 20.0);
        let t = text(vm, &node, caption_style.as_ref(), None, 4);
        label(&t, value.into());
        with_go(&node, |g| g.tag = TAG.into());
        captions.push(t);
    };
    // the column is 160 x 480 under its title; a console has no on / off choice, only the scale
    let always = crate::host_platform::host_tuning().console_always;
    let scale_shift = if always { -68.0 } else { 0.0 };
    if !always {
        caption(vm, "Console Mode Text", "Console Mode", 40.0);
    }
    caption(vm, "Console Scale Text", "Console Scale", 108.0 + scale_shift);
    let button = |vm: &mut Vm, name: &str, value: &str, x: [f32; 2], y: f32, size: Option<i32>| {
        let go = new_node(vm, name, &tr(&panel), x, y, 30.0);
        let graphic = image(vm, &go, frame.as_ref(), true);
        let mut s = default_sel(SelKind::Button);
        if let Some((colors, transition)) = sel {
            s.colors = colors;
            s.transition = transition;
        }
        s.target_graphic = graphic;
        let comp = new_comp(vm, "UnityEngine.UI.Button", go.clone(), CK::Sel(Box::new(s)));
        with_go(&go, |g| {
            g.comps.push(comp);
            g.tag = TAG.into();
        });
        let t = new_node(vm, "Text", &tr(&go), [0.0, 1.0], 0.0, 30.0);
        let t = text(vm, &t, button_style.as_ref(), size, 4);
        label(&t, value.into());
        go
    };
    let (on, off) = if always {
        (Value::Null, Value::Null)
    } else {
        (button(vm, "Console Mode On", "On", [8.0 / 160.0, 78.0 / 160.0], 64.0, None),
         button(vm, "Console Mode Off", "Off", [82.0 / 160.0, 152.0 / 160.0], 64.0, None))
    };
    let scales = SCALES.iter().enumerate().map(|(i, &p)| {
        // the buttons share the width of the setting (160) like the On / Off pair does (8..152)
        let w = (144.0 - 4.0 * (SCALES.len() - 1) as f32) / SCALES.len() as f32;
        let x0 = 8.0 + i as f32 * (w + 4.0);
        (button(vm, "Console Scale", &format!("{p}%"), [x0 / 160.0, (x0 + w) / 160.0], 132.0 + scale_shift, Some(12)), p)
    }).collect();
    caption(vm, "Remember Cursor Text", "Remember Cursor", 176.0 + scale_shift);
    let memory = (button(vm, "Remember Cursor On", "On", [8.0 / 160.0, 78.0 / 160.0], 200.0 + scale_shift, None),
                  button(vm, "Remember Cursor Off", "Off", [82.0 / 160.0, 152.0 / 160.0], 200.0 + scale_shift, None));
    let shop = build_shop(vm);
    vm.eng.console_switch = Some(Switch { on, off, scales, memory, sample, sample_text, captions, shop });
    refresh(vm);
}

/// The big green "4G's Sellout Shop" button lives at the bottom of the menu list. In console mode the list shows every
/// menu at once, so the button moves to the middle of Info 'n Stuff: a copy built from the game's own button (same look,
/// same click), shown only in console mode, while the original is hidden.
fn build_shop(vm: &mut Vm) -> Option<(Value, Value)> {
    let original = vm.eng.gos.iter().find(|go| with_go(go, |g| g.name == "Sellout Shop" && g.tag == "Menu Button").unwrap_or(false)).cloned()?;
    let page = vm.eng.gos.iter().find(|go| with_go(go, |g| g.name == "Info Menu + Controller").unwrap_or(false)).cloned()?;
    let frame = style(&original, |k| match k { CK::Image(i) => Some(i.as_ref().clone()), _ => None });
    let (colors, transition, on_click) = style(&original, |k| match k {
        CK::Sel(s) => Some((s.colors, s.transition, s.on_click.clone())),
        _ => None,
    })?;
    let caption = child(&original, "Text");
    let caption_style = style(&caption, |k| match k { CK::Text(t) => Some(t.as_ref().clone()), _ => None });
    let words = caption_style.as_ref().map(|t| t.text.clone()).unwrap_or_else(|| "4G's SELLOUT SHOP".into());
    // 150 x 60 in the middle of the 668 x 600 page, below the text
    let go = new_node(vm, "Sellout Shop (console)", &tr(&page), [(334.0 - 75.0) / 668.0, (334.0 + 75.0) / 668.0], 320.0, 60.0);
    let graphic = image(vm, &go, frame.as_ref(), true);
    let mut s = default_sel(SelKind::Button);
    s.colors = colors;
    s.transition = transition;
    s.on_click = on_click;
    s.target_graphic = graphic;
    let comp = new_comp(vm, "UnityEngine.UI.Button", go.clone(), CK::Sel(Box::new(s)));
    with_go(&go, |g| {
        g.comps.push(comp);
        g.tag = TAG.into();
    });
    let t = new_node(vm, "Text", &tr(&go), [0.0, 1.0], 0.0, 60.0);
    let t = text(vm, &t, caption_style.as_ref(), None, 4);
    label(&t, words);
    set_hidden(&go, true);
    Some((go, original))
}

/// The game marks the active choice of a setting by making its button non-interactable (darker); same here.
fn refresh(vm: &mut Vm) {
    let Some(s) = &vm.eng.console_switch else { return };
    let (on, now) = (enabled(vm), scale(vm));
    let mut states: Vec<(Value, bool)> = vec![(s.on.clone(), !on), (s.off.clone(), on)];
    states.extend(s.scales.iter().map(|(go, p)| (go.clone(), *p != now)));
    let remember = remember_cursor(vm);
    let Some(s) = &vm.eng.console_switch else { return };
    states.extend([(s.memory.0.clone(), !remember), (s.memory.1.clone(), remember)]);
    for (go, interactable) in states {
        for comp in with_go(&go, |g| g.comps.clone()).unwrap_or_default() {
            with_comp(&comp, |c| {
                if let CK::Sel(sel) = &mut c.k {
                    sel.interactable = interactable;
                }
            });
        }
        invalidate_input();
        mark_sel_dirty(&go);
        mark_dirty(&go);
    }
}

/// UI themes swap the settings' sprites and colours: the added buttons and captions follow their samples.
fn follow_theme(vm: &Vm) {
    let Some(s) = &vm.eng.console_switch else { return };
    let look = |go: &Value| with_go(go, |g| g.comps.clone()).unwrap_or_default().iter().find_map(|c| {
        with_comp(c, |k| match &k.k { CK::Image(i) => Some((i.sprite.clone(), i.color)), _ => None }).flatten()
    });
    let text_colour = |go: &Value| with_go(go, |g| g.comps.clone()).unwrap_or_default().iter().find_map(|c| {
        with_comp(c, |k| match &k.k { CK::Text(t) => Some(t.color), _ => None }).flatten()
    });
    let Some((sprite, colour)) = look(&s.sample) else { return };
    let caption = text_colour(&s.sample_text);
    let label_colour = text_colour(&child(&s.sample, "Text"));
    let buttons = [s.on.clone(), s.off.clone(), s.memory.0.clone(), s.memory.1.clone()].into_iter().chain(s.scales.iter().map(|(g, _)| g.clone()));
    for go in buttons {
        for c in with_go(&go, |g| g.comps.clone()).unwrap_or_default() {
            let changed = with_comp(&c, |k| match &mut k.k {
                CK::Image(i) if !same(&i.sprite, &sprite) || i.color != colour => {
                    i.sprite = sprite.clone();
                    i.color = colour;
                    true
                }
                _ => false,
            }).unwrap_or(false);
            if changed {
                mark_dirty(&go);
            }
        }
        if let Some(col) = label_colour {
            recolour(&child(&go, "Text"), col);
        }
    }
    if let Some(col) = caption {
        for t in &s.captions {
            recolour(&go_of_comp(t), col);
        }
    }
}

/// Adventure's skills by the game's keys: three pages (attacks, defence, special) on R + cross, circle, square, triangle, up, down.
const SKILLS: [&str; 3] = ["wertyq", "asdfgh", "zxcvb"];

/// The text of the game as the console mode says it: the sentences that name the keyboard speak of the buttons.
fn console_words(text: &str) -> Option<String> {
    const KEYS: &[(&str, &str)] = &[
        ("You can use the left and right arrows on your keyboard to navigate/spam through this little tutorial.",
         "You can use the cross and circle buttons to go on and back through this little tutorial."),
        ("(Use the arrow keys to navigate through this tutorial!!)", "(Press the cross button to go on, the circle button to go back.)"),
        ("(Use the arrow keys to navigate through this tutorial!)", "(Press the cross button to go on, the circle button to go back.)"),
        // inventory (`shortcut`): A, D, ctrl, shift and Q / W / E with a click, and the right click
        ("<b>Keyboard Shortcuts:", "<b>Shortcuts:"),
        ("CTRL+Click item:", "R + cross:"),
        ("SHIFT+Click item:", "R + square:"),
        ("A+Click item:", "R + circle:"),
        ("D+Click item:", "R + triangle:"),
        ("Right Click Item:", "Square:"),
        ("Right Click or A+Click Cube:", "Square or R + circle on the Cube:"),
        ("hover over an item in your inventory and press A or D to", "select an item in your inventory and press R + circle or R + triangle to"),
        ("Using Q/W/E + left click", "Using R + up / down / L"),
        ("with Q / W / E + left click", "with R + up / down / L"),
        ("if you CTRL + click it", "if you press R + cross on it"),
        ("and clicking CTRL", "and pressing R + cross"),
        ("(CTRL + CLICK IT)", "(R + CROSS ON IT)"),
        ("Ctrl-clicking this", "Pressing R + cross on this"),
        ("DO NOT CTRL+CLICK the key", "DO NOT PRESS R + CROSS on the key"),
        ("Might as well CTRL+click it", "Might as well press R + cross on it"),
        // the custom amount buttons
        ("while holding SHIFT+click sets", "while R + cross sets"),
        ("hit SHIFT+CLICK on", "press R + cross on"),
        ("and shift+click ", "and press R + cross on "),
        // take a resource back from every feature
        ("Tap R to reclaim", "Press R + triangle to reclaim"),
        ("Tap T to reclaim", "Press R + square to reclaim"),
        ("Press F to reclaim", "Press R + circle to reclaim"),
    ];
    let mut out = text.to_string();
    for (from, to) in KEYS {
        if out.contains(from) {
            out = out.replace(from, to);
        }
    }
    // a skill's name carries its key: "Parry [R]"
    if let Some((name, rest)) = out.split_once("]</b>") {
        if let Some((name, key)) = name.rsplit_once(" [").filter(|(_, key)| key.len() == 1) {
            let place = SKILLS.iter().enumerate().find_map(|(page, keys)| keys.find(&key.to_lowercase()).map(|slot| (page, slot)));
            if let Some((page, slot)) = place {
                let button = ["cross", "circle", "square", "triangle", "up", "down"][slot];
                let page = ["", ", page 2", ", page 3"][page];
                out = format!("{name} [R + {button}{page}]</b>{rest}");
            }
        }
    }
    (out != text).then_some(out)
}

fn say_buttons(text: &Value) {
    let now = with_comp(text, |c| match &c.k { CK::Text(t) => Some(t.text.clone()), _ => None }).flatten().unwrap_or_default();
    if let Some(better) = console_words(&now) {
        label(text, better);
        mark_dirty(&go_of_comp(text));
    }
}

/// Just before drawing (the game may rewrite these texts at every step): what the tooltip and a challenge's description say of
/// keys becomes the controller's buttons.
pub(crate) fn key_texts(vm: &mut Vm) {
    if vm.eng.console.is_none() {
        return;
    }
    let tooltip = vm.eng.user_comps.iter().find(|v| matches!(v, Value::Obj(o) if vm.types[o.ty as usize].name == "HoverTooltip")).cloned();
    let challenge = (current_menu(vm) == 12).then(|| vm.eng.user_comps.iter()
        .find(|v| matches!(v, Value::Obj(o) if vm.types[o.ty as usize].name == "LevelChallenge10KController")).cloned()).flatten();
    for (owner, class, field) in [(tooltip, "HoverTooltip", "tooltipText"), (challenge, "LevelChallenge10KController", "challengeInfoText")] {
        if let Some(text) = owner.and_then(|o| crate::vm::field_ref(vm, class, field).and_then(|at| crate::vm::read_field(&o, at))) {
            say_buttons(&text);
        }
    }
}

fn go_of_comp(comp: &Value) -> Value {
    with_comp(comp, |c| c.go.clone()).unwrap_or_default()
}

fn recolour(go: &Value, col: [f32; 4]) {
    for c in with_go(go, |g| g.comps.clone()).unwrap_or_default() {
        let changed = with_comp(&c, |k| match &mut k.k {
            CK::Text(t) if t.color != col => {
                t.color = col;
                true
            }
            _ => false,
        }).unwrap_or(false);
        if changed {
            mark_dirty(go);
        }
    }
}

// ------------------------------------------------------------------ presentation and controls

/// Controller input, already decoded (the shell handles timing: tap vs hold of L, repeats, stick dead zones).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pad {
    /// d-pad / left stick: 'u', 'd', 'l', 'r'
    Dir(char),
    /// cross: press the selected control
    Activate,
    /// square: the game's right click on the selected control
    Secondary,
    /// circle: close / back
    Back,
    /// L / R tapped: previous / next menu
    Prev,
    Next,
    /// L held: the menu list replaces the player column; released: open the menu under the cursor
    HoldStart,
    HoldEnd,
    /// right stick, in game pixels for this poll (y > 0 = towards the bottom)
    Scroll(f32, f32),
    /// triangle: show / hide the information (tooltips) of the selected controls (a toggle)
    Info,
    /// start: open Settings; select: open Info 'n Stuff
    Settings,
    InfoStuff,
    /// a face button or direction pressed while R is held (the game's keyboard shortcuts): 'x' cross, 'o' circle,
    /// 's' square, 't' triangle, 'u' 'd' 'l' 'r' the d-pad
    Shortcut(char),
}

/// A click the shell performs over two logic steps (press, release), in engine space (y up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    pub x: f32,
    pub y: f32,
    /// 0 left, 1 right
    pub button: i32,
    pub phase: Phase,
    /// a key the game reads as held during the click (shift 304, ctrl 306): the modifiers of the original's clicks
    pub key: i32,
}

/// A whole click, or only its press (an item picked up, the button stays down) or only its release (dropped).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Full,
    Press,
    Release,
}

/// Console presentation state, kept in `Engine::console` while the mode is on.
#[derive(Default)]
pub struct Console {
    pub hold: bool,
    /// the menu whose page was last put back to its top
    opened: i32,
    /// the home screen got its first selection (Load Autosave when there is one, else Create New Game)
    home_selected: bool,
    /// the save screen now open (0: none), the selection it was opened from, frames before a chosen slot gives the selection to
    /// the button that acts on it
    slots: (u8, Value, u8),
    /// triangle toggle: the selected control's information (tooltip) is shown
    pub info: bool,
    /// page of the adventure skills the R layer fires (0 attacks, 1 defence, 2 special)
    skill_page: u8,
    /// page of the inventory the R layer shows
    /// an item is held (picked up with cross): where it was picked up
    carrying: Option<(f32, f32)>,
    /// the selection each menu had when it was left (cursor memory)
    memory: std::collections::HashMap<i32, Value>,
    /// a menu was just opened: (the menu left, the selection it had, frames to wait for the new page to be laid out)
    entering: Option<(i32, Value, u8)>,
    focus_before_hold: Value,
    /// the tutorial's key sprites as the game made them, put back when the mode goes off
    tutorial_sprites: Vec<((u32, usize), Value)>,
    scrollbar_drag: Option<(usize, f32)>,
    /// a window took the selection ("Are you sure?", Welcome Back): the control selected before it
    under: Option<Value>,
    /// a panel of `PANELS` is open: the button that opened it
    panel: Option<Value>,
    /// a button of the page led to another page: its selection is still to be chosen
    led: bool,
    /// the button each page was left by, to come back to it; whether the page is being left by its Back button
    openers: std::collections::HashMap<i32, Value>,
    backing: bool,
    /// the selection circle let go of
    let_go: Value,
    /// (a page opened by a button, Start or Select, the page it was opened from): where circle goes
    previous: Option<(i32, i32)>,
    /// the last move: (control left, control reached, the direction that goes back)
    came: Option<(Value, Value, char)>,
    /// the last change of the screen seen, the frames before the selection is checked, and whether another change came meanwhile
    checked: (u32, u8, bool),
    /// game time of the player's last press, until it is saved
    acted: Option<f64>,
    /// the menu column and the player column (root canvases)
    columns: Option<(Value, Value)>,
    /// junction bolts of the root canvas: on the menu column's right edge, and on the player column's sections
    bolts: Option<(Vec<Value>, Vec<Value>)>,
    /// shorter pages of the paged grids (put back when the mode goes off)
    repage: crate::repage::Repage,
}

/// Buttons of the menu column that open a menu (`MenuSwapper.swapMenu(id)`), top to bottom, with their menu id.
fn menu_buttons(vm: &Vm, column: &Value) -> Vec<(Value, i32)> {
    fn walk(vm: &Vm, tr: &Value, out: &mut Vec<(Value, i32, f32)>) {
        let go = go_of(tr);
        if !with_go(&go, |g| g.active).unwrap_or(false) {
            return;
        }
        // a button hidden by the console mode itself (the shop button moved to Info 'n Stuff) is not a menu of the list
        let hidden_button = vm.eng.console_switch.as_ref().and_then(|s| s.shop.as_ref()).map_or(false, |(_, original)| same(original, &go));
        for c in with_go(&go, |g| g.comps.clone()).unwrap_or_default().into_iter().filter(|_| !hidden_button) {
            let id = with_comp(&c, |k| match &k.k {
                CK::Sel(s) if k.enabled && s.interactable && s.kind == SelKind::Button => with_comp(&s.on_click, |e| match &e.k {
                    CK::Event(ev) => ev.persistent.iter().find(|p| p.method == "swapMenu").map(|p| p.arg_i),
                    _ => None,
                }).flatten(),
                _ => None,
            }).flatten();
            if let Some(id) = id {
                out.push((go.clone(), id, crate::ui::xf(vm, tr).origin[1]));
            }
        }
        for ch in with_tr(tr, |t| t.children.clone()).unwrap_or_default() {
            walk(vm, &ch, out);
        }
    }
    let mut out = vec![];
    walk(vm, &tr(column), &mut out);
    out.sort_by(|a, b| b.2.total_cmp(&a.2));
    out.into_iter().map(|(go, id, _)| (go, id)).collect()
}

/// Whether the game's tutorial is running (its window is on screen).
pub(crate) fn tutorial_active(vm: &mut Vm) -> bool {
    let state = crate::dev::get(vm, "Character.settings.tutorialState");
    state.rsplit('=').next().and_then(|v| v.trim().parse::<i32>().ok()).is_some_and(|n| n >= 0)
}

fn current_menu(vm: &Vm) -> i32 {
    crate::vm::field_ref(vm, "MenuSwapper", "menuID").and_then(|f| {
        vm.eng.user_comps.iter().find_map(|c| match c {
            Value::Obj(o) if o.ty == f.0 => crate::vm::read_field(c, f),
            _ => None,
        })
    }).map_or(0, |v| v.as_i32())
}

/// Opens a menu the way its button does (the button may be hidden).
fn open(vm: &mut Vm, button: &Value) {
    let event = with_go(button, |g| g.comps.clone()).unwrap_or_default().iter().find_map(|c| with_comp(c, |k| match &k.k {
        CK::Sel(s) => Some(s.on_click.clone()),
        _ => None,
    }).flatten());
    if let Some(event) = event.filter(|e| !e.is_null()) {
        vm.invoke_event(&event, vec![]);
    }
}

/// Bolts placed directly on the root canvas (y down): those on the menu column's right edge (it is hidden in console mode)
/// and those between the player column's sections (covered by the menu list while L is held).
fn junction_bolts(vm: &Vm) -> (Vec<Value>, Vec<Value>) {
    let Some(canvas) = named_go(vm, "Canvas") else { return Default::default() };
    let (mut edge, mut sections) = (vec![], vec![]);
    for node in with_tr(&tr(&canvas), |t| t.children.clone()).unwrap_or_default() {
        let go = go_of(&node);
        if !with_go(&go, |g| g.name.starts_with("Middle Bolt")).unwrap_or(false) {
            continue;
        }
        let x = crate::ui::xf(vm, &node);
        let (cx, cy) = (x.origin[0], 600.0 - x.origin[1]);
        if (250.0..320.0).contains(&cx) {
            edge.push(go);
        } else if cx < 200.0 && (30.0..570.0).contains(&cy) {
            sections.push(go);
        }
    }
    (edge, sections)
}

pub(crate) fn set_hidden(go: &Value, hidden: bool) {
    let changed = with_go(go, |g| std::mem::replace(&mut g.port_hidden, hidden) != hidden).unwrap_or(false);
    if changed {
        mark_dirty(go);
        invalidate_input();
        bump_layout(go);
    }
}


/// Drops the cached focus targets after a scroll offset changed (their presented rectangles moved).
fn relayout(vm: &mut Vm) {
    crate::desktop_layout::rebuild(vm);
    vm.eng.focus_cache = None;
    invalidate_input();
}

/// Scrolls a region by `delta` rows (> 0 = further down). A game scroll view scrolls by itself first (or last when going
/// back up), the console squeeze covers the rest. Returns whether anything moved.
fn scroll_region(vm: &mut Vm, r: &ScrollRegion, delta: f32) -> bool {
    let mut left = if r.from_end { -delta } else { delta };
    let mut moved = false;
    let native = |vm: &mut Vm, d: f32| {
        let before = crate::desktop_layout::native_offset(vm, &r.native);
        vm.scroll_by(&r.native, 0.0, d);
        crate::desktop_layout::native_offset(vm, &r.native) - before
    };
    if !r.native.is_null() && left > 0.0 {
        // only as far as the list holds something: the game leaves blank rows below some of its texts
        let room = (r.native_range - crate::desktop_layout::native_offset(vm, &r.native)).max(0.0);
        let done = native(vm, left.min(room));
        moved |= done.abs() > 0.01;
        left -= done;
    }
    let pans = &mut vm.eng.desktop_layout.pans;
    let p = pans.entry(r.key).or_insert(0.0);
    let next = (*p + left).clamp(0.0, r.extra);
    left -= next - *p;
    moved |= (next - *p).abs() > 0.01;
    *p = next;
    if !r.native.is_null() && left < 0.0 {
        moved |= native(vm, left).abs() > 0.01;
    }
    if moved {
        relayout(vm);
    }
    moved
}

/// The innermost region on screen at a point (rows, y down; game x).
fn region_at(vm: &Vm, x: f32, y: f32) -> Option<ScrollRegion> {
    vm.eng.desktop_layout.regions.iter().filter(|r| contains(r.view, x, y) || contains(r.track, x, y))
        .min_by(|a, b| area(a).total_cmp(&area(b))).cloned()
}

fn contains([left, top, right, bottom]: [f32; 4], x: f32, y: f32) -> bool {
    left <= x && x < right && top <= y && y < bottom
}

fn area(r: &ScrollRegion) -> f32 {
    (r.view[2] - r.view[0]) * (r.view[3] - r.view[1])
}

/// The region holding the selection: the innermost whose columns contain it and whose rows it overlaps (it may lie
/// just under the view after a d-pad move).
fn region_of_focus(vm: &Vm) -> Option<ScrollRegion> {
    let f = vm.eng.focus_rect?;
    let cx = (f[0] + f[2]) / 2.0;
    vm.eng.desktop_layout.regions.iter()
        .filter(|r| cx >= r.view[0] && cx < r.view[2] && f[3] > r.view[1] - 1.0 && f[1] < r.view[3] + 1.0)
        .min_by(|a, b| area(a).total_cmp(&area(b))).cloned()
}

impl Console {
    /// The tutorial window shows a blinking key prompt (the arrows of the keyboard): in console mode it shows the controller's
    /// buttons instead.
    fn tutorial_prompts(&mut self, vm: &mut Vm) {
        let Some(tooltip) = vm.eng.user_comps.iter().find(|v| matches!(v, Value::Obj(o) if vm.types[o.ty as usize].name == "HoverTooltip")).cloned() else { return };
        if self.tutorial_sprites.is_empty() {
            for (field, glyph) in [("advanceOnly", "prompt-advance"), ("advanceOnly2", "prompt-advance-lit"), ("backOnly", "prompt-back"),
                ("backOnly2", "prompt-back-lit"), ("both", "prompt-both"), ("both2", "prompt-both-lit")] {
                let Some(at) = crate::vm::field_ref(vm, "HoverTooltip", field) else { continue };
                let Some(old) = crate::vm::read_field(&tooltip, at) else { continue };
                if std::env::var_os("NGU_CONSOLE_DEBUG").is_some() {
                    eprintln!("[tutorial] {field}: {:?}", with_comp(&old, |c| match &c.k { CK::Sprite(s) => Some((s.rect, s.ppu, s.pivot)), _ => None }));
                }
                let new = crate::glyphs::sprite(vm, glyph);
                if let Value::Obj(o) = &tooltip {
                    o.f.borrow_mut()[at.1] = new;
                }
                self.tutorial_sprites.push((at, old));
            }
        }
    }

    /// The home screen starts with a button selected: Load Autosave, else Load Game when a slot is used, else Create New Game.
    fn home_selection(&mut self, vm: &mut Vm) {
        let home = vm.at_desktop_start() && !crate::save_slots::choosing_save(vm);
        if !home {
            self.home_selected = false;
            return;
        }
        if self.home_selected || !vm.eng.focus.is_null() {
            return;
        }
        if let Some(go) = crate::save_slots::home_default(vm) {
            crate::focus::select_control(vm, &go);
            self.home_selected = !vm.eng.focus.is_null();
        }
    }

    /// The save screens (new game, save, load) start on a slot: the one being played, else the first that can be chosen. A chosen
    /// slot leads to the button that acts on it, and closing the screen returns to where it was opened from.
    fn slot_selection(&mut self, vm: &mut Vm) {
        let open = crate::save_slots::open_screen(vm);
        if self.slots.0 != open {
            let from = if self.slots.0 == 0 { vm.eng.focus.clone() } else { std::mem::take(&mut self.slots.1) };
            if open != 0 {
                let list = crate::focus::collect(vm);
                let slots: Vec<_> = list.iter().filter(|f| f.label.contains("Slot ")).collect();
                let playing = vm.eng.save_slots.active_slot().map(|i| format!("Slot {i}"));
                let Some(f) = slots.iter().find(|f| playing.as_ref().is_some_and(|p| f.label.contains(p))).or(slots.first()) else { return };
                crate::focus::select_control(vm, &f.go);
            } else if !vm.at_desktop_start() {
                // a new game opens on its story, whose only button is PLAY
                let list = crate::focus::collect(vm);
                match list.iter().find(|f| same(&f.go, &from) || f.label == PLAY) {
                    Some(f) => crate::focus::select_control(vm, &f.go),
                    None if list.is_empty() => return,
                    None => crate::focus::clear(vm),
                }
            }
            self.slots = (open, from, 0);
        }
        if self.slots.2 > 0 {
            self.slots.2 -= 1;
            if self.slots.2 == 0 {
                if let Some(go) = crate::save_slots::primary_button(vm) {
                    if crate::focus::collect(vm).iter().any(|f| same(&f.go, &go)) {
                        crate::focus::select_control(vm, &go);
                    }
                }
            }
        }
    }

    /// The selection always stands on something cross can press: a window that opens takes it (on its refusal when it asks a
    /// question), gives it back when it closes, and a button that disappears leaves it to its neighbour.
    fn keep_selection(&mut self, vm: &mut Vm) {
        let shown = crate::unity::INPUT_EPOCH.load(std::sync::atomic::Ordering::Relaxed);
        // what has just changed is not laid out yet, and what it replaces still answers in its place: wait four frames
        if shown != self.checked.0 {
            self.checked = (shown, if self.checked.1 == 0 { 4 } else { self.checked.1 }, self.checked.1 > 0);
        }
        let welcome = crate::input::offline_screen_visible(vm) && vm.eng.focus.is_null();
        if self.checked.1 > 1 {
            self.checked.1 -= 1;
            return;
        }
        if self.checked.1 == 0 && !welcome || self.hold || self.entering.is_some() || vm.dropdown_open()
            || vm.at_desktop_start() && !crate::save_slots::choosing_save(vm) {
            return;
        }
        // something changed again meanwhile: look again later
        self.checked = (shown, if self.checked.2 { 4 } else { 0 }, false);
        if self.carrying.is_some() {
            // an item in hand taken to a page with fewer places: over the closest one
            if let Some(place) = vm.eng.focus_rect.filter(|_| crate::focus::lost(vm)) {
                let places: Vec<_> = crate::focus::collect(vm).into_iter().filter(|f| crate::focus::draggable(vm, &f.go)).collect();
                if let Some(f) = crate::focus::nearest(&places, &place) {
                    crate::focus::select_control(vm, &f.go);
                }
            }
            return;
        }
        self.follow_panel(vm);
        let led = std::mem::take(&mut self.led);
        // a page opened from the player column (Rebirth, Spend EXP, Info 'n Stuff): the selection goes into it
        let left = vm.eng.desktop_layout.content_left();
        let outside = led && vm.eng.focus_rect.is_some_and(|r| r[2] <= left);
        if vm.eng.focus.is_null() && !welcome || !outside && !crate::focus::lost(vm) {
            return;
        }
        let (was, place) = (vm.eng.focus.clone(), vm.eng.focus_rect);
        if let Some(before) = self.under.take() {
            crate::focus::select_control(vm, &before);
            if crate::focus::lost(vm) {
                if let Some(f) = main_control(vm) {
                    crate::focus::select_control(vm, &f.go);
                }
            }
            return;
        }
        let list = crate::focus::collect(vm);
        let window = list.iter().find(|f| f.label == "Nah").or_else(|| list.iter().find(|f| f.label.starts_with(WELCOME) || list.len() == 1));
        if let Some(f) = window {
            self.under = Some(was);
            crate::focus::select_control(vm, &f.go);
        } else if let Some(f) = led.then(|| {
            // back on a page: on the button it was left by
            let menu = current_menu(vm);
            let opener = self.openers.remove(&menu).and_then(|go| list.iter().find(|f| same(&f.go, &go)).cloned());
            opener.or_else(|| main_control(vm))
        }).flatten() {
            crate::focus::select_control(vm, &f.go);
        } else if let Some(f) = place.and_then(|r| crate::focus::nearest(&list, &r)) {
            crate::focus::select_control(vm, &f.go);
        }
    }

    /// A panel that opens beside its button takes the selection, and gives it back when it closes.
    fn follow_panel(&mut self, vm: &mut Vm) {
        if let Some(opener) = self.panel.clone() {
            if panel_exit(vm).is_none() {
                self.panel = None;
                if crate::focus::lost(vm) {
                    crate::focus::select_control(vm, &opener);
                }
            }
            return;
        }
        let Some(label) = crate::focus::focused_label(vm) else { return };
        let Some((_, first)) = PANELS.iter().find(|(opener, _)| label.starts_with(opener)) else { return };
        if let Some(f) = panel_exit(vm).and_then(|_| {
            let left = vm.eng.desktop_layout.content_left();
            let mut list: Vec<_> = crate::focus::collect(vm).into_iter().filter(|f| f.rect[0] >= left).collect();
            list.sort_by(|a, b| (a.rect[0] + a.rect[1]).total_cmp(&(b.rect[0] + b.rect[1])));
            list.into_iter().find(|f| if first.is_empty() { f.label.is_empty() } else { f.label.starts_with(first) })
        }) {
            self.panel = Some(vm.eng.focus.clone());
            crate::focus::select_control(vm, &f.go);
        }
    }

    /// A console is put to sleep or its game closed right after a few presses: the game's autosave (every 30 s) comes three
    /// seconds after the last one, at most every ten seconds.
    fn save_after_presses(&mut self, vm: &mut Vm) {
        const TIMER: &str = "OpenFileDialog.autosaveTime.totalseconds";
        let now = vm.eng.time;
        if vm.eng.mouse_down || !vm.eng.keys_down.is_empty() {
            self.acted = Some(now);
        }
        if self.acted.is_none_or(|at| now - at < 3.0) || vm.at_desktop_start() {
            return;
        }
        if crate::dev::get(vm, TIMER).parse::<f64>().is_ok_and(|since| since < 10.0) {
            self.acted = Some(now - 2.0);
            return;
        }
        self.acted = None;
        crate::dev::set(vm, TIMER, "60");
    }

    /// Shows the player column or, while L is held, the menu list in its place; hides the other one.
    pub fn apply(&mut self, vm: &mut Vm) {
        let menu = current_menu(vm);
        if menu != self.opened {
            if !std::mem::take(&mut self.backing) {
                self.openers.remove(&menu);
                if self.entering.is_none() && !vm.eng.focus.is_null() {
                    self.openers.insert(self.opened, vm.eng.focus.clone());
                    self.previous = Some((menu, self.opened));
                }
            }
            self.opened = menu;
            self.panel = None;
            self.led = self.entering.is_none();
            new_page(vm);
            lists_to_top(vm, menu);
            self.repage.restyle();
        }
        self.tutorial_prompts(vm);
        self.enter_menu(vm);
        self.home_selection(vm);
        self.slot_selection(vm);
        self.keep_selection(vm);
        self.save_after_presses(vm);
        if self.columns.is_none() {
            self.columns = named_go(vm, "Features Canvas").zip(named_go(vm, "Player Panel Canvas"));
        }
        let Some((menus, player)) = self.columns.clone() else { return };
        set_hidden(&menus, !self.hold);
        set_hidden(&player, self.hold);
        let zoomed = vm.eng.desktop_layout.console_view_h < 599.5;
        if let Some(build) = named_go(vm, "Build #") {
            set_hidden(&build, zoomed);
        }
        if let Some((copy, original)) = vm.eng.console_switch.as_ref().and_then(|s| s.shop.clone()) {
            set_hidden(&original, true);
            set_hidden(&copy, false);
        }
        let (menu_edge, sections) = self.bolts.get_or_insert_with(|| junction_bolts(vm)).clone();
        for b in &menu_edge {
            set_hidden(b, true);
        }
        for b in &sections {
            set_hidden(b, self.hold);
        }
        self.repage.apply(vm);
        vm.eng.desktop_layout.console = true;
        vm.eng.desktop_layout.console_hold = self.hold;
    }

    /// Restores the PC presentation.
    fn release(&mut self, vm: &mut Vm) {
        if let Some(tooltip) = vm.eng.user_comps.iter().find(|v| matches!(v, Value::Obj(o) if vm.types[o.ty as usize].name == "HoverTooltip")).cloned() {
            for (at, old) in std::mem::take(&mut self.tutorial_sprites) {
                if let Value::Obj(o) = &tooltip {
                    o.f.borrow_mut()[at.1] = old;
                }
            }
        }
        if let Some((menus, player)) = self.columns.take() {
            set_hidden(&menus, false);
            set_hidden(&player, false);
        }
        if let Some(build) = named_go(vm, "Build #") {
            set_hidden(&build, false);
        }
        if let Some((copy, original)) = vm.eng.console_switch.as_ref().and_then(|s| s.shop.clone()) {
            set_hidden(&original, false);
            set_hidden(&copy, true);
        }
        for b in self.bolts.take().map(|(a, b)| [a, b].concat()).unwrap_or_default() {
            set_hidden(&b, false);
        }
        self.repage.release(vm);
        vm.eng.desktop_layout.reset_console();
        relayout(vm);
    }

    /// Notes that another menu is being opened: the selection of the one left is remembered, and the new one is given its
    /// own once its page has been laid out (the one it had, or the main control of the page the first time).
    fn leaving_menu(&mut self, vm: &Vm) {
        self.entering = Some((current_menu(vm), vm.eng.focus.clone(), 2));
    }

    fn enter_menu(&mut self, vm: &mut Vm) {
        let Some((from, was, wait)) = self.entering.take() else { return };
        if wait > 0 {
            self.entering = Some((from, was, wait - 1));
            return;
        }
        let remember = remember_cursor(vm);
        if remember && !was.is_null() && from != current_menu(vm) {
            self.memory.insert(from, was);
        }
        let now = current_menu(vm);
        if self.hold || !vm.eng.focus.is_null() {
            return;
        }
        if remember {
            if let Some(go) = self.memory.get(&now).cloned().filter(|go| active_in_hierarchy(go)) {
                crate::focus::select_control(vm, &go);
                self.follow(vm);
                // not on a button of a question answered since
                if !crate::focus::lost(vm) {
                    return;
                }
            }
        }
        if let Some(f) = main_control(vm) {
            crate::focus::select_control(vm, &f.go);
        }
    }

    fn step_menu(&mut self, vm: &mut Vm, delta: i32) {
        self.leaving_menu(vm);
        let Some((menus, _)) = self.columns.clone() else { return };
        let list = menu_buttons(vm, &menus);
        if list.is_empty() {
            return;
        }
        let now = current_menu(vm);
        let at = list.iter().position(|(_, id)| *id == now).map_or(0, |i| i as i32);
        let n = list.len() as i32;
        let next = ((at + delta) % n + n) % n;
        open(vm, &list[next as usize].0);
        crate::focus::clear(vm);
        new_page(vm);
    }

    /// Scrolls whatever region holds the selection so that it is fully on screen.
    fn follow(&mut self, vm: &mut Vm) {
        for _ in 0..4 {
            let (Some(f), Some(r)) = (vm.eng.focus_rect, region_of_focus(vm)) else { return };
            let (lo, hi) = (r.view[1] + MARGIN, r.view[3] - MARGIN);
            let delta = if f[3] > hi { (f[3] - hi).min(f[1] - lo).max(0.0) } else if f[1] < lo { f[1] - lo } else { 0.0 };
            if delta.abs() < 0.5 || !scroll_region(vm, &r, delta) {
                return;
            }
            crate::focus::refresh_rect(vm);
        }
    }

    /// The game's own keyboard shortcuts on the R layer: the game reads the key, so the button presses it.
    fn shortcut(&mut self, vm: &mut Vm, c: char) -> Option<Click> {
        const SHIFT: i32 = 304;
        const CTRL: i32 = 306;
        // a click with a modifier key (the original's shift + click and ctrl + click) on the selection
        let modified = |vm: &mut Vm, key: i32| {
            crate::focus::activation_point(vm).map(|(x, y)| Click { x, y, button: 0, phase: Phase::Full, key })
        };
        const Q: i32 = 113;
        const LEFT: i32 = 276;
        const RIGHT: i32 = 275;
        let key = |ch: char| ch as i32;
        let menu = current_menu(vm);
        let code = match menu {
            // adventure: three pages of skills on the face buttons and up / down; left / right change the zone
            3 => {
                if c == 'n' {
                    self.skill_page = (self.skill_page + 1) % 3;
                    let name = ["Attack skills", "Defense skills", "Special skills"][self.skill_page as usize];
                    crate::dev::call(vm, "Character.tooltip.showOverrideTooltip", &[name, "1.2"]);
                    return None;
                }
                let slot = match c { 'x' => Some(0), 'o' => Some(1), 's' => Some(2), 't' => Some(3), 'u' => Some(4), 'd' => Some(5), _ => None };
                match c {
                    'l' => Some(LEFT),
                    'r' => Some(RIGHT),
                    _ => slot.and_then(|i| SKILLS[self.skill_page as usize].chars().nth(i)).map(key),
                }
            }
            // the secret combination lock of the Fight Boss menu (F A R T S)
            15 => match c { 'x' => Some(key('f')), 'o' => Some(key('a')), 's' => Some(key('r')), 't' => Some(key('t')), 'u' => Some(key('s')), _ => None },
            // inventory: pages with left / right, boosts and merging on the item under the selection, ctrl + click on it
            // (wiki "Inventory shortcuts": ctrl + click trash / consume, shift + click protect, Q / W / E + click turn a boost
            // into power / toughness / special)
            4 => match c {
                'x' => return modified(vm, CTRL),
                's' => return modified(vm, SHIFT),
                'u' => return modified(vm, Q),
                'd' => return modified(vm, key('w')),
                'n' => return modified(vm, key('e')),
                // A / D + click: the game reads the keys on the hover only with "Simple Inventory Shortcuts" on (off by default)
                'o' => return modified(vm, key('a')),
                't' => return modified(vm, key('d')),
                'l' | 'r' => {
                    let pages = crate::dev::call(vm, "Character.inventoryController.curPages", &[]).rsplit("-> ").next()
                        .and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(1).clamp(1, 10);
                    let page = crate::dev::get(vm, "Character.inventoryController.inventory[0].id").trim().parse::<i32>().unwrap_or(0) / 60;
                    let page = (page + if c == 'l' { -1 } else { 1 }).clamp(0, pages - 1);
                    Some(if page == 9 { key('0') } else { key('1') + page })
                }
                _ => None,
            },
            // cards: pages, ctrl + click throws a card away, shift + click protects it (wiki "Cards")
            55 => match c {
                'x' => return modified(vm, CTRL),
                's' => return modified(vm, SHIFT),
                'l' => Some(LEFT),
                'r' => Some(RIGHT),
                _ => None,
            },
            // everywhere else: shift + click on the selection (custom buttons); take the energy, the magic or the third
            // resource back from every feature; turn the pages
            _ => match c {
                'l' | 'r' => {
                    let controls = crate::focus::collect(vm);
                    let button = crate::repage::turn(vm, &controls, c == 'r')?;
                    let selected = vm.eng.focus.clone();
                    crate::focus::select_control(vm, &button);
                    let at = crate::focus::activation_point(vm);
                    crate::focus::select_control(vm, &selected);
                    return at.map(|(x, y)| Click { x, y, button: 0, phase: Phase::Full, key: 0 });
                }
                'x' => return modified(vm, SHIFT),
                't' => Some(key('r')),
                's' => Some(key('t')),
                'o' => Some(key('f')),
                _ => None,
            },
        };
        if let Some(code) = code {
            vm.eng.keys_edge.insert(code);
        }
        None
    }

    /// Whether the menu list is held open or an item is carried: what a host that loses the focus must end.
    pub(crate) fn holds(&self) -> bool {
        self.hold || self.carrying.is_some()
    }

    /// Whether an item is in hand: a finger or a mouse button puts it back first.
    pub(crate) fn carries(&self) -> bool {
        self.carrying.is_some()
    }

    /// Forgets the last move, whose opposite would go back (tests).
    pub(crate) fn forget_move(&mut self) {
        self.came = None;
    }

    /// Applies a controller input; returns the click to perform, if any.
    pub fn input(&mut self, vm: &mut Vm, pad: Pad) -> Option<Click> {
        /// Where an item in hand came from once its page was turned: nowhere on the screen.
        const AWAY: (f32, f32) = (-1.0, -1.0);
        if matches!(pad, Pad::Activate | Pad::Secondary | Pad::Shortcut(_)) {
            self.acted = Some(vm.eng.time);
        }
        if crate::numpad::is_open(vm) {
            return crate::numpad::input(vm, pad);
        }
        if self.hold {
            match pad {
                Pad::Dir(d @ ('u' | 'd')) => {
                    if let Some((menus, _)) = &self.columns {
                        let list = menu_buttons(vm, menus);
                        if let Some(index) = list.iter().position(|(go, _)| same(go, &vm.eng.focus)) {
                            let next = if d == 'u' { index.checked_sub(1) } else { Some(index + 1) };
                            if let Some((go, _)) = next.and_then(|n| list.get(n)) {
                                crate::focus::select_control(vm, go);
                                self.follow(vm);
                            }
                        }
                    }
                }
                Pad::Scroll(_, dy) => {
                    if let Some(region) = vm.eng.desktop_layout.regions.iter().find(|r| r.key == LIST).cloned() {
                        scroll_region(vm, &region, dy);
                    }
                }
                Pad::HoldEnd | Pad::Back => {
                    let chosen = (pad == Pad::HoldEnd).then(|| {
                        self.columns.as_ref().and_then(|(menus, _)| {
                            menu_buttons(vm, menus).into_iter().find(|(go, _)| same(go, &vm.eng.focus))
                        })
                    }).flatten();
                    self.hold = false;
                    self.apply(vm);
                    crate::focus::clear(vm);
                    let previous = std::mem::take(&mut self.focus_before_hold);
                    let next = chosen.filter(|(_, id)| *id != current_menu(vm));
                    if next.is_some() {
                        self.entering = Some((current_menu(vm), std::mem::take(&mut self.focus_before_hold), 2));
                    }
                    if let Some((go, _)) = &next {
                        crate::save_slots::close_for_console_navigation(vm);
                        open(vm, go);
                        new_page(vm);
                    }
                    relayout(vm);
                    if next.is_none() && active_in_hierarchy(&previous) {
                        crate::focus::select_control(vm, &previous);
                    }
                }
                _ => {}
            }
            return None;
        }
        let mut pad = pad;
        if self.carrying.is_some() {
            if matches!(pad, Pad::Shortcut('l' | 'r')) && matches!(current_menu(vm), 4 | 55) {
                // the page turns under the item: the game must know what is held before its places change
                if !vm.start_drag() {
                    return None;
                }
                self.carrying = Some(AWAY);
            } else if !matches!(pad, Pad::Dir(_) | Pad::Activate | Pad::Back | Pad::Scroll(..) | Pad::Info | Pad::HoldEnd) {
                // anything else leaves the page or clicks on it: the item goes back first
                pad = Pad::Back;
            }
        }
        // a tutorial window is up and nothing is selected: cross goes on, circle goes back (the keyboard's arrows)
        if matches!(pad, Pad::Activate | Pad::Back) && vm.eng.focus.is_null() && tutorial_active(vm) {
            crate::dev::call(vm, if pad == Pad::Activate { "HoverTooltip.advance" } else { "HoverTooltip.back" }, &[]);
            return None;
        }
        let modal = match pad {
            Pad::Dir('u') => 'u',
            Pad::Dir('d') => 'd',
            Pad::Activate => 'a',
            Pad::Back => 'b',
            _ => ' ',
        };
        if !vm.eng.desktop_layout.console_modal && vm.dropdown_navigate(modal) {
            return None;
        }
        let click = |vm: &mut Vm, button| crate::focus::activation_point(vm).map(|(x, y)| Click { x, y, button, phase: Phase::Full, key: 0 });
        match pad {
            // nothing selected (circle let go of it): start again from the page's main control
            Pad::Dir(_) | Pad::Activate if vm.eng.focus.is_null() && !vm.at_desktop_start() && self.carrying.is_none() => {
                // where circle let go of it, if it is still there
                let before = std::mem::take(&mut self.let_go);
                if let Some(f) = crate::focus::collect(vm).into_iter().find(|f| same(&f.go, &before)).or_else(|| main_control(vm)) {
                    crate::focus::select_control(vm, &f.go);
                    self.follow(vm);
                }
                None
            }
            Pad::Dir(d) => {
                let before = vm.eng.focus.clone();
                // the opposite of the last move returns to where it came from, wherever geometry would lead
                if let Some((from, _, _)) = self.came.take().filter(|(_, to, back)| *back == d && same(to, &before)) {
                    crate::focus::select_control(vm, &from);
                    if !crate::focus::lost(vm) {
                        self.follow(vm);
                        return None;
                    }
                    crate::focus::select_control(vm, &before);
                }
                crate::focus::navigate(vm, d);
                // at the edge of a region that scrolls: scroll it and look again (the next rows were clipped)
                if matches!(d, 'u' | 'd') && same(&before, &vm.eng.focus) {
                    let step = if d == 'd' { STEP } else { -STEP };
                    for _ in 0..6 {
                        let Some(r) = region_of_focus(vm) else { break };
                        if !scroll_region(vm, &r, step) {
                            break;
                        }
                        crate::focus::refresh_rect(vm);
                        crate::focus::navigate(vm, d);
                        if !same(&before, &vm.eng.focus) {
                            break;
                        }
                    }
                }
                self.follow(vm);
                if !same(&before, &vm.eng.focus) {
                    let back = match d { 'u' => 'd', 'd' => 'u', 'l' => 'r', _ => 'l' };
                    self.came = Some((before, vm.eng.focus.clone(), back));
                }
                None
            }
            Pad::Activate => {
                // cross picks up what can be dragged (an item) and puts it down on the selection: merges and swaps are the game's
                if self.carrying.take().is_some() {
                    return crate::focus::activation_point(vm).map(|(x, y)| Click { x, y, button: 0, phase: Phase::Release, key: 0 });
                }
                if let Some((x, y)) = crate::focus::activation_point(vm).filter(|_| crate::focus::draggable(vm, &vm.eng.focus.clone())) {
                    self.carrying = Some((x, y));
                    return Some(Click { x, y, button: 0, phase: Phase::Press, key: 0 });
                }
                let press = click(vm, 0);
                self.backing = crate::focus::focused_label(vm).is_some_and(|l| goes_back(&l));
                if crate::focus::focused_label(vm).is_some_and(|l| l == PLAY) {
                    // the tutorial comes next: it goes on with cross while nothing is selected
                    crate::focus::clear(vm);
                }
                if crate::save_slots::is_row(vm, &vm.eng.focus) {
                    self.slots.2 = 3;
                }
                if crate::focus::focused_label(vm).is_some_and(|l| l.starts_with(WELCOME)) {
                    // the game's page comes next: start on its main control
                    crate::focus::clear(vm);
                    self.entering = Some((current_menu(vm), Value::Null, 4));
                }
                press
            }
            Pad::Secondary => click(vm, 1),
            Pad::Back if self.carrying.is_some() => {
                // circle puts the item back where it was
                let (x, y) = self.carrying.take()?;
                if (x, y) == AWAY {
                    for (from, to) in [("Character.inventory.item1", "Character.inventory.item2"), ("Character.cardsController.beginDrag", "Character.cardsController.endDrag")] {
                        let held = crate::dev::get(vm, from);
                        crate::dev::set(vm, to, held.trim());
                    }
                }
                Some(Click { x, y, button: 0, phase: Phase::Release, key: 0 })
            }
            // in a window that asks a question, circle refuses
            Pad::Back if self.under.is_some() && crate::focus::focused_label(vm).is_some_and(|l| l == "Nah" || l == "Yeah") => {
                let refuse = crate::focus::collect(vm).into_iter().find(|f| f.label == "Nah")?;
                crate::focus::select_control(vm, &refuse.go);
                click(vm, 0)
            }
            // in a panel, circle closes it
            Pad::Back if self.panel.is_some() && panel_exit(vm).is_some() => {
                let exit = panel_exit(vm)?;
                crate::focus::select_control(vm, &exit.go);
                click(vm, 0)
            }
            Pad::Back => {
                if vm.back_from_desktop_picker() {
                    return None;
                }
                // a page opened by a button, Start or Select: circle returns to the one it was opened from (all a Back button of
                // the game does is open a page, always the same); otherwise it presses the page's Back button
                let (left, menu) = (vm.eng.desktop_layout.content_left(), current_menu(vm));
                if let Some((_, from)) = self.previous.take().filter(|(page, _)| *page == menu && !vm.at_desktop_start()) {
                    self.backing = true;
                    crate::autoplay::swap_menu(vm, from);
                    new_page(vm);
                } else if let Some(back) = crate::focus::collect(vm).into_iter().find(|f| f.rect[0] >= left && goes_back(&f.label)) {
                    self.backing = true;
                    crate::focus::select_control(vm, &back.go);
                    return click(vm, 0);
                } else {
                    if !vm.eng.focus.is_null() {
                        self.let_go = vm.eng.focus.clone();
                    }
                    crate::focus::clear(vm);
                }
                None
            }
            Pad::Prev | Pad::Next if !vm.at_desktop_start() && !vm.eng.desktop_layout.console_modal => {
                crate::save_slots::close_for_console_navigation(vm);
                self.step_menu(vm, if pad == Pad::Prev { -1 } else { 1 });
                None
            }
            Pad::Prev | Pad::Next => None,
            Pad::HoldStart if !vm.at_desktop_start() && !vm.eng.desktop_layout.console_modal => {
                let (menus, _) = self.columns.as_ref()?;
                let now = current_menu(vm);
                let list = menu_buttons(vm, menus);
                let (go, _) = list.iter().find(|(_, id)| *id == now).or(list.first())?;
                self.focus_before_hold = vm.eng.focus.clone();
                self.hold = true;
                vm.eng.desktop_layout.pans.remove(&LIST);
                self.apply(vm);
                relayout(vm);
                crate::focus::select_control(vm, go);
                self.follow(vm);
                None
            }
            Pad::HoldStart | Pad::HoldEnd => None,
            Pad::Info => {
                self.info = !self.info;
                None
            }
            Pad::Settings | Pad::InfoStuff if !vm.at_desktop_start() && !vm.eng.desktop_layout.console_modal => {
                let (from, to) = (current_menu(vm), if pad == Pad::Settings { SETTINGS_MENU } else { INFO_MENU });
                if from != to {
                    self.openers.insert(from, vm.eng.focus.clone());
                    self.previous = Some((to, from));
                }
                self.leaving_menu(vm);
                crate::save_slots::close_for_console_navigation(vm);
                crate::autoplay::swap_menu(vm, to);
                crate::focus::clear(vm);
                new_page(vm);
                None
            }
            Pad::Settings | Pad::InfoStuff => None,
            Pad::Shortcut(c) => self.shortcut(vm, c),
            Pad::Scroll(_, dy) => {
                // the time away: its only button stands under the news, so the stick moves the news and the gains together
                if vm.eng.desktop_layout.console_modal {
                    for r in vm.eng.desktop_layout.regions.clone() { scroll_region(vm, &r, dy); }
                    return None;
                }
                // the right stick scrolls: the part under the selection, else the biggest part of the page that scrolls
                let h = vm.eng.screen.1 as f32;
                let under = crate::focus::pointer(vm).and_then(|(x, y)| region_at(vm, x, h - y));
                let area = |r: &&ScrollRegion| (r.view[2] - r.view[0]) * (r.view[3] - r.view[1]);
                let r = under.or_else(|| vm.eng.desktop_layout.regions.iter().filter(|r| r.extra + r.native_range > 0.5).max_by(|a, b| area(a).total_cmp(&area(b))).cloned());
                if let Some(r) = r {
                    scroll_region(vm, &r, dy);
                }
                None
            }
        }
    }

    /// Mouse wheel at a game point (y up, like `Engine::mouse`); `true` when a console region took it.
    pub fn wheel(&mut self, vm: &mut Vm, x: f32, y: f32, notches: f32) -> bool {
        let Some(r) = region_at(vm, x, 600.0 - y) else { return false };
        scroll_region(vm, &r, -notches * STEP);
        true
    }

    /// Capture the pointer on the same scrollbar geometry used by the renderer.
    pub(crate) fn scrollbar_pointer(&mut self, vm: &mut Vm) -> bool {
        let (x, y) = (vm.eng.mouse.0, 600.0 - vm.eng.mouse.1);
        if vm.eng.mouse_down_edge && vm.eng.mouse_button == 0 {
            if let Some(r) = vm.eng.desktop_layout.regions.iter().find(|r| contains(r.track, x, y)) {
                let pan = vm.eng.desktop_layout.pans.get(&r.key).copied().unwrap_or_default();
                let (top, h) = r.grip(pan);
                let grab = if (top..top + h).contains(&y) { y - top } else { h / 2.0 };
                self.scrollbar_drag = Some((r.key, grab));
            }
        }
        let Some((key, grab)) = self.scrollbar_drag else { return false };
        if vm.eng.mouse_up_edge || !vm.eng.mouse_down {
            self.scrollbar_drag = None;
        } else if let Some(r) = vm.eng.desktop_layout.regions.iter().find(|r| r.key == key).cloned() {
            let pan = vm.eng.desktop_layout.pans.get(&key).copied().unwrap_or_default();
            let (_, h) = r.grip(pan);
            let travel = (r.track[3] - r.track[1] - h).max(0.01);
            let fraction = ((y - grab - r.track[1]) / travel).clamp(0.0, 1.0);
            let delta = (r.native_range + r.extra) * fraction - r.native_off - pan;
            if delta.abs() > 0.01 {
                scroll_region(vm, &r, delta);
            }
        }
        true
    }
}

/// A page opens at its top: some of the game's lists are authored part-way down, or stay where they were left. The
/// adventure's log keeps its place.
fn lists_to_top(vm: &mut Vm, menu: i32) {
    if menu == ADVENTURE_MENU { return; }
    let left = vm.eng.desktop_layout.content_left().min(crate::save_slots::CONTENT_LEFT);
    for view in vm.eng.scrollrects.clone() {
        let at = crate::ui::xf(vm, &transform_of(&view));
        let shown = (left - 10.0..960.0).contains(&at.origin[0]) && (0.0..=600.0).contains(&at.origin[1]);
        if shown && active_in_hierarchy(&go_of(&view)) && crate::desktop_layout::native_offset(vm, &view) > 0.5 {
            // outside console mode's own regions `scroll_by` works on any list
            let console = std::mem::take(&mut vm.eng.desktop_layout.console);
            vm.scroll_by(&view, 0.0, -1e6);
            vm.eng.desktop_layout.console = console;
        }
    }
}

/// Where a page starts when its first useful control in reading order is not the one players come for: menu number, label or
/// node name.
const STARTS: &[(i32, &str)] = &[
    (3, "Idle Mode"), (4, "Slot (1)"), (7, "Blood NUMBER"), (9, "Harvest"), (23, "Rebirth"), (24, "Slot (1)"), (30, "Slot (1)"), (39, "Toggle"), (41, "Slot (1)"), (43, "Attack/Defense"), (48, "START AN AMAZING"), (49, "Slot (1)"), (53, "Controller + Border (1)"), (55, "Pod"),
];
/// The button that leaves a new game's story.
const PLAY: &str = "PLAY";
/// The button that leaves the Welcome Back screen.
const WELCOME: &str = "On To The Game";
/// The panels that open beside or over their button: (the button, the control they start on, "" for their first slot).
const PANELS: &[(&str, &str)] = &[("Tag Panel", "Energy NGU Speed"), ("Bonuses Panel", "Close Panel"), ("Loadouts", "Equip Current"), ("Item Daycare", ""), ("MacGuffin", "")];
/// The buttons that close them.
const PANEL_EXITS: &[&str] = &["Close Panel", "Back to Inventory", "Back"];
/// The label of a page's way out: "Back", "Back to Adventure", "BACK".
fn goes_back(label: &str) -> bool {
    label.trim_start_matches("<b>").get(..4).is_some_and(|start| start.eq_ignore_ascii_case("back"))
}

/// What a page never starts on when it has anything else: help, ways out, page and filter buttons, toggles of the header.
const ASIDE: &[&str] = &["WTF do", "Back", "Quit", "Page ", "Clear Filter", "Save Diggers", "Clear Active", "Cap Saved", "Tag Panel", "Bonuses Panel", "Check", "BEAST QUIRKS"];

/// The control a page opened for the first time starts on: the one of `STARTS`, else the first "+", else the first control in
/// reading order that is not set aside.
pub(crate) fn main_control(vm: &mut Vm) -> Option<crate::focus::Focusable> {
    let left = vm.eng.desktop_layout.content_left();
    let menu = current_menu(vm);
    let mut page: Vec<_> = crate::focus::collect(vm).into_iter().filter(|f| f.rect[0] + f.rect[2] >= 2.0 * left).collect();
    page.sort_by(|a, b| (a.rect[1], a.rect[0]).partial_cmp(&(b.rect[1], b.rect[0])).unwrap_or(std::cmp::Ordering::Equal));
    let named = |f: &crate::focus::Focusable, text: &str| f.label.trim_start_matches("<b>").starts_with(text) || with_go(&f.go, |g| g.name == text).unwrap_or(false);
    let start = page.iter().position(|f| f.label.starts_with(WELCOME)).or_else(|| STARTS.iter().filter(|(id, _)| *id == menu).find_map(|(_, text)| page.iter().position(|f| named(f, text))))
        .or_else(|| page.iter().position(|f| f.label == "+"))
        .or_else(|| page.iter().position(|f| {
            let label = f.label.trim_start_matches("<b>").trim_start();
            // the page buttons drawn for the console keep the game's own text ("1-84")
            !with_go(&f.go, |g| g.name.starts_with("Page ")).unwrap_or(false) && !ASIDE.iter().any(|text| label.len() >= text.len() && label.is_char_boundary(text.len()) && label[..text.len()].eq_ignore_ascii_case(text))
        }))
        .unwrap_or(0);
    (start < page.len()).then(|| page.swap_remove(start))
}

fn panel_exit(vm: &mut Vm) -> Option<crate::focus::Focusable> {
    let left = vm.eng.desktop_layout.content_left();
    crate::focus::collect(vm).into_iter().find(|f| f.rect[0] >= left && PANEL_EXITS.contains(&f.label.as_str()))
}

/// A new menu starts at its top.
fn new_page(vm: &mut Vm) {
    vm.eng.desktop_layout.pans.retain(|k, _| *k == COLUMN);
}

/// Turns the console presentation on or off to match the setting and keeps its scale (the shell calls this every frame
/// with the screen size, before drawing).
pub fn sync(vm: &mut Vm) -> bool {
    follow_theme(vm);
    let on = enabled(vm);
    let mut console = vm.eng.console.take();
    match (on, console.as_mut()) {
        (true, None) => {
            let mut c = Box::<Console>::default();
            crate::focus::clear(vm);
            c.apply(vm);
            console = Some(c);
        }
        (true, Some(c)) => c.apply(vm),
        (false, Some(c)) => {
            c.release(vm);
            crate::focus::clear(vm);
            console = None;
        }
        (false, None) => {}
    }
    vm.eng.console = console;
    on
}

/// Sets the rows shown for a screen size (console mode only); returns (pixels per game pixel, rows, logical width).
pub fn fit_screen(vm: &mut Vm, w: f32, h: f32) -> (f32, f32, f32) {
    let (k, rows, width) = view(vm, w, h);
    let d = &mut vm.eng.desktop_layout;
    if (d.console_view_h - rows).abs() > 0.01 {
        d.console_view_h = rows;
        d.pans.clear();
    }
    (k, rows, width)
}

/// Click on one of the settings buttons; `true` when handled.
pub(crate) fn click(vm: &mut Vm, go: &Value) -> bool {
    let Some(s) = &vm.eng.console_switch else { return false };
    if same(go, &s.on) || same(go, &s.off) {
        let on = same(go, &s.on);
        set_enabled(vm, on);
        return true;
    }
    if let Some(p) = s.scales.iter().find(|(g, _)| same(g, go)).map(|(_, p)| *p) {
        set_scale(vm, p);
        return true;
    }
    if same(go, &s.memory.0) || same(go, &s.memory.1) {
        let on = same(go, &s.memory.0);
        set_remember_cursor(vm, on);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn texts_name_the_buttons() {
        let say = |t: &str| super::console_words(t).unwrap_or_default();
        assert_eq!(say("A+Click item: x\nD+Click item: y\nCTRL+Click item: z\nSHIFT+Click item: t"),
            "R + circle: x\nR + triangle: y\nR + cross: z\nR + square: t");
        assert_eq!(say("SHORTCUT: Tap R to reclaim Energy"), "SHORTCUT: Press R + triangle to reclaim Energy");
        assert_eq!(super::console_words("Gained 5 gold"), None);
        assert_eq!(say("<b>Parry [R]</b>\n\nCooldown: 5"), "<b>Parry [R + square]</b>\n\nCooldown: 5");
        assert_eq!(say("<b>OH SHIT! [B]</b>"), "<b>OH SHIT! [R + up, page 3]</b>");
        assert_eq!(super::console_words("<b>Parry [R + square]</b>"), None);
    }
}
