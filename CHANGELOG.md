# Changelog

## [Unreleased]

## [0.12.42] - 2026-12-27

- The Augments page costs a very late game about 13 % less: its bars reuse the speeds already worked out in the same update.
- In the browser and on the console, AutoAdvance of Basic Training now works during time away: the next skills open and train as they would with the game left open (ADR 0022).

## [0.12.41] - 2026-12-24

- On the console, time away now pays the augments what the running game pays, as in the browser (ADR 0017): no free level, and an augment no longer stands still when the gold is short.

## [0.12.40] - 2026-12-24

- On the console, after an absence, the list of offline gains scrolls down to its last line with the right stick. The Adventure log keeps its frame and its light background at the 110 and 120 % scales, and Boss Fight, Bestiary and Gold Diggers their lines. The credits of the title screen stay off the frame.

## [0.12.39] - 2026-12-24

- On the console, at the 100 % scale, the log of Adventure fills its frame down to the bottom of the page, a long list of MacGuffin bonuses scrolls, the equipment bonuses end on a whole line, and the Item Daycare no longer shows the scroll bar of the list behind it, and the thin lines around bars and boxes are always drawn whole.

## [0.12.38] - 2026-12-24

- On the console, with numbers written in words (Suffix style), the totals of Gold Diggers stay on one line instead of pushing the page up, and the HP of the player column stay on one line, off the ends of their bar.

## [0.12.37] - 2026-12-24

- On the console, a long list of MacGuffin bonuses scrolls with the right stick, and the daycare no longer shows the scroll bar of the equipment bonuses behind it.

## [0.12.36] - 2026-12-24

- On the console, a long boss name in Misc. Stats stays on one line, so each value stays next to its label.
- On the console, a long list of Equipment Bonuses scrolls with the right stick (its last lines could not be read).

## [0.12.35] - 2026-12-24

- On the console, the side buttons of Info 'n Stuff and the seven small buttons of Beards no longer sit against the frame line.
- In console mode, the scroll bar of a page that does not move (Learn, Challenges, Stat Breakdowns, Welcome Back) no longer disappears.

## [0.12.34] - 2026-12-24

- On the console, the texts of Learn show their first line whole and stay off the title and the scroll bar, and a label of Settings no longer touches its column's edge.
- On the console, a long text of Learn (Inventory) no longer starts under several empty lines, and a page with nothing to read yet (Learn, Challenges) shows no scroll bar.
- In Adventure, the crown of a boss no longer covers the start of its name.

## [0.12.33] - 2026-12-23

- On the console, the rows of the Steam achievements are evenly spaced.
- On the console, a text longer than the page scrolls to its end (Stat Breakdowns, Adventure Stats), and each tab of a page opens at its top.

## [0.12.32] - 2026-12-23

- On the console, titles and texts no longer touch the frame lines: Welcome Back, Inventory, Gold Diggers, Beards, Cooking, Daily Spin, Bottomless Pit, Settings and the stats column have room around them.
- A long text in a small window costs less: only its visible letters are drawn (Welcome Back after a long absence).
- On the console, the Bottomless Pit no longer holds the game for a quarter of a second when it opens.

## [0.12.31] - 2026-12-23

- With hacks, augments, blood magic, wishes and NGU all at work, a late game is up to 40 % lighter.
- A game opened after a long absence with hacks running opens up to three times faster.
- Basic training asks less of the processor on every other page: a late game is 6 to 8 % lighter.

## [0.12.30] - 2026-12-23

- A late game is lighter on every page, by a fifth at rest and up to half with every NGU running. On the Vita, their page could fall to half of real time.
- Save Game and Load Game open faster when several slots are used: a save is decoded again only when its file changed.

## [0.12.29] - 2026-12-23

- On the Vita, the pictures of the achievements are read before their page is opened: it stopped the game for a third of a second.

- Console mode: the title starts on Load Game when a slot is used and there is no autosave (it started on Create New Game).

## [0.12.28] - 2026-12-23

