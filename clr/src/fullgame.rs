//! The full-game script: plays the whole game through the engine and reports OK / KO / SKIP per step.
//!
//! `clr <dll> fullgame <prepared folder> [report file] [game hours]`, or [`run`] from a host or a test.
//! A step that needs a game class the loaded assembly does not have (a synthetic test game) is skipped, not failed.
//! The process exit code is non-zero when one step is KO. Every step also checks that no game exception was reported.

use crate::unity::{go_of, with_comp, with_go, CK};
use crate::value::Value;
use crate::Vm;
use std::path::PathBuf;

/// Result of one step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    Ko,
    Skip,
}

/// One line of the report.
#[derive(Clone, Debug)]
pub struct Check {
    pub name: String,
    pub status: Status,
    pub detail: String,
}

/// What to play.
pub struct Options {
    /// Hours of game time for the long progression (30 ticks per second of game time).
    pub hours: f32,
    /// Folder for the steps' temporary saves. Never the player's saves.
    pub workdir: PathBuf,
}

const TICK: f32 = 1.0 / 30.0;
const UNLOCK: &str = include_str!("../../dev/unlock.steps");
const COMPLETE: &str = include_str!("../../dev/complete.steps");

fn frames(vm: &mut Vm, n: usize) {
    for _ in 0..n {
        vm.frame(TICK);
    }
}

fn steps(vm: &mut Vm, list: &[&str]) {
    let owned: Vec<String> = list.iter().map(|s| s.to_string()).collect();
    crate::script::run_steps(vm, &owned);
}

fn number(vm: &mut Vm, path: &str) -> Option<f64> {
    crate::dev::get(vm, path).trim().parse().ok()
}

fn has_class(vm: &Vm, name: &str) -> bool {
    crate::save_slots::game_component(vm, name).is_some()
}

fn base64_save(vm: &mut Vm) -> Result<String, String> {
    let c = crate::save_slots::game_component(vm, "ImportExport").ok_or("no ImportExport component")?;
    let v = crate::save_slots::game_call(vm, &c, "getBase64Data", vec![])?;
    crate::bcl_core::to_string(vm, &v).map_err(|_| "the save is not a string".to_string())
}

fn open_save(vm: &mut Vm, text: &str) -> Result<(), String> {
    crate::save_slots::load_into_game(vm, text)
}

fn load_base64(vm: &mut Vm, text: &str) -> Result<(), String> {
    let c = crate::save_slots::game_component(vm, "ImportExport").ok_or("no ImportExport component")?;
    crate::save_slots::game_call(vm, &c, "loadBase64ToData", vec![Value::str(text)]).map(|_| ())
}

struct Report {
    checks: Vec<Check>,
}

impl Report {
    fn add(&mut self, name: &str, status: Status, detail: impl Into<String>) {
        let detail = detail.into();
        println!("[fullgame] {:<5} {name}: {detail}", match status { Status::Ok => "OK", Status::Ko => "KO", Status::Skip => "SKIP" });
        self.checks.push(Check { name: name.into(), status, detail });
    }
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        self.add(name, if ok { Status::Ok } else { Status::Ko }, detail);
    }
    fn skip(&mut self, name: &str, why: &str) {
        self.add(name, Status::Skip, why);
    }
}

