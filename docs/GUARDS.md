# Interpreter shortcuts

The interpreter identifies the following game methods in `clr/src/program.rs` and applies shortcuts in `clr/src/vm.rs`. Set `NGU_NO_GUARD=1` before starting the interpreter to run their original instructions. The guards are an implementation detail of the interpreter and require behavioral comparisons against the original game.

| ID | Method selection | Purpose and existing coverage |
| --- | --- | --- |
| 1 | CookingController.updateDishUI | Removed after guarded and unguarded replays showed that off-screen UI text diverged. |
| 2 | WishesController.progressPerTick | Return zero in the documented zero-allocation context. Covered by `wish_tick_preserves_levelups_and_idle_wishes`. |
| 3 | WishesController.updateAllWishes | Skip the loop when all wishes are idle, and advance only those at work when none of them ends during the update; the game does the rest itself. Tests: the same wish test and `everything_at_work_leaves_the_same_save`. |
| 4 | AdventureController.manageFight | Scope repeated Titan calculations. Covered by `titan_checks_preserve_state_with_autokill_on_and_off`. |
| 5 | Character.totalAdvAttack | Reuse Titan eligibility calculation within the scoped fight. Covered by the Titan test. |
| 6 | Character.totalAdvDefense | Reuse Titan eligibility calculation within the scoped fight. Covered by the Titan test. |
| 7 | AdventureController.autokillTitan*Achieved | Skip eligibility checks where auto-kill is disabled within the scoped fight. Covered by the Titan test. |
| 8 | CookingController.getOptimalScore | Reuse the score for the same recipe. Covered by `cooking_uses_the_exact_score_after_recipe_changes`. |
| 9 | Character.totalAdvHP | Reuse health calculation within the scoped fight. Covered by the Titan test. |
| 10 | AllAchievementsController.checkAchievements | Scope repeated achievement calculations. Covered by `achievement_scan_preserves_thresholds_and_bonus_points`. |
| 11 | AllAchievementsController.achievementCondition | Scope achievement condition caching. Covered by the achievement scan test. |
| 12 | Character.totalEnergyPower | Cache repeated achievement-condition calculations. Covered by the achievement scan test. |
| 13 | Character.totalMagicPower | Cache repeated achievement-condition calculations. Covered by the achievement scan test. |
| 14 | Character.totalCapEnergy | Cache repeated achievement-condition calculations. Covered by the achievement scan test. |
| 15 | Character.totalCapMagic | Cache repeated achievement-condition calculations. Covered by the achievement scan test. |
| 16 | Character.totalEnergyBar | Cache repeated achievement-condition calculations. Covered by the achievement scan test. |
| 17 | Character.totalMagicBar | Cache repeated achievement-condition calculations. Covered by the achievement scan test. |
| 18 | Character.effectiveBossID | Native fast path with fallback. Covered by `boss_thresholds_and_loadout_shortcuts_match_the_interpreter`. |
| 19 | LoadoutController.Update | Skip shortcut processing when the relevant keys are absent. Covered by the boss and loadout test. |
| 20 | InventoryController.equipSpecBonus | Native fast path with fallback. Covered for the saved weapon and all 52 bonus types, enabled and disabled inventory, by `inventory_bonus_shortcuts_match_interpreter_for_all_types`. |
| 21 | InventoryController.specBonus | Native fast path with fallback. Covered for equipped items and all 52 bonus types, enabled and disabled inventory, by the same test. |
| 22 | Character.augmentOfflineProgress | Browser and console hosts (`live_augment_costs`): the catch-up at the running game's prices, a deliberate change (ADR 0017), not a shortcut. Unit tests in `clr/src/vm/offline_augments.rs`; compared with an hour of play in ADR 0017. |
| 23 | InventoryController.updateInventory | Called by an automatic boost or merge: skip the refresh once two in a row did the same work and no item moved. The final refresh always runs. Covered by `automatic_boost_and_merge_leave_the_same_save`, on four saves, with items to move and without. |
| 24 | InventoryController.autoBoost, autoMerge | Start of the scope for 23. Covered by the same test. |
| 25 | InventoryController.swap*, infinityCubeAll | An item may have moved: 23 refreshes again. Covered by the same test. |
| 26 | InventoryController.itemTooltipText | Asked by a slot of the Inventory page while another page is open: the text, read only by the pointer on that page and written again when it opens, is not built. Marking an item of level 100 as maxed is kept. Covered by `pages_open_without_the_unseen_item_texts`, on four saves. |
| 27 | AllItemListController.updateEquipmentBonus | Count the items found and maxed natively. The totals are shown by the original code. Covered by the same test. |
| 28 | InventoryController.updateBonuses | Called by a part of updateInventory: the refresh counts the bonuses of the equipment again after each piece it draws. The first count (after the accessories) and the last one are kept, the ones between are skipped. Covered by the same test and by `automatic_boost_and_merge_leave_the_same_save`, on four saves. |
| 29 | EquipmentDisplay.updateDisplay | Called by a part of updateInventory while the Inventory page is open: the list of statistics is written again after each piece drawn. The one written at the end is kept. Covered by the same tests, which compare the list shown. |
| 30 | Character.totalAdvHPRegen | Reuse Titan eligibility calculation within the scoped fight, like 5 and 6. Covered by the Titan test. |
| 31 | InventoryController.attackBonus, defenseBonus | Native fast path with fallback: the sum of 21 over the attack or the defense of the items. Covered with 20 and 21 by `inventory_bonus_shortcuts_match_interpreter_for_all_types`. |
| 32 | WishesController.wishEffect, ItopodPerkController.perkEffect, BeastQuestPerkController.quirkEffect | Native fast path with fallback. Covered for every wish, perk and quirk in the three difficulties by `level_effects_match_the_interpreter_for_every_wish_perk_and_quirk`. |
| 33 | NGUController and NGUMagicController updateNGU, updateText; AllNGUController.autoAdvanceEnergy, autoAdvanceMagic | Markers for 34 and 35 (`NGU_GUARD_OFF` with one of the markers 33, 36, 37, 39 or 40 also turns the sharing off): they forget the speed (the game writes the text each time a level changes) or the bonuses. |
| 34 | NGUController.progressPerTick, NGUMagicController.progressPerTick | Called by updateNGU or the updateBar it calls: the speed already computed in this update, until a level changes. A bar without flicker asks for it up to five times. Covered for every NGU, in the three tracks, by `ngu_and_resource_bars_match_the_interpreter`. |
| 35 | Character.totalNGUSpeedBonus, totalCapRes3, totalRes3Bar (and the energy and magic totals, marked 12 to 17); energyNGUBonus, magicNGUBonus and the NGU bonuses of perks, diggers, hacks, wishes and quirks | Called by 34 in the same place, or by 37, 39 and 40: the value read before, as long as nothing but 33, 36 and 37 ran since. None of them depends on what these updates change, except the bonus of one kind of NGU on the levels of the other: 33 forgets it. Also totalRes3Power, totalHackSpeedBonus and the two totalAugSpeedBonus, for 39 and 40. Same test. |
| 36 | AdvancedTrainingController.updateAdvancedTraining, ArbitraryController.updateMenu | Markers for 35: they run between two NGU and change none of these bonuses (a training bar and its level; the text of the shop). |
| 37 | Energy.updateBar, addEnergy, updateEnergyText; MagicDisplay.updateMagicBar, updateMagicText; Resource3Display.updateRes3Bar, updateRes3Text | Markers for 35: these updates ask for the same totals up to seven times, and only hand out energy, magic and resource 3. Same test. |
| 38 | OffenseTraining.levelUp, DefenseTraining.levelUp | Away from the Basic Training page, one level and one more for each of a perk, a quirk and a wish, natively: every skill at its cap does it fifty times a second. The level that unlocks the next skill, and the last ones a number can hold, are left to the game. Test: `training_levels_match_the_interpreter`. |
| 39 | HacksController.updateAllHacks, progressPerTick; Character.hacksOfflineProgress | Markers for 35: the fifteen hacks ask for the same resource 3 power and hack speed, at each update and for each level gained away. They are forgotten when either starts, and each time hack 13, the only one that raises the speed of all, is asked for or was the last one. Tests: `everything_at_work_leaves_the_same_save`, `hacks_gain_the_same_levels_away`. |
| 40 | AugmentController.updateAug, updateSliders, advanceAug, advanceUpgrade, getAugProgressPerTick, getUpgradeProgressPerTick; BloodMagicController.updateBloodMagic, progressPerTick | Markers for 35, kept only from one of these updates to the next: they change gold, blood and their own levels, which none of the shared values read. Same test. |
| 41 | Character.trainingOfflineProgress | Browser and console hosts (`live_augment_costs`): AutoAdvance during time away, a deliberate change (ADR 0022), not a shortcut. Unit tests in `clr/src/vm/offline_training.rs`, which compare with the time played update by update; compared with 30 and 73 minutes of play on a save. |