- A late save runs up to a third lighter: the power, toughness and regeneration of a fight are counted once for all the Titans, and the attack and defense of the equipment and the effects of the wishes, perks and quirks are computed directly. On the Vita, a save in Sadistic fell about 10 % behind real time while pages were opened one after the other; it now keeps up.

## [0.12.27] - 2026-12-23

- Console mode: the d-pad and the left stick go where they point. A direction only leads to what lies that way (one move in seven went to a control beside it), never slips from the page to the player column when going up or down, stays put at the end of a row instead of jumping far up or down, and the opposite direction returns to the control just left.
- Left stick: it follows the axis it is pushed along. A push to the right slightly off (more than half up or down) went up or down, and a thumb resting near the threshold or the diagonal gave several moves for one.
- On the Vita, a button that went down or up in the very frame that ended a press was ignored. It is now read on the next frame.
- Console mode: circle goes back from a page opened by a button, Start or Select (Item List, Achievements, Challenges, Settings...), and the selection returns to the button that led there. It only let go of the selection.
- Console mode: Rebirth, Spend EXP and Info 'n Stuff take the selection when they are opened from the player column, and Item List, Achievements and the Bestiary open on their first box.
- Console mode: the selection is never lost. It could be put back on a question answered since (the Bottomless Pit), vanish when pushed past the edge right after an option was chosen (Settings), and a direction after circle started the page again instead of going on from the same place.
- The perks and quirks pages ordered by cost open as fast as the others: the game reads its sorted list entry by entry, and each read copied the whole list.
- On the Vita, a page no longer waits for its large pictures (0.4 s for the Bestiary, 0.25 s for the Money Pit): it opens at once and they appear as soon as they are read.
- Console mode: an item in hand can be taken to another page of the inventory or of the cards. Turning the page right after picking it up moved the first item of the bag instead, circle did not put the item back, and on a page with fewer places the selection stayed on one that does not exist. Changing menus with an item in hand puts it back first.
- Console mode: touching the screen (or a mouse click) with an item in hand puts the item back first. The game still held it, and the next press of cross did nothing.
- Every page runs lighter on the Vita: texts that did not change are no longer measured again at every step (about 5 ms each), and the Sellout Shop, whose texts the game rewrites all the time, is no longer laid out again at every step (about 50 ms each).
- Console mode: a page that opens is laid out once instead of twice (0.1 s less on the Vita's inventory).
- Pages open faster (half the work): the texts of the bag's items, which only its own page shows, are no longer written again at every page change, the bonuses of the equipment are counted three times instead of eleven, and the inventory writes its statistics once instead of ten times. The automatic boost and merge gain as much.
- Fix: with a real controller, part of the console mode's navigation rules did not apply: about 350 of 8,000 moves led elsewhere (from the page to the player column, onto a scrollbar or an invisible control). `moves` now checks the path a controller takes.
- Console mode: every page opens on the control one comes for (the first "+", Rebirth, the first challenge, the first perk, wish or card...) instead of the first one at the top: the amounts bar, "Quit Challenge" or an invisible area.
- Console mode: a window that opens takes the selection ("Are you sure?" on "Nah", Welcome Back on its button) and gives it back when it closes; circle answers "Nah". Cross did nothing there before a direction was pressed.
- Console mode: from the first screen to the first page of a game with cross alone. The save screens open on a slot (nothing was selected there), a chosen slot leads to the button that creates, saves or loads, the story of a new game opens on PLAY, and circle closes the save screens.
- Console mode: R + left or right turns the pages everywhere (fruits, diggers, item list, bestiary, achievements, perks, quirks, hacks, wishes), as it did in the inventory and the cards.
- Console mode: the selection always shows. Wishes, the Bottomless Pit, the loot log and the boss badge gave no sign of it, and in the grids with coloured frames (perks, item list, achievements...) its gold line was lost among them: it is now a white line edged in black.
- Console mode: the panels of the cards (tags, bonuses) and the loadouts take the selection when they open and give it back when they close; circle closes them. A page reached through a button (Item List, Stats Breakdown, Bestiary, perks...) starts on its main control, not on whatever lies where the button was.
- First screen: the autosave card no longer touches the credits on a narrow screen.
- Console mode: the game is saved three seconds after the player's last press (at most every ten seconds), so a console put to sleep or a game closed right after a few actions loses none of them. The first autosave came almost a minute after the start, then every 30 seconds.
- Fix: on the Vita, a power cut at the very moment the autosave was replaced could leave no autosave at all. The replaced file is kept aside and comes back on the next start.
- A data archive (`ngu.pak`) whose open file was closed by a console's sleep is opened again.
- After an absence of five minutes or more (a console asleep, a computer suspended), a short message says how long it lasted, or that the running challenge gives no offline progress.
- Console mode: the Rebirth page shows its whole list in the Evil and Sadistic difficulties too, without scrolling, and a number too wide for its box is written a little smaller instead of being cut before its last digit.
- Fix: numbers are written like the original in every case: at most 15 digits (7 for the short ones), halves rounded up (0.125 reads 0.13, not 0.12), nothing instead of a stray 0 where the game wants nothing. An infinite value in scientific notation no longer stops the game.
- Fix: on the Vita, a line written to `log.txt` during play no longer holds the game when the memory card is slow (up to 6.6 s seen).
- Fix: in console mode at the 100 % text size, the last column of the bag lay over the others and two items hung under the grid.
- Published files carry a signed proof of where they were built (`gh attestation verify <file> --repo vallfrr/nguidle-rust`).

## [0.12.26] - 2026-12-23

- Fix: every 15 or 30 minutes, the automatic boost and merge froze the game on the Vita for 1.3 to 4.4 seconds. They no longer refresh an unchanged inventory after every slot. The save is the same to the byte.
- Fix: in console mode, before magic is unlocked, the titles of Augments, Advanced Training and the Time Machine no longer touch the line above them.
- Fix: in console mode, the current challenge shows its objective (its last line was cut) and is written larger.
- Fix: in console mode, the texts of Challenges and Learn no longer run under their scrollbar.
- The preparation tool says that the chosen folder does not exist instead of showing a system error.
- Fix: in console mode, the number pad also opens on amounts of a thousand and more ("50,000", "4.600 Million", "4.600E+006"); they opened the console's own keyboard. It shows them with separators.
- Fix: in console mode, the Loadouts page was drawn over the bag instead of hiding it.
- A cut or damaged data archive is refused instead of asking for the memory it claims to need, and a long text given to the console's keyboard is no longer cut in the middle of a letter.

## [0.12.25] - 2026-12-23

- Fix: a card could not be cast before the game was saved and loaded again ("You need more mayo"): an array of numbers made by the game started with nulls instead of zeros.
- Tests: the full-game script also plays the late game from a complete state (quest, dish, hack, beard, digger, wish, perk, quirk, card, fruit, titan, tower, a whole challenge, Evil and Sadistic difficulty), then loads its save back.
- Fix: in console mode, the first line of an active digger no longer runs under its upgrade button, and the text of Fight Boss starts under the player's HP bar instead of against the frame's bolt.
- Preparing a save takes 58 % fewer instructions (43.7 to 18.3 million on a full save): arrays of bytes are kept as bytes, and field names are no longer copied for every object. The written save is the same to the byte. On the Vita this was the regular stall of every autosave.
- Fix: in console mode, cross clicks the buttons of the lists that scroll (Basic Training, Augments, Spend EXP) at once. It took them for items to pick up: the button stayed down and every other press only released it.
- Console mode and the full gamepad (menu list on L, shortcuts on R, information, number pad, scale) through `Session`, which the browser uses (`Session::gamepad`, `Session::view`).
- Console mode: Adventure's skills name their button (`Parry [R + square]`) instead of a key, and the texts the game rewrites at every step keep the button (the key could stay or blink).
- Console mode: the selection no longer stops on scrollbars (the right stick scrolls) and on three zones that nothing can press. Every control of the 58 menus is reached with the d-pad and answers cross (new developer command `press`).
- Fix: with a gamepad in the PC window, an item picked up with cross can be put down on another one, and the shortcuts on R keep their Shift or Ctrl.
- `serde_json` 1.0.157: fixes three published vulnerabilities (RUSTSEC-2026-0649, 0650 and 0659).
- The Linux release is packed by a fixed, verified version of `appimagetool`, and the repository check refuses a player's save or profile database, whatever its name.
- Developer mode: `set` fills whole lists (`list[*]`, `list[3]`) and takes values from the game (`@Type.field`); `dev/complete.steps` unlocks and fills every screen.
- Performance: the wide and console layouts are computed again only when something they read has changed, instead of on every frame. Same rectangles: the full-game script computes every skipped layout anyway and compares (`NGU_LAYOUT_CHECK=1`).
- Fix: the autosave and the settings are written to a temporary file, then put in place, so a crash or a power cut while writing keeps the previous ones.
- Fix: a save that cannot be written (full or missing storage) is announced in the game's message box and log; it was silent.
- Performance: the game's code runs about 22 % fewer processor instructions per step (field loads, arithmetic, native calls and method lookups no longer copy or release values that need neither). Saves stay identical to the byte.
- Console mode: every tab of 4G's Sellout Shop has the page buttons either side of the title and the same title height (only the first tab had them).
- Fix: the shop's sale stamp stays on the item it is for in the wide and console layouts, and shakes without laying the page out again.
- Console mode: a page opens at its top, its first row clear of the frame line, and a list stops scrolling where its content ends (Spend EXP, Stat Breakdowns).
- Console mode: the page buttons it adds (Item List, Perks, Quirks, Wishes) take the game's theme instead of staying white.
- Console mode: the last row of a full page no longer touches the frame line; its rows are pressed together by a few hundredths instead (NGU, Rebirth, Gold Diggers, Questing, Quirks, shop).
- Console mode: Settings no longer scrolls, the Daily Spin table has even rows, and the whole card deck is shown with its texts complete.
- Console mode: the panels beside the player column keep their frame and background (Basic Training, Settings, Hacks, Spend EXP), the last cells of a list show their bottom line, and the first Settings column has no gap.
- Console mode: Cooking's ingredients are centred, and the dish box stays clear of the frame line.
- Console mode: the seven tabs of Spend EXP are on one row (the third resource's tab overlapped the others), which shows more of each page.
- Console mode: the adventure log always shows its last four lines, whole, and the fighters' boxes keep their height between fights; the log stopped at any position and moved with each enemy.
- Console mode: the texts that name the keyboard or the mouse (inventory shortcuts, custom buttons, item hints, tutorials) name the controller's buttons, and a challenge's description opens at its title.
- Console mode: the shop's points and the gold diggers' last lines no longer touch the frame line under them.
- The game opens faster, most of all on the Vita: the scene is read without copying its text, and newly prepared data leaves out over a third of it that the engine never reads. Data prepared before still works.
- Console mode: the card deck's third page button no longer covers the second.
- The first picture of the game comes sooner: images outside the window are no longer read from the archive (first frame on the Vita: 2.9 s to 0.4 s); on a console, the small ones are read ahead in the background.
- Performance: the equipment bonuses are read in place; opening a page takes about 11 % fewer processor instructions.

## [0.12.24] - 2026-12-17

- Fix: the Yggdrasil fruit bars no longer slide from one fruit to another when Page 1, 2 or 3 is clicked; anything a click changes is shown at once (ADR 0021).
- Enlarged sprites stay sharp instead of blurring (sharp bilinear sampling in the software, PC and browser renderers); at the original size nothing changes (ADR 0021).
- Developer mode: `get`, `set` and `call` paths accept list elements (`fruits[0]`).

## [0.12.23] - 2026-12-11

- Fix: the game's Save Game button pays its 200 AP once every 23 hours, as in the original, before the save slots open (ADR 0019). The full-game script checks it.
- Fix: Info 'n Stuff shows the Steam "Ooh, Free Stuff!" button again (7 free spins and two portraits, once): it needs no network (ADR 0019). Prepared data must be prepared again to show it.
- Fix: texts are placed like Unity's (ADR 0020): a text ending with a new line sits half a line higher (Sellout Shop), only the lines kept by Truncate are aligned ("Toggle" on the Cards panel), line heights are whole pixels (Stat Breakdowns no longer drifts) and a space ending a line in the text keeps its place in right alignment.
- Fix: `tools/fullgame-wasm.sh` runs again on Node 20 and later (WASI `version` option).
- `OfflineProbe.cs` can capture each opened menu (`NGU_OFFLINE_PROBE_SHOTS`), to compare the display with the original.

## [0.12.22] - 2026-12-10

- Fix: a constrained call on an enum boxes the value first, so the game shows names where it prints an enum ("Respawn", not "23"; card bonuses, wish difficulty, enemy type) (ADR 0018).

## [0.12.21] - 2026-12-10

- A host can make the game's augment catch-up charge what the running game charges (`Session::set_live_augment_costs`, ADR 0017); the browser host does.

## [0.12.4] - 2026-11-27

- Time the host was away (a hidden browser tab, a computer that slept, a suspended console) is applied as the game's own offline progress when the game runs again, in a few milliseconds (ADR 0016); the game's "You were offline" screen is not shown for it, only after opening a save. `Vm::host_frame` is called by the hosts; scripts have `skip,<seconds>` and console scenarios `<tick> away <seconds>`. Saves written by the port are now stamped with the current time like the game's own saves (a page reloaded after a session no longer counted that session twice).

## [0.12.2] - 2026-11-27

- Fix: `GetComponentInChildren` goes on into the children of an inactive object, like the original, so that the energy purchases and beast quest menus open on an early save without an exception (ADR 0015). `OfflineProbe.cs` can open menus (`NGU_OFFLINE_PROBE_MENUS`).
- Remove the import of old internal-format Vita saves (`legacy-save` feature, `clr convert-legacy-save`): nobody used that format. Migration: none.
- Fix: a float `+ - * /` directly followed by an integer conversion is computed in double precision, like the original runtime. `(int)((float)22560 * 0.9f)` is 20,303 in the original and was 20,304 here, which shifted the beast-quest timer by one second per threshold passed (ADR 0014). Found by comparing offline progress with the original.
- Add `tools/guard-frames.sh` (what each interpreter shortcut is worth per frame on the console scenarios) and the evidence table of `docs/GUARDS.md`.
- `NGU_GUARD_OFF=3,12` disables only those interpreter shortcuts; `NGU_GUARD_TABLE=1 tools/longrun.sh` plays once per shortcut with only it disabled and prints what each is worth (extra interpreted instructions, time) and whether the final save changes.
- `NGU_GUARD_STATS=1 clr <dll> play ...` prints how many times each interpreter shortcut answered; `tools/longrun.sh` shows it for its guarded run.
- Add the offline probe and `compare_saves.py` to compare the original and the port field by field after opening a save (see `tools/oracle/README.md`); the offline progress and the shortcut-free long run match, see `docs/FIDELITY.md`.
- Add the full-game script: `just full-game [hours]` (`clr <dll> fullgame <prepared> [report] [hours]`) plays every menu, a long progression, saves, offline progress and every console-mode element on the real game and prints OK / KO / SKIP per step. `Engine::exceptions` counts the game exceptions reported. `tools/fullgame-wasm.sh` plays it as WebAssembly (the web build), `tools/longrun.sh` runs the long game with and without the interpreter shortcuts and compares the final saves, and the developer steps `open` and `clock` open a save like the game and set its clock.
- Add an "Open saves folder" button, top right of the save and load screens of the PC app. It shows the saves folder in the system file manager. A host opts in with `vm.eng.open_folder` (the web and Vita hosts do not, so they do not show it).

## [0.12.0] - 2026-11-27

- Remove the Python preparation tools (`tools/nguprep.py`, `tools/pack.py`, `tools/verify_game_data.py`, their tests and `tools/requirements-prep.txt`). `ngu-prepare` (crate `ngu-prep`) does their jobs: `verify GAME_FOLDER`, `export GAME_FOLDER OUTPUT` (prepared folder), `vita` and `web`, next to `pc`. `just prepare-data` and `just verify-data` call it; `just pack-data` becomes `just vita-data`. Migration: pass the NGU IDLE folder (with `UnityPlayer.dll`, needed to decode the sounds), not only `NGUIdle_Data`; the optional icon script now needs only `tools/requirements-icons.txt` (Pillow).

## [0.10.0] - 2026-11-26

- Rename the `legacy-vita-save` feature to `legacy-save` and the `convert-vita-save` command to `convert-legacy-save`: the engine carries no platform name. Migration: use the new names.

## [0.9.0] - 2026-11-26

- Add `Session::run_script` and `Session::inspect` (menus, visible texts, reachable controls) so a port's own tests no longer need `Session::vm()`.

## [0.8.0] - 2026-11-26

- Remove the compile-time `target_os = "vita"` code from the engine. A host chooses its tuning at run time with `host_platform::set_host_tuning` or the C function `ngu_set_host_tuning` (background autosave, single-writer storage, startup fonts worker, layout timing). `ngu_layout_us` is always available. Migration: a Vita-like host calls `ngu_set_host_tuning(15)` before `ngu_init`; the environment variables `NGU_VITA_SAVE_DIR`, `NGU_VITA_PROFILE` and `NGU_TEST_VITA_ASSETS` become `NGU_SAVE_DIR`, `NGU_PROFILE` and `NGU_TEST_PREPARED_ASSETS`.

## [0.7.0] - 2026-11-25

- Make the host-leased save mode generic: `browser_*` and `import_browser_save` become `hosted_*` and `import_hosted_save`, and `Session` now exposes them, with `text_field` and `take_resolution_request_after`, so a port no longer needs `Session::vm()`. Migration: rename the calls.

## [0.6.0] - 2026-11-25

- Run the original assembly through the interpreter on all builds. Remove the translator and use local replay references to check saves, game state and number formatting.
- Add the PC window budgets (`budgets.json`) and `tools/pc_budget.py` / `just pc-perf` to check them (manual: needs a display and game data).

## [0.5.0]

- Add the documented platform interface (`platform-api::Engine`, `Action`, `Pointer`, `MouseButton`, `FixedStep`), including keys, the mouse wheel, secondary buttons and `reset_input` and `clr::session::Session`, a safe implementation that hosts the whole game.
- Document the C ABI function by function with its threading, units and memory contract; both the C ABI and the interface enforce `missing_docs`.
- Add `ngu-headless`, a reference port that runs in CI against a synthetic engine (`platform-api::testing::ScriptedEngine`) and locally against the real game.
- Add the port template (`templates/port`), `just new-port` and `just doc`; the template is built, linted and tested by `just check`.
- Replace the porting notes with a step-by-step guide and publish the public surface and migration notes in `docs/ENGINE-API.md`.
- Add a manual workflow (`pages.yml`) that publishes the reference documentation to GitHub Pages.
- The desktop host now steps time with `FixedStep`; the web port runs on `Session` (the Vita stays on the C ABI for its time slicing).
- Migration: none required; hosts built on `0.4.0` keep working.

## [0.3.0]

- Match Unity 2019's floating-point random range interpolation for the tested reference vectors.
- Match the tested seeded Mono `System.Random` sequences and bounded ranges.
- Preserve Cooking UI updates while other menus are selected.
- Add local and GitHub check recipes for the workspace and synthetic save fixtures.

## [0.2.0]

- Bound decoded save records and verify compressed null runs before expanding them.
- Keep Vita time slicing off by default and read experimental timing settings once.
- Remove the unused C exports `ngu_texture_count` and `ngu_dev_size`.

## [0.1.0]

- Establish the first versioned engine source for the desktop, web and Vita checkouts.
- Move the browser adapter and Vita tooling into their respective repositories.
- Keep the existing C host, save and prepared-data contracts for downstream builds.