/// Plays the game loaded in `vm` (scene loaded, `awake_all` done, a few frames run). Returns every step.
pub fn run(vm: &mut Vm, opts: &Options) -> Vec<Check> {
    let mut r = Report { checks: vec![] };
    let _ = std::fs::create_dir_all(&opts.workdir);
    let game = has_class(vm, "Character") && has_class(vm, "MenuSwapper") && has_class(vm, "ImportExport");
    let errors_before = vm.eng.exceptions;

    // 1. The title screen is up.
    let screen = crate::dev::ui(vm);
    r.check("title screen", !screen.trim().is_empty(), format!("{} lines on screen", screen.lines().count()));
    if !game {
        r.skip("game steps", "the loaded assembly is not the game (synthetic data)");
        r.check("no exception", vm.eng.exceptions == errors_before, format!("{} reported", vm.eng.exceptions - errors_before));
        return r.checks;
    }

    // 2. A new game starts and energy grows like the original (recorded: +58 in 60 s from 250).
    // The save picker's title screen (as in the applications): create a game in slot 1, then play.
    steps(vm, &["click,Create New Game", "click,Slot 1", "click,Create New Game", "w,30", "click,PLAY", "w,10"]);
    let start = number(vm, "Character.curEnergy");
    r.check("new game", start.is_some_and(|e| e >= 250.0), format!("energy {start:?}"));
    frames(vm, 1800);
    let after = number(vm, "Character.curEnergy");
    let gain = after.zip(start).map(|(a, s)| a - s);
    r.check("60 s of progress", gain.is_some_and(|g| (50.0..=66.0).contains(&g)), format!("gained {gain:?} (original: 58)"));

    // The original's Save Game button pays 200 AP once every 23 hours, even if the file dialog is cancelled (ADR 0019).
    steps(vm, &["set,Character.settings.dailySaveRewardTime.totalseconds,90000"]);
    let ap = |vm: &mut Vm| number(vm, "Character.arbitrary.curArbitraryPoints");
    let before = ap(vm);
    steps(vm, &["click,Save Game", "w,2"]);
    let paid = ap(vm);
    steps(vm, &["click,Main Menu", "w,2", "click,Save Game", "w,2"]);
    let again = ap(vm);
    steps(vm, &["click,Main Menu", "w,2"]);
    r.check(
        "daily save reward",
        before.zip(paid).is_some_and(|(b, p)| p - b == 200.0) && paid == again,
        format!("AP {before:?} -> {paid:?} -> {again:?}"),
    );

    // 3. Open every menu in the new game, as it is (the original raises nothing), then unlock every feature and do it again.
    let roots = crate::dev::menu_roots(vm);
    let before = vm.eng.exceptions;
    let (shown, _) = open_every_menu(vm);
    r.check("menus of a new game without exception", roots.len() >= 50 && vm.eng.exceptions == before, format!("{shown} of {} menus opened, {} exceptions", roots.len(), vm.eng.exceptions - before));
    let lines: Vec<&str> = UNLOCK.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    steps(vm, &lines);
    steps(vm, &["ultimate"]);
    let before = vm.eng.exceptions;
    let (shown, empty) = open_every_menu(vm);
    r.check("menus", roots.len() >= 50 && empty.is_empty(), format!("{shown} of {} menus shown, empty: {empty:?}", roots.len()));
    r.check("menus without exception", vm.eng.exceptions == before, format!("{} exceptions", vm.eng.exceptions - before));

    // 4. A long progression, one hour at a time: no exception, the game stays valid and every hourly save loads back.
    let hours = opts.hours.max(0.0);
    let mut hour = 0.0f32;
    let mut last_save = String::new();
    let long_before = vm.eng.exceptions;
    let mut energy = number(vm, "Character.curEnergy").unwrap_or(0.0);
    let mut energy_ok = true;
    while hour < hours {
        let step = (hours - hour).min(1.0);
        frames(vm, (step * 3600.0 * 30.0) as usize);
        hour += step;
        match base64_save(vm) {
            Ok(s) if !s.is_empty() => last_save = s,
            Ok(_) | Err(_) => {
                energy_ok = false;
            }
        }
        let now = number(vm, "Character.curEnergy").unwrap_or(f64::NAN);
        if now.is_nan() || now < 0.0 {
            energy_ok = false;
        }
        energy = now;
    }
    r.check("long progression", energy_ok && vm.eng.exceptions == long_before, format!("{hours} h played, energy {energy}, {} exceptions", vm.eng.exceptions - long_before));
    let _ = std::fs::write(opts.workdir.join("long-run.sav"), &last_save);

    // 5. Save and load. The game itself adjusts a few fields on its first load, so the check is that a loaded game
    // saves back to the same bytes, however many times it is loaded.
    clock(1_700_000_000);
    match base64_save(vm) {
        Ok(first) => {
            let loaded = load_base64(vm, &first);
            let second = base64_save(vm);
            let reloaded = second.as_ref().map(|s| load_base64(vm, s));
            let third = base64_save(vm);
            let stable = second.is_ok() && second == third;
            r.check(
                "save round trip",
                loaded.is_ok() && matches!(reloaded, Ok(Ok(()))) && stable,
                format!("{} bytes, stable after load {stable}, first save and first reload {}", first.len(), if second.as_ref() == Ok(&first) { "identical" } else { "differ (the game's own load adjustments)" }),
            );
        }
        Err(e) => r.check("save round trip", false, e),
    }

    // The original computes (int)(float * float) in double precision: with both quest speed-ups the quest timer threshold
    // is 20303 (the original's value, read from its own saves), not 20304.
    steps(vm, &["set,Character.arbitrary.hasFasterQuests,true", "set,Character.inventory.itemList.fadComplete,true"]);
    let threshold = crate::dev::call(vm, "BeastQuestController.timerThreshold", &[]);
    r.check("float arithmetic like the original", threshold.ends_with("-> 20303"), threshold);

    // 6. Offline progress: a save loaded after an absence applies the game's own offline calculation.
    offline(vm, &mut r);

    // 7. Console mode: every focusable element answers the controller and nothing raises.
    console(vm, &mut r, roots.len());
    controller(vm, &mut r);

    // 8. The late game: each feature is used once, up to a finished challenge and Evil difficulty.
    late_game(vm, &mut r);

    r.check("no exception", vm.eng.exceptions == errors_before, format!("{} reported in the whole run", vm.eng.exceptions - errors_before));
    r.checks
}

/// Opens every menu that is not hidden; returns how many, and the numbers of those that show nothing.
fn open_every_menu(vm: &mut Vm) -> (usize, Vec<usize>) {
    let roots = crate::dev::menu_roots(vm);
    let (mut shown, mut empty) = (0usize, vec![]);
    for n in 0..roots.len() {
        if crate::unity::with_go(&roots[n], |g| g.port_hidden).unwrap_or(false) {
            continue;
        }
        steps(vm, &[&format!("menu,{n}")]);
        shown += 1;
        if crate::dev::ui(vm).trim().is_empty() {
            empty.push(n);
        }
    }
    (shown, empty)
}

