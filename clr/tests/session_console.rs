//! The console mode and the full gamepad through `Session` (what the browser uses).
//! Needs the game: `NGU_TEST_PREPARED=<prepared folder> cargo test --release -p clr --test session_console -- --ignored`.

use clr::gamepad::{button, State};
use clr::platform_api::Engine;
use clr::session::{Session, SessionConfig};

/// Holds `buttons` for `frames` display frames.
fn hold(session: &mut Session, buttons: u32, frames: usize) {
    for _ in 0..frames {
        session.gamepad(
            State {
                buttons,
                ..Default::default()
            },
            1.0 / 60.0,
        );
        session.advance(1.0 / 60.0);
    }
}

fn run(session: &mut Session, steps: &[&str]) {
    session.run_script(&steps.iter().map(|s| s.to_string()).collect::<Vec<_>>());
}

#[test]
#[ignore = "requires the player's prepared game data (NGU_TEST_PREPARED)"]
fn a_session_hosts_the_console_mode() {
    let data = std::env::var("NGU_TEST_PREPARED")
        .expect("set NGU_TEST_PREPARED to the prepared data folder");
    let work = std::env::temp_dir().join(format!("ngu-console-test-{}", std::process::id()));
    let mut session =
        Session::open(SessionConfig::new(&data, work.join("save"), 1920, 1080)).expect("session");
    run(
        &mut session,
        &[
            "click,Create New Game",
            "click,Slot 1",
            "click,Create New Game",
            "w,30",
            "click,PLAY",
            "w,10",
            "set,Character.settings.tutorialState,-1",
            "call,HoverTooltip.hideTutorialTooltip",
        ],
    );
    session.advance(1.0 / 60.0);
    let plain = session.view();
    assert_eq!(plain, (1.8, 0.0));

    // the settings buttons switch the mode and its scale: the view follows
    clr::console_mode::set_enabled(session.vm(), true);
    clr::console_mode::set_scale(session.vm(), 120);
    session.advance(1.0 / 60.0);
    assert!(
        (session.view().0 - 1.8 * 1.2).abs() < 1e-3,
        "{:?}",
        session.view()
    );
    assert!(session.vm().eng.console.is_some());

    // L held opens the menu list; losing the focus closes it
    hold(&mut session, button::L, 30);
    assert!(session.vm().eng.console.as_ref().unwrap().hold);
    session.reset_input();
    assert!(!session.vm().eng.console.as_ref().unwrap().hold);

    // cross on the first training's "+" allocates energy, and no button stays down
    hold(&mut session, 0, 6);
    let plus = clr::focus::collect(session.vm())
        .into_iter()
        .find(|c| c.label == "+")
        .expect("a + button")
        .rect;
    assert!(clr::focus::select_at(
        session.vm(),
        (plus[0] + plus[2]) / 2.0,
        (plus[1] + plus[3]) / 2.0
    ));
    let before = clr::dev::get(session.vm(), "Character.idleEnergy");
    hold(&mut session, button::CROSS, 2);
    hold(&mut session, 0, 6);
    assert_ne!(clr::dev::get(session.vm(), "Character.idleEnergy"), before);
    assert!(!session.vm().eng.mouse_down);

    clr::console_mode::set_enabled(session.vm(), false);
    session.advance(1.0 / 60.0);
    assert_eq!(session.view(), plain);
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
#[ignore = "requires the player's prepared game data (NGU_TEST_PREPARED)"]
fn the_title_starts_on_the_game_that_can_be_continued() {
    let data = std::env::var("NGU_TEST_PREPARED").expect("set NGU_TEST_PREPARED to the prepared data folder");
    let save = std::env::temp_dir().join(format!("ngu-title-test-{}", std::process::id())).join("save");
    let open = || Session::open(SessionConfig::new(&data, save.clone(), 960, 544)).expect("session");
    let selected = |session: &mut Session| {
        clr::console_mode::set_enabled(session.vm(), true);
        for _ in 0..3 {
            session.advance(1.0 / 60.0);
        }
        let (x, y) = clr::focus::pointer(session.vm()).expect("a selection");
        let y = session.vm().eng.screen.1 as f32 - y;
        let label = clr::focus::collect(session.vm()).into_iter()
            .find(|c| { let [x0, y0, x1, y1] = c.rect; x0 <= x && x <= x1 && y0 <= y && y <= y1 }).expect("a button").label;
        label.replace("<b>", "").replace("</b>", "").trim().to_string()
    };
    let mut session = open();
    assert_eq!(selected(&mut session), "Create New Game");
    run(&mut session, &["click,Create New Game", "click,Slot 1", "click,Create New Game", "w,30", "click,PLAY", "w,10"]);
    drop(session);
    assert!(save.join("slots/slot-1.txt").is_file());
    let _ = std::fs::remove_file(save.join("NGUSaveSteam.txt"));
    assert_eq!(selected(&mut open()), "Load Game");
    let _ = std::fs::remove_dir_all(save.parent().unwrap());
}