The named tests use prepared game data and a suitable save. They compare specific scenarios and do not prove that all possible inputs behave identically. Guard 1 was removed because the skipped updates changed the stored UI state. The remaining guards need broader evidence.

Unity RNG vectors captured from the original Unity 2019.4.22f1 runtime are checked in `clr/tests/fixtures/unity2019_rng.csv`. See [the probe](../tools/oracle/README.md) for the collection method and coverage.

## Evidence, 27 November 2026 (D4)

Every row below comes from local runs on the real game (PC, native). `tools/longrun.sh` plays the same long game with every shortcut, with none, and (with `NGU_GUARD_TABLE=1`) once per shortcut with only that one disabled. The **long run** columns use the maintainer's early PC save with 2 rounds of 150 pseudo-random clicks and 20 game minutes each; the **console** columns use `tools/guard-frames.sh` on the console's `session` scenario replayed through the C interface (the cost when only that shortcut is disabled, in total instructions, in the 99th percentile frame and in the worst frame). Machine-independent: instruction counts. Not measured on the console itself.

| ID | Answers in the long run | Long run, final save without this shortcut | Long run, extra instructions without it | Console, extra total / p99 frame / worst frame without it |
| --- | --- | --- | --- | --- |
| 2 | 0 | identical | 0 % | 0 % / 0 % / 0 % |
| 3 | 128,584 | identical | +0.06 % | +0.06 % / +0.03 % / 0 % |
| 4 | 77,150 | identical | +7.5 % | 0 % / 0 % / 0 % |
| 5, 6, 7 | 0 | identical | 0 % | 0 % / 0 % / 0 % |
| 8 | 10,282 | identical | +365 % | +445 % / +5,255 % / +280 % |
| 9 | 77,078 | identical | +7.5 % | 0 % / 0 % / 0 % |
| 10 | 2,573 | identical | +7.1 % | +8.0 % / +94 % / +6.6 % |
| 11 | marker for 12 to 17 | identical | 0 % | 0 % / 0 % / 0 % |
| 12 to 17 | 38,595 each | identical | +1.2 % each | +1.3 % / +15.7 % / +1.1 % each |
| 18 | 3,475,074 | identical | +3.8 % | +0.21 % / +0.6 % / +0.04 % |
| 19 | 3,626,050 | identical | +6.0 % | +6.7 % / +2.6 % / +0.19 % |
| 20 | 0 | identical | 0 % | 0 % / 0 % / 0 % |
| 21 | 18,564 | identical | +0.17 % | +0.06 % / 0 % / 0 % |

Also identical, with and without all shortcuts: 9 rounds of the same long game (3 game hours, two hours of offline progress in the middle, 124,460 bytes), and 3 rounds from a new game with every feature unlocked (125,884 bytes). The seven named tests above pass on a save produced by the port after 8 game hours (`NGU_TEST_SAVE`, with `NGU_TEST_DLL` and `NGU_TEST_ASSETS`, `cargo test --release -p clr --test wish_tick -- --ignored`); they build the states the long run does not reach (wishes, Titan auto-kill, equipped items).

What this does not show: shortcuts 2, 5, 6, 7 and 20 answered nothing in any long run, and 4 and 9 only in the unlocked-game run, so their gain on a late-game save is unmeasured here; shortcuts 3 and 21 are worth less than 0.2 % of the instructions on every scenario tried. D4 removes a shortcut that shows no gain on the real console. Nothing is removed yet: that needs a late-game save on the console, or the maintainer's decision. No shortcut changed a save in any run.