/// Sets the clock the game reads (`DateTime.UtcNow`), in seconds since 1970.
fn clock(seconds: u64) {
    std::env::set_var("NGU_FIXED_NOW", seconds.to_string());
}

/// Equal within 0.1 %: the game's offline formulas and its ticks differ by a few ticks, and a load shifts the tick phase.
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-3 * a.abs().max(b.abs())
}

/// Offline progress. For a simple state (all energy in attack training, no fight, no randomness) one hour of offline
/// progress must equal one hour played tick by tick (the original game gives identical numbers). A save loaded after an
/// absence applies it, whichever way the clock moved (the original uses the absolute difference).
fn offline(vm: &mut Vm, r: &mut Report) {
    let t0 = 1_700_000_000u64;
    let previous = std::env::var("NGU_FIXED_NOW").ok();
    // The clock is moved by hand below: the host-away catch-up is checked at the end, not on every jump.
    vm.eng.resume_off = true;
    clock(t0);
    steps(vm, &["set,Character.idleEnergy,100000", "set,Character.curEnergy,100000", "click,Basic Training", "w,5", "913,141", "w,5", "913,385", "w,60", &format!("set,Character.lastTime,{t0}")]);
    let Ok(start) = base64_save(vm) else {
        r.check("offline progress", false, "no save to start from");
        return;
    };
    let attack0 = number(vm, "Character.attack").unwrap_or(f64::NAN);
    // One hour played tick by tick (plus 3 s, like the offline branch below, so the game applies what it computed).
    // Both branches start from the same loaded save, so what a save does not keep cannot make them differ.
    let _ = load_base64(vm, &start);
    frames(vm, 1);
    frames(vm, 3600 * 30 + 90);
    let played = number(vm, "Character.attack").unwrap_or(f64::NAN);
    // The same hour computed by the game's own offline calculation.
    let _ = load_base64(vm, &start);
    frames(vm, 1);
    let direct = crate::dev::call(vm, "Character.addOfflineProgress", &["3600"]);
    frames(vm, 90);
    let computed = number(vm, "Character.attack").unwrap_or(f64::NAN);
    r.check("offline = one hour played", played > attack0 && near(played, computed), format!("attack {attack0} -> played {played}, offline {computed} ({direct})"));
    // A save loaded one hour later, and one hour earlier, gets the same progress.
    let mut loaded = vec![];
    for (label, at) in [("1 hour later", t0 + 3600), ("1 hour earlier", t0 - 3600)] {
        clock(t0);
        let _ = load_base64(vm, &start);
        frames(vm, 1);
        clock(at);
        let ok = open_save(vm, &start).is_ok();
        frames(vm, 90);
        let attack = number(vm, "Character.attack").unwrap_or(f64::NAN);
        loaded.push((label, ok, attack));
    }
    let both = loaded.iter().all(|(_, ok, a)| *ok && *a > attack0);
    let same = near(loaded[0].2, loaded[1].2) && near(loaded[0].2, computed);
    r.check("offline on load", both && same, loaded.iter().map(|(l, _, a)| format!("{l}: {a}")).collect::<Vec<_>>().join(", "));
    // Time the host was away (a hidden tab, a sleeping computer): the host reports an hour it could not play, and the next
    // step applies the game's own offline progress, so the result is that of the same hour computed above.
    vm.eng.resume_off = false;
    clock(t0);
    let _ = load_base64(vm, &start);
    vm.forget_wall_clock();
    frames(vm, 1);
    let applied_before = vm.eng.resumed;
    vm.lose_time(3600.0);
    frames(vm, 90);
    let away = number(vm, "Character.attack").unwrap_or(f64::NAN);
    let applied = vm.eng.resumed - applied_before;
    r.check("away time = offline progress", applied == 1 && near(away, computed), format!("applied {applied} time(s), attack {away} against {computed}"));
    // Ten seconds or less is not away time (the game ignores that much after opening a save too).
    let applied_before = vm.eng.resumed;
    vm.lose_time(10.0);
    frames(vm, 2);
    r.check("ten seconds are not away time", vm.eng.resumed == applied_before, format!("{} applied", vm.eng.resumed - applied_before));
    // The longest absence the game accepts (a year) must be quick: this is what a player waits for when the host wakes up.
    vm.lose_time(63_072_000.0);
    let started = std::time::Instant::now();
    frames(vm, 1);
    let millis = started.elapsed().as_millis();
    r.check("a year away is applied in under a second", vm.eng.resumed > applied_before && millis < 1000, format!("{millis} ms"));
    // The game's "You were offline" screen is for opening a save; time away is told in a short message.
    let ui = crate::dev::ui(vm);
    let (screen, message) = (ui.contains("On To The Game!"), ui.contains("You were offline"));
    r.check("time away: a message, no offline screen", !screen && message, format!("screen {screen}, message {message}"));
    match previous {
        Some(v) => std::env::set_var("NGU_FIXED_NOW", v),
        None => std::env::remove_var("NGU_FIXED_NOW"),
    }
    vm.forget_wall_clock();
    vm.eng.resume_off = false;
}

/// Visits every element the controller can focus on every menu: activates it, goes back, and checks nothing raises.
fn console(vm: &mut Vm, r: &mut Report, menus: usize) {
    use crate::console_mode::Pad;
    let before = vm.eng.exceptions;
    steps(vm, &["consolemode,on"]);
    if vm.eng.console.is_none() {
        r.check("console mode", false, "console mode did not start");
        return;
    }
    let (mut elements, mut menus_walked) = (0usize, 0usize);
    for _ in 0..menus.max(1) {
        let mut seen = std::collections::BTreeSet::new();
        let mut idle = 0;
        // Move down until no new element comes up for 6 moves in a row.
        for _ in 0..120 {
            let Some(mut c) = vm.eng.console.take() else { break };
            let _ = c.input(vm, Pad::Dir('d'));
            vm.eng.console = Some(c);
            crate::console_mode::sync(vm);
            match crate::focus::focused_label(vm) {
                Some(label) => {
                    if seen.insert(label) {
                        idle = 0;
                        steps(vm, &["pad,a", "pad,b"]);
                    } else {
                        idle += 1;
                    }
                }
                None => idle += 1,
            }
            frames(vm, 2);
            if idle >= 6 {
                break;
            }
        }
        elements += seen.len();
        menus_walked += 1;
        steps(vm, &["pad,next"]);
    }
    r.check(
        "console mode",
        elements >= 20 && vm.eng.exceptions == before,
        format!("{elements} elements focused and activated over {menus_walked} menus, {} exceptions", vm.eng.exceptions - before),
    );
}

fn menu_now(vm: &mut Vm) -> i32 {
    crate::dev::get(vm, "MenuSwapper.menuID").rsplit('=').next().and_then(|v| v.trim().parse().ok()).unwrap_or(-1)
}

fn pad(vm: &mut Vm, input: crate::console_mode::Pad) -> Option<crate::console_mode::Click> {
    let Some(mut console) = vm.eng.console.take() else { return None };
    let click = console.input(vm, input);
    vm.eng.console = Some(console);
    crate::console_mode::sync(vm);
    if let Some(k) = click {
        // the shell delivers a whole click over two steps, and only the half asked for when an item is picked up or dropped
        use crate::console_mode::Phase;
        vm.eng.mouse = (k.x, k.y);
        vm.eng.mouse_button = k.button;
        if k.phase != Phase::Release {
            vm.eng.mouse_down = true;
            vm.eng.mouse_down_edge = true;
            frames(vm, 1);
        }
        if k.phase != Phase::Press {
            vm.eng.mouse_down = false;
            vm.eng.mouse_up_edge = true;
            frames(vm, 1);
            vm.eng.mouse_button = 0;
        }
    }
    for _ in 0..4 {
        crate::console_mode::sync(vm);
        frames(vm, 1);
    }
    click
}

/// What the controller does everywhere (`docs/M5-SPEC.md`): Start and Select, the menu list, the number pad, allocation rows,
/// the cursor memory, the right stick scrolling, and that every control can be reached with the d-pad.
fn controller(vm: &mut Vm, r: &mut Report) {
    use crate::console_mode::Pad;
    let before = vm.eng.exceptions;
    steps(vm, &["consolemode,on", "consolescale,120", "menu,0", "set,Character.idleEnergy,100000", "set,Character.curEnergy,100000"]);
    frames(vm, 6);
    crate::console_mode::fit_screen(vm, 960.0, 544.0);
    crate::desktop_layout::rebuild(vm);
    // Start opens Settings, Select opens Info 'n Stuff
    pad(vm, Pad::Settings);
    let settings = menu_now(vm);
    pad(vm, Pad::InfoStuff);
    let info = menu_now(vm);
    r.check("Start and Select", settings == 11 && info == 26, format!("Start -> menu {settings}, Select -> menu {info}"));
    // the menu list: hold L, move down twice, release: the third menu opens
    steps(vm, &["menu,0"]);
    frames(vm, 6);
    pad(vm, Pad::HoldStart);
    pad(vm, Pad::Dir('d'));
    pad(vm, Pad::Dir('d'));
    pad(vm, Pad::HoldEnd);
    let chosen = menu_now(vm);
    r.check("menu list", chosen != 0, format!("two moves down from Basic Training open menu {chosen}"));
    // the number pad: cross on the number field opens it, 7 then OK writes it
    steps(vm, &["menu,0"]);
    frames(vm, 6);
    crate::desktop_layout::rebuild(vm);
    let all = crate::focus::collect(vm);
    let field = all.iter().find(|f| f.kind == "input" && f.label.trim().chars().all(|c| c.is_ascii_digit()) && !f.label.trim().is_empty()).cloned();
    if field.is_none() {
        eprintln!("[fullgame] no number field among {} controls: {:?}", all.len(), all.iter().map(|f| (f.kind, f.label.clone())).take(12).collect::<Vec<_>>());
    }
    let mut pad_ok = false;
    if let Some(f) = field {
        crate::focus::select_control(vm, &f.go);
        pad(vm, Pad::Activate);
        let opened = crate::numpad::is_open(vm);
        pad(vm, Pad::Activate); // the pad starts on the 5 key
        pad(vm, Pad::Settings); // OK
        pad_ok = opened && !crate::numpad::is_open(vm);
    }
    r.check("number pad", pad_ok, "cross on the Input field opens the pad, a key and Start (OK) close it");
    // allocation rows: "+", "-" and "Cap" are ordinary stops (cross clicks them, right moves from "+" to "-")
    steps(vm, &["menu,0", "sel,+"]);
    frames(vm, 4);
    let energy = |vm: &mut Vm| number(vm, "Character.idleEnergy").unwrap_or(f64::NAN);
    let start = energy(vm);
    pad(vm, Pad::Activate);
    let added = energy(vm);
    pad(vm, Pad::Dir('r'));
    let on_minus = crate::focus::focused_label(vm);
    pad(vm, Pad::Activate);
    let back = energy(vm);
    r.check("allocation row", added < start && (back - start).abs() < 1.0 && on_minus.as_deref().map(str::trim) == Some("-"),
        format!("idle energy {start} -> + {added} -> {on_minus:?} -> {back}"));
    // cursor memory: the selection comes back to the menu it left
    steps(vm, &["menu,0", "sel,+"]);
    frames(vm, 4);
    let mark = crate::focus::focused_label(vm);
    pad(vm, Pad::Next);
    pad(vm, Pad::Prev);
    r.check("cursor memory", crate::focus::focused_label(vm) == mark && mark.is_some(), format!("{mark:?} after a round trip through the next menu"));
    // a page opened by a button: circle goes back, and the selection is on that button again
    steps(vm, &["menu,26", "sel,Achievements", "pad,a"]);
    let inside = menu_now(vm);
    steps(vm, &["pad,b"]);
    let back = (menu_now(vm), crate::focus::focused_label(vm));
    r.check("circle goes back", inside == 30 && back.0 == 26 && back.1.as_deref() == Some("Achievements"), format!("menu {inside}, then {back:?}"));
    // the right stick scrolls the page (no selection needed): the first menu with something that scrolls at 120 %
    // (a list of the game's moves by itself first, the console's own pan covers the rest)
    let panned = |vm: &Vm| vm.eng.desktop_layout.pans.values().sum::<f32>()
        + vm.eng.desktop_layout.regions.iter().filter(|r| !r.native.is_null()).map(|r| crate::desktop_layout::native_offset(vm, &r.native)).sum::<f32>();
    let (mut pans_before, mut pans_after) = (0.0, 0.0);
    for menu in [11, 0, 4, 5, 13, 20, 24, 30, 32, 41, 49, 53, 12, 21, 39] {
        steps(vm, &[&format!("menu,{menu}")]);
        frames(vm, 4);
        crate::console_mode::sync(vm);
        crate::console_mode::fit_screen(vm, 960.0, 544.0);
        crate::desktop_layout::rebuild(vm);
        crate::focus::clear(vm);
        if !vm.eng.desktop_layout.regions.iter().any(|region| region.extra > 0.5) {
            continue;
        }
        pans_before = panned(vm);
        pad(vm, Pad::Scroll(0.0, 60.0));
        pans_after = panned(vm);
        break;
    }
    r.check("right stick scrolls", pans_after > pans_before, format!("pans {pans_before} -> {pans_after}"));
    // a page opens at its top (the game authored this one part-way down), and scrolling stops where a list's texts end
    let list = |vm: &Vm| vm.eng.desktop_layout.regions.iter().find(|region| !region.native.is_null())
        .map(|region| (crate::desktop_layout::native_offset(vm, &region.native), region.native_range));
    let mut ends = vec![];
    for menu in [38, 43] {
        steps(vm, &[&format!("menu,{menu}")]);
        frames(vm, 4);
        crate::console_mode::sync(vm);
        crate::console_mode::fit_screen(vm, 960.0, 544.0);
        crate::desktop_layout::rebuild(vm);
        let top = list(vm);
        pad(vm, Pad::Scroll(0.0, 5000.0));
        crate::desktop_layout::rebuild(vm);
        ends.push((top, list(vm)));
    }
    r.check("lists open at their top and stop at their end",
        ends.iter().all(|(top, end)| top.is_some_and(|t| t.0 < 0.5) && end.is_some_and(|e| e.0 <= e.1 + 0.5)), format!("{ends:?}"));
    // Gold Diggers: numbers written in words must not wrap the line of totals and push the page up
    let mut pages = vec![];
    for number in ["1", "101.899 Quattuordecillion"] {
        // from another page, so that this one is laid out again
        steps(vm, &["menu,12"]);
        crate::desktop_layout::rebuild(vm);
        steps(vm, &["menu,44"]);
        frames(vm, 4);
        for text in vm.eng.gos.clone().iter().filter_map(|go| with_go(go, |g| g.comps.clone())).flatten() {
            with_comp(&text, |c| if let CK::Text(t) = &mut c.k {
                if t.text.contains("GROSS GPS") {
                    t.text = format!("<b>GROSS GPS: {number}</b>\n<b>GPS DRAINED: {number}</b>\n<b>NET GPS: {number}</b>").into();
                }
            });
        }
        crate::console_mode::sync(vm);
        crate::console_mode::fit_screen(vm, 960.0, 544.0);
        crate::desktop_layout::rebuild(vm);
        pages.push(crate::focus::visible_texts(vm).into_iter().filter(|(_, t)| t.contains("GROSS GPS") || t.contains("DIGGER")).map(|(rect, _)| rect).collect::<Vec<_>>());
    }
    r.check("long totals keep the Gold Diggers page as it is", pages[0].len() > 4 && pages[0] == pages[1], format!("{pages:?}"));
    // the time away: the stick brings a long list of gains down to its last line, and back
    for scale in ["100", "110", "120"] {
        steps(vm, &[&format!("consolescale,{scale}"), "call,OfflineProgressSplashScreen.openScreen"]);
        for comp in vm.eng.scrollrects.clone() {
            let text = with_comp(&comp, |c| match &c.k { CK::ScrollRect { content, .. } => Some(content.clone()), _ => None }).flatten()
                .filter(|content| with_go(&go_of(content), |g| g.name == "OfflineProgressText") == Some(true));
            for text in text.and_then(|content| with_go(&go_of(&content), |g| g.comps.clone())).into_iter().flatten() {
                with_comp(&text, |c| if let CK::Text(t) = &mut c.k { t.text = "Gained 1.034E+007 levels in Block!\n".repeat(120).into(); });
            }
        }
        frames(vm, 4);
        crate::console_mode::sync(vm);
        crate::console_mode::fit_screen(vm, 960.0, 544.0);
        crate::desktop_layout::rebuild(vm);
        let gains = |vm: &Vm| vm.eng.desktop_layout.regions.iter().find(|r| r.view[0] > 500.0).map(|r| {
            (crate::desktop_layout::native_offset(vm, &r.native) + vm.eng.desktop_layout.pans.get(&r.key).copied().unwrap_or(0.0), r.native_range + r.extra)
        });
        let top = gains(vm);
        pad(vm, Pad::Scroll(0.0, 9000.0));
        let end = gains(vm);
        pad(vm, Pad::Scroll(0.0, -9000.0));
        let back = gains(vm);
        r.check(&format!("the list of offline gains scrolls to its end ({scale} %)"),
            top.is_some_and(|t| t.0 < 0.5 && t.1 > 1300.0) && end.is_some_and(|e| (e.0 - e.1).abs() < 0.5) && back.is_some_and(|b| b.0 < 0.5), format!("{top:?} -> {end:?} -> {back:?}"));
        steps(vm, &["call,OfflineProgressSplashScreen.closeScreen"]);
    }
    // Adventure: the log's frame is drawn and reaches the bottom of the page, squeezed or not
    for scale in ["100", "120"] {
        steps(vm, &[&format!("consolescale,{scale}"), "menu,3"]);
        frames(vm, 4);
        crate::console_mode::sync(vm);
        crate::console_mode::fit_screen(vm, 960.0, 544.0);
        crate::desktop_layout::rebuild(vm);
        let log = vm.eng.gos.iter().find(|go| with_go(go, |g| g.active && g.name == "Adventure Log") == Some(true)).map(crate::unity::transform_of);
        let end = log.as_ref().and_then(|tr| vm.eng.desktop_layout.rect(tr)).map(|x| x.origin[1] - x.pivot[1] * x.h);
        let page = 600.0 - 60000.0 / scale.parse::<f32>().unwrap();
        r.check(&format!("the Adventure log reaches the bottom of its page ({scale} %)"),
            end.is_some_and(|y| (y - page).abs() < 2.0) && log.is_some_and(|tr| !vm.eng.desktop_layout.frameless(&tr)), format!("{end:?}, page {page}"));
    }
    // the inventory's lists of bonuses scroll beside the bag, down to their last line; the daycare that covers them has none
    for scale in ["100", "120"] {
        steps(vm, &[&format!("consolescale,{scale}")]);
        for (open, long, what) in [
            ("menu,4", true, "a long list of equipment bonuses scrolls to its end"),
            ("call,InventoryController.showMacguffinPanel", true, "a long list of MacGuffin bonuses scrolls to its end"),
            ("call,AllDaycareController.showPanel", false, "the daycare shows no scroll bar of the bonuses it covers"),
        ] {
            steps(vm, &[open]);
            frames(vm, 4);
            for view in vm.eng.scrollrects.clone() {
                let content = with_comp(&view, |c| match &c.k {
                    CK::ScrollRect { content, .. } if with_go(&c.go, |g| g.name == "Scrollrect" || g.name == "Scroll Rect") == Some(true) => Some(content.clone()),
                    _ => None,
                }).flatten();
                for text in content.iter().flat_map(|c| std::iter::once(c.clone()).chain(crate::desktop_layout::children(c))).filter_map(|node| with_go(&go_of(&node), |g| g.comps.clone())).flatten() {
                    with_comp(&text, |c| if let CK::Text(t) = &mut c.k { t.text = "Drop Chance: 1%\n".repeat(22).into(); });
                }
            }
            crate::console_mode::sync(vm);
            crate::console_mode::fit_screen(vm, 960.0, 544.0);
            crate::desktop_layout::rebuild(vm);
            let top = list(vm);
            pad(vm, Pad::Scroll(0.0, 5000.0));
            let end = list(vm);
            pad(vm, Pad::Scroll(0.0, -5000.0));
            r.check(&format!("{what} ({scale} %)"), if long { top.is_some_and(|t| t.0 < 0.5 && t.1 > 50.0) && end.is_some_and(|e| e.0 > 50.0 && (e.0 - e.1).abs() < 0.5) } else { top.is_none() }, format!("{top:?} -> {end:?}"));
        }
        steps(vm, &["call,AllDaycareController.hidePanel"]);
    }
    // a text longer than the page scrolls, and the next tab starts at its top again
    let tab = |vm: &mut Vm, name: &str| {
        steps(vm, &["menu,43", &format!("click,{name}")]);
        frames(vm, 4);
        crate::console_mode::sync(vm);
        crate::console_mode::fit_screen(vm, 960.0, 544.0);
        crate::desktop_layout::rebuild(vm);
        panned(vm)
    };
    let top = tab(vm, "Adventure Stats");
    pad(vm, Pad::Scroll(0.0, 5000.0));
    let end = panned(vm);
    let next = tab(vm, "Wandoos");
    r.check("a long text scrolls and a new tab opens at its top", top < 0.5 && end > 100.0 && next < 0.5, format!("{top} -> {end}, then {next}"));
    // the second drawing of a page that does not move comes from the cache: its scroll bar must still be there
    tab(vm, "Adventure Stats");
    let mut rend = crate::render::Renderer::new(960, 544);
    let drawn = [0; 2].map(|_| { rend.emit(vm, 1.0, 0.0, 0.0); rend.quads.len() });
    r.check("a still page keeps its scroll bar", !vm.eng.desktop_layout.regions.is_empty() && drawn[0] == drawn[1], format!("{drawn:?}"));
    // every control of every menu can be reached with the d-pad from the first one
    let (mut total, mut lost, mut held) = (0, vec![], vec![]);
    for menu in 0..58 {
        crate::autoplay::swap_menu(vm, menu);
        frames(vm, 4);
        crate::console_mode::fit_screen(vm, 960.0, 544.0);
        crate::desktop_layout::rebuild(vm);
        // cross clicks whole on every button and field; it only picks up the inventory's items
        for control in crate::focus::collect(vm) {
            if control.kind != "zone" && crate::focus::draggable(vm, &control.go) {
                held.push(format!("{menu}:{}", control.label));
            }
        }
        let (all, missing) = crate::focus::reachability(vm);
        total += all;
        lost.extend(missing.into_iter().map(|m| format!("{menu}:{m}")));
    }
    r.check("controller reach", lost.is_empty(), format!("{} of {total} controls out of the d-pad's reach {}", lost.len(), lost.join(" ")));
    r.check("cross clicks buttons", held.is_empty(), format!("{} buttons taken for an item to carry {}", held.len(), held.join(" ")));
    r.check("controller steps without exception", vm.eng.exceptions == before, format!("{} reported", vm.eng.exceptions - before));
    steps(vm, &["menu,0"]);
}

/// Every late feature used once from a complete state, through the game's own methods and boxes: the value it must change.
fn late_game(vm: &mut Vm, r: &mut Report) {
    let lines: Vec<&str> = COMPLETE.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("get,")).collect();
    let before = vm.eng.exceptions;
    steps(vm, &["consolemode,off"]);
    steps(vm, &lines);
    steps(vm, &["set,Character.settings.autoKillTitans,false", "set,Character.adventure.autoattacking,true", "menu,3", "w,3"]);
    type Changed = fn(f64, f64) -> bool;
    let up: Changed = |a, b| b > a;
    let uses: [(&str, &str, &[&str], Changed); 16] = [
        ("quest", "Character.beastQuest.quirkPoints", &["call,BeastQuestController.clearQuest", "call,BeastQuestController.startQuest", "set,Character.beastQuest.curDrops,60", "call,BeastQuestController.completeQuest"], up),
        ("dish", "Character.cooking.expBonus", &["set,Character.cooking.cookTimer,100000", "call,CookingController.consumeDish"], up),
        ("hack", "Character.hacks.hacks[0].level", &["call,HacksController.addR3,0,1000000000", "w,300"], up),
        ("beard", "Character.beards.beards[0].beardLevel", &["set,Character.magic.curMagic,9000000000000000000", "call,AllBeardsController.clearActiveBeards", "call,AllBeardsController.activateBeard,0", "w,300"], up),
        ("digger", "Character.diggers.diggers[3].active", &["call,AllGoldDiggerController.activateDigger,3"], |a, b| a != b),
        ("wish", "Character.wishes.wishes[0].progress", &["set,Character.wishes.wishes[0].level,0", "set,Character.wishes.wishes[0].energy,1000000000000", "set,Character.wishes.wishes[0].magic,1000000000000", "set,Character.wishes.wishes[0].res3,1000000000", "w,300"], up),
        ("perk", "Character.adventure.itopod.perkPoints", &["set,Character.adventure.itopod.perkLevel[0],0", "call,ItopodPerkController.tryLevelUp,0"], |a, b| b < a),
        ("quirk", "Character.beastQuest.quirkPoints", &["set,Character.beastQuest.quirkLevel[0],0", "call,BeastQuestPerkController.tryLevelUp,0"], |a, b| b < a),
        ("card", "Character.cards.cards[0].effectAmount", &["set,Character.cards.cards[0].isProtected,false", "call,CardsController.tryConsumeCard,0"], |a, b| a != b),
        ("fruit", "Character.yggdrasil.fruits[2].harvests", &["call,FruitController.consumeFruit,2"], up),
        ("titan", "Character.adventure.titan1Kills", &["call,ZoneSelector.changeZone,6", "set,Character.adventure.boss1Spawn.totalseconds,1000000", "w,900"], |a, b| b == a + 1.0),
        ("tower", "Character.adventure.itopod.pointProgress", &["set,Character.adventure.itopodStart,100", "set,Character.adventure.itopodEnd,200", "call,ZoneSelector.changeZone,1000", "w,300"], |a, b| a != b),
        ("challenge starts", "Character.challenges.inChallenge", &["set,Character.rebirthTime.totalseconds,100000", "call,Rebirth.startBasicChallenge", "w,3", "click,Yeah", "w,5"], |a, b| a == 0.0 && b == 1.0),
        ("challenge completed", "Character.challenges.basicChallenge.curCompletions", &["set,Character.bossID,59", "w,30"], |a, b| b == a + 1.0),
        ("Evil difficulty", "Character.settings.rebirthDifficulty", &["set,Character.rebirthTime.totalseconds,100000", "call,Rebirth.setEvilNextRebirth", "call,Rebirth.rebirthDifficultySwitch", "w,3", "click,Yeah", "w,30"], |a, b| a == 0.0 && b == 1.0),
        ("Sadistic difficulty", "Character.settings.rebirthDifficulty", &["set,Character.rebirthTime.totalseconds,100000", "set,Character.highestHardBoss,301", "set,Character.attackBoost,1E+30", "call,Rebirth.setSadisticNextRebirth", "call,Rebirth.rebirthDifficultySwitch", "w,3", "click,Yeah", "w,30"], |a, b| a == 1.0 && b == 2.0),
    ];
    let mut wrong = vec![];
    let count = uses.len();
    for (name, path, actions, changed) in uses {
        let was = number(vm, path);
        steps(vm, actions);
        let now = number(vm, path);
        if !was.zip(now).is_some_and(|(a, b)| changed(a, b)) {
            wrong.push(format!("{name} {was:?} -> {now:?}"));
        }
    }
    r.check("late game", wrong.is_empty() && vm.eng.exceptions == before, format!("{} of {count} features answer, {} exceptions {}", count - wrong.len(), vm.eng.exceptions - before, wrong.join("; ")));
    let reloaded = base64_save(vm).and_then(|s| load_base64(vm, &s));
    r.check("late save loads back", reloaded.is_ok(), format!("{reloaded:?}"));
}

/// The report as text, and whether every step passed.
pub fn report(checks: &[Check]) -> (String, bool) {
    let mut out = String::new();
    let (mut ok, mut ko, mut skip) = (0, 0, 0);
    for c in checks {
        let tag = match c.status {
            Status::Ok => {
                ok += 1;
                "OK  "
            }
            Status::Ko => {
                ko += 1;
                "KO  "
            }
            Status::Skip => {
                skip += 1;
                "SKIP"
            }
        };
        out += &format!("{tag} {}: {}\n", c.name, c.detail);
    }
    out += &format!("FULL GAME: {ok} OK, {ko} KO, {skip} SKIP\n");
    (out, ko == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(name: &str, status: Status) -> Check {
        Check { name: name.into(), status, detail: "detail".into() }
    }

    #[test]
    fn the_report_counts_every_step_and_fails_on_a_ko() {
        let (text, ok) = report(&[check("a", Status::Ok), check("b", Status::Skip)]);
        assert!(ok && text.ends_with("FULL GAME: 1 OK, 0 KO, 1 SKIP\n"), "{text}");
        let (text, ok) = report(&[check("a", Status::Ok), check("b", Status::Ko)]);
        assert!(!ok && text.contains("KO   b: detail") && text.ends_with("FULL GAME: 1 OK, 1 KO, 0 SKIP\n"), "{text}");
    }

    #[test]
    fn offline_numbers_are_compared_with_a_small_tolerance() {
        assert!(near(125_971_416.03, 125_966_875.03));
        assert!(!near(1_020_781_321.0, 135_894_213_798_093.5));
    }
}
