use clr::value::{Ext, Obj, Value};
use clr::Vm;
use std::rc::Rc;

fn object(value: &Value) -> Rc<Obj> {
    let Value::Obj(object) = value else { panic!("Expected an object") };
    Rc::clone(object)
}

fn field(vm: &Vm, object: &Obj, name: &str) -> usize {
    vm.types[object.ty as usize].fields.iter().position(|field| field == name).unwrap()
}

fn member(vm: &Vm, owner: &Obj, name: &str) -> Rc<Obj> {
    object(&owner.f.borrow()[field(vm, owner, name)])
}

fn tick(vm: &mut Vm, method: u32, controller: &Rc<Obj>) {
    if let Err(error) = vm.invoke(method, vec![Value::Obj(Rc::clone(controller))]) {
        panic!("Wish update raised {}", vm.describe(&error));
    }
}

fn late_game(dll: &str, assets: &str, save: &str) -> Vm {
    let mut vm = Vm::new(dll);
    vm.eng.screen = (960, 600);
    vm.load_scene(assets).expect("load prepared game assets");
    vm.awake_all();
    vm.start_pending();
    clr::script::run_steps(&mut vm, &[format!("l,{save}")]);
    vm
}

fn run(dll: &str, assets: &str, save: &str, guarded: bool) -> (Vec<(i32, u32)>, u64, u64) {
    let mut vm = late_game(dll, assets, save);
    let controller = vm.eng.user_comps.iter().find_map(|component| {
        let Value::Obj(component) = component else { return None };
        (vm.types[component.ty as usize].name == "WishesController").then(|| Rc::clone(component))
    }).expect("wish controller");
    let update = vm.find_method(controller.ty, "updateAllWishes", 1).unwrap();
    let progress = vm.find_method(controller.ty, "progressPerTick", 2).unwrap();
    if !guarded {
        let methods = &mut Rc::get_mut(&mut vm.prog).unwrap().methods;
        methods[update as usize].guard = 0;
        methods[progress as usize].guard = 0;
    }
    let character = member(&vm, &controller, "character");
    let wishes = member(&vm, &character, "wishes");
    let entries = member(&vm, &wishes, "wishes");
    let entries = match &*entries.x.borrow() {
        Ext::List(items) => items.iter().map(object).collect::<Vec<_>>(),
        _ => panic!("Expected wish list"),
    };
    wishes.f.borrow_mut()[field(&vm, &wishes, "wishesOn")] = Value::I32(1);
    let resources = ["energy", "magic", "res3"].map(|name| field(&vm, &entries[0], name));
    let level = field(&vm, &entries[0], "level");
    let fraction = field(&vm, &entries[0], "progress");
    for entry in &entries {
        let mut fields = entry.f.borrow_mut();
        for slot in resources { fields[slot] = Value::I64(0); }
    }
    let start = vm.steps;
    tick(&mut vm, update, &controller);
    let idle_steps = vm.steps - start;

    character.f.borrow_mut()[field(&vm, &character, "energyPower")] = Value::F32(1_000_000.0);
    let magic = member(&vm, &character, "magic");
    magic.f.borrow_mut()[field(&vm, &magic, "magicPower")] = Value::F32(1_000_000.0);
    let res3 = member(&vm, &character, "res3");
    res3.f.borrow_mut()[field(&vm, &res3, "res3Power")] = Value::F32(1_000_000.0);
    for (i, entry) in entries.iter().take(3).enumerate() {
        let mut fields = entry.f.borrow_mut();
        for slot in resources { fields[slot] = Value::I64(1_000_000_000); }
        fields[level] = Value::I32(0);
        fields[fraction] = Value::F32(if i == 0 { 0.999_999_94 } else { 0.0 });
    }
    entries[2].f.borrow_mut()[resources[1]] = Value::I64(0);
    let start = vm.steps;
    tick(&mut vm, update, &controller);
    let active_steps = vm.steps - start;
    let result = entries.iter().map(|wish| {
        let fields = wish.f.borrow();
        (fields[level].as_i32(), fields[fraction].as_f32().to_bits())
    }).collect::<Vec<_>>();
    assert_eq!(result[0], (1, 0), "wish gained one level and reset its bar");
    assert!(f32::from_bits(result[1].1) > 0.0, "allocated wish gained progress");
    assert_eq!(result[2], (0, 0), "partly allocated wish stayed idle");
    (result, idle_steps, active_steps)
}

#[test]
#[ignore = "requires assets and a late-game save from the verified installation"]
fn wish_tick_preserves_levelups_and_idle_wishes() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let (optimized, idle_steps, active_steps) = run(&dll, &assets, &save, true);
    let (oracle, oracle_idle, oracle_active) = run(&dll, &assets, &save, false);
    assert_eq!(optimized, oracle);
    assert!(idle_steps < oracle_idle && active_steps < oracle_active);
}

#[test]
#[ignore = "requires assets and a late-game save from the verified installation"]
fn titan_checks_preserve_state_with_autokill_on_and_off() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    for enabled in ["false", "true"] {
        let run = |guarded: bool| {
            let mut vm = late_game(&dll, &assets, &save);
            if !guarded {
                for method in &mut Rc::get_mut(&mut vm.prog).unwrap().methods {
                    if (4..=7).contains(&method.guard) || matches!(method.guard, 9 | 30) { method.guard = 0; }
                }
            }
            let steps = vm.steps;
            clr::script::run_steps(&mut vm, &[
                format!("set,Character.settings.autoKillTitans,{enabled}"),
                "w,90".into(),
            ]);
            (clr::unity::dump_state(&vm), vm.steps - steps)
        };
        let (optimized, steps) = run(true);
        let (oracle, oracle_steps) = run(false);
        assert!(optimized == oracle, "visible state with auto-kill {enabled}");
        assert!(steps < oracle_steps, "instruction count with auto-kill {enabled}");
    }
}

#[test]
#[ignore = "requires assets and a late-game save from the verified installation"]
fn cooking_uses_the_exact_score_after_recipe_changes() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let mut vm = late_game(&dll, &assets, &save);
    let controller = vm.eng.user_comps.iter().filter_map(|component| match component {
        Value::Obj(component) if vm.types[component.ty as usize].name == "CookingController" => Some(component.clone()),
        _ => None,
    }).next().unwrap();
    let character = member(&vm, &controller, "character");
    let cooking = member(&vm, &character, "cooking");
    let target = field(&vm, &cooking, "pair1Target");
    let method = vm.find_method(controller.ty, "getOptimalScore", 1).unwrap();
    let score = |vm: &mut Vm| {
        let start = vm.steps;
        let score = vm.invoke(method, vec![Value::Obj(controller.clone())]).unwrap_or_else(|err| {
            panic!("Cooking score calculation raised {}", vm.describe(&err))
        });
        (score.as_f32().to_bits(), vm.steps - start)
    };
    let (first, initial_steps) = score(&mut vm);
    let (cached, cached_steps) = score(&mut vm);
    assert_eq!(cached, first);
    assert!(cached_steps < initial_steps);

    let old = cooking.f.borrow()[target].as_i32();
    cooking.f.borrow_mut()[target] = Value::I32(old + 10);
    let (changed, changed_steps) = score(&mut vm);
    assert!(changed_steps > cached_steps);
    Rc::get_mut(&mut vm.prog).unwrap().methods[method as usize].guard = 0;
    assert_eq!(changed, score(&mut vm).0);
}

#[test]
#[ignore = "requires assets and a late-game save from the verified installation"]
fn cooking_ui_updates_while_another_menu_is_selected() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let mut vm = late_game(&dll, &assets, &save);
    let controller = vm.eng.user_comps.iter().find_map(|component| {
        let Value::Obj(component) = component else { return None };
        (vm.types[component.ty as usize].name == "CookingController")
            .then(|| Rc::clone(component))
    }).unwrap();
    let character = member(&vm, &controller, "character");
    let cooking = member(&vm, &character, "cooking");
    let menu = field(&vm, &character, "menuID");
    let timer = field(&vm, &cooking, "cookTimer");
    let update = vm.find_method(controller.ty, "updateDishUI", 1).unwrap();
    character.f.borrow_mut()[menu] = Value::I32(0);
    cooking.f.borrow_mut()[timer] = Value::F32(0.0);
    vm.invoke(update, vec![Value::Obj(Rc::clone(&controller))])
        .unwrap_or_else(|error| panic!("Cooking update raised {}", vm.describe(&error)));
    let before = clr::unity::dump_state(&vm);
    cooking.f.borrow_mut()[timer] = Value::F32(1000.0);
    vm.invoke(update, vec![Value::Obj(controller)])
        .unwrap_or_else(|error| panic!("Cooking update raised {}", vm.describe(&error)));
    assert_ne!(before, clr::unity::dump_state(&vm));
}

#[test]
#[ignore = "requires assets and a save from the verified installation"]
fn achievement_scan_preserves_thresholds_and_bonus_points() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let run = |guarded: bool| {
        let mut vm = late_game(&dll, &assets, &save);
        let controller = vm.eng.user_comps.iter().find_map(|component| {
            let Value::Obj(component) = component else { return None };
            (vm.types[component.ty as usize].name == "AllAchievementsController")
                .then(|| Rc::clone(component))
        }).unwrap();
        let character = member(&vm, &controller, "character");
        let achievements = member(&vm, &character, "achievements");
        let completed = member(&vm, &achievements, "achievementComplete");
        {
            let Ext::List(entries) = &mut *completed.x.borrow_mut() else { panic!("Expected achievement list") };
            entries.fill(Value::bool(false));
        }
        let method = vm.find_method(controller.ty, "checkAchievements", 1).unwrap();
        if !guarded {
            Rc::get_mut(&mut vm.prog).unwrap().methods[method as usize].guard = 0;
        }
        let start = vm.steps;
        vm.invoke(method, vec![Value::Obj(controller.clone())]).unwrap_or_else(|error| {
            panic!("Achievement scan raised {}", vm.describe(&error))
        });
        let steps = vm.steps - start;
        let Ext::List(entries) = &*completed.x.borrow() else { panic!("Expected achievement list") };
        let flags = entries.iter().map(Value::as_bool).collect::<Vec<_>>();
        let totals = ["totalBP", "totalAchievementCount"].map(|name| {
            controller.f.borrow()[field(&vm, &controller, name)].as_i64()
        });
        ((totals, flags), steps)
    };
    let (optimized, steps) = run(true);
    let (reference, reference_steps) = run(false);
    assert_eq!(optimized, reference);
    assert!(optimized.0[1] > 0);
    assert!(steps < reference_steps);
}

#[test]
#[ignore = "requires assets and a save from the verified installation"]
fn boss_thresholds_and_loadout_shortcuts_match_the_interpreter() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let run = |guarded: bool| {
        let mut vm = late_game(&dll, &assets, &save);
        let component = |name: &str| vm.eng.user_comps.iter().find_map(|value| {
            value.as_obj().filter(|obj| vm.types[obj.ty as usize].name == name).cloned()
        }).unwrap();
        let character = component("Character");
        let settings = member(&vm, &character, "settings");
        let loadout = vm.eng.user_comps.iter().find_map(|value| {
            value.as_obj().filter(|obj| {
                vm.types[obj.ty as usize].name == "LoadoutController"
                    && obj.f.borrow()[field(&vm, obj, "id")].as_i32() == -1
            }).cloned()
        }).expect("equipped helmet slot");
        let boss = vm.find_method(character.ty, "effectiveBossID", 1).unwrap();
        let shortcut = vm.find_method(loadout.ty, "Update", 1).unwrap();
        if !guarded {
            let methods = &mut Rc::get_mut(&mut vm.prog).unwrap().methods;
            methods[boss as usize].guard = 0;
            methods[shortcut as usize].guard = 0;
        }
        let difficulty_field = field(&vm, &settings, "rebirthDifficulty");
        let boss_field = field(&vm, &character, "bossID");
        let start = vm.steps;
        let thresholds = [-1, 0, 1, 2, 3].map(|difficulty| {
            settings.f.borrow_mut()[difficulty_field] = Value::I32(difficulty);
            [-1, 301, i32::MAX].map(|value| {
                character.f.borrow_mut()[boss_field] = Value::I32(value);
                vm.invoke(boss, [Value::Obj(character.clone())])
                    .unwrap_or_else(|error| panic!("Boss threshold raised {}", vm.describe(&error)))
                    .as_i32()
            })
        });
        let boss_steps = vm.steps - start;
        loadout.f.borrow_mut()[field(&vm, &loadout, "hovered")] = Value::bool(true);
        settings.f.borrow_mut()[field(&vm, &settings, "simpleInvShortcuts")] = Value::bool(true);
        let start = vm.steps;
        tick(&mut vm, shortcut, &loadout);
        let idle_steps = vm.steps - start;
        let shortcut_steps = [97, 100].map(|key| {
            vm.eng.keys_edge.insert(key);
            let start = vm.steps;
            tick(&mut vm, shortcut, &loadout);
            vm.eng.keys_edge.remove(&key);
            vm.steps - start
        });
        (thresholds, boss_steps, idle_steps, shortcut_steps)
    };
    let (thresholds, boss_steps, idle, shortcuts) = run(true);
    let (oracle_thresholds, oracle_steps, oracle_idle, oracle_shortcuts) = run(false);
    assert_eq!(thresholds, oracle_thresholds);
    assert!(boss_steps < oracle_steps && idle < oracle_idle);
    assert_eq!(shortcuts, oracle_shortcuts);
    assert!(shortcuts.iter().all(|&steps| steps > 0));
}

#[test]
#[ignore = "requires assets and a late-game save from the verified installation"]
fn inventory_bonus_shortcuts_match_interpreter_for_all_types() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let mut vm = late_game(&dll, &assets, &save);
    let controller = vm.eng.user_comps.iter().find_map(|v| {
        v.as_obj().filter(|o| vm.types[o.ty as usize].name == "InventoryController").cloned()
    }).expect("inventory controller");
    let character = member(&vm, &controller, "character");
    let inventory = member(&vm, &character, "inventory");
    let weapon = member(&vm, &inventory, "weapon");
    let disabled = field(&vm, &inventory, "disabled");
    let total = vm.find_method(controller.ty, "specBonus", 2).unwrap();
    let equip = vm.find_method(controller.ty, "equipSpecBonus", 3).unwrap();
    let guards = [vm.prog.methods[total as usize].guard, vm.prog.methods[equip as usize].guard];
    assert_eq!(guards, [21, 20]);
    for is_disabled in [false, true] {
        inventory.f.borrow_mut()[disabled] = Value::bool(is_disabled);
        for name in ["attackBonus", "defenseBonus"] {
            let method = vm.find_method(controller.ty, name, 1).unwrap();
            let [native, interpreted] = [31, 0].map(|guard| {
                assert_eq!(vm.prog.methods[method as usize].guard, 31);
                Rc::get_mut(&mut vm.prog).unwrap().methods[method as usize].guard = guard;
                let value = vm.invoke(method, [Value::Obj(controller.clone())]).unwrap_or_else(|e| panic!("{}", vm.describe(&e)));
                Rc::get_mut(&mut vm.prog).unwrap().methods[method as usize].guard = 31;
                value.as_f32().to_bits()
            });
            assert_eq!(native, interpreted, "{name}, disabled {is_disabled}");
            assert_eq!(f32::from_bits(native) == 0.0, is_disabled, "{name} of the saved equipment");
        }
        for kind in 0..52 {
            let args = [Value::Obj(controller.clone()), Value::I32(kind)];
            let equipment_args = [Value::Obj(controller.clone()), Value::I32(kind), Value::Obj(weapon.clone())];
            let optimized = vm.invoke(total, args.clone()).unwrap_or_else(|e| panic!("{}", vm.describe(&e))).as_f32().to_bits();
            let optimized_equip = vm.invoke(equip, equipment_args.clone()).unwrap_or_else(|e| panic!("{}", vm.describe(&e))).as_f32().to_bits();
            let methods = &mut Rc::get_mut(&mut vm.prog).unwrap().methods;
            methods[total as usize].guard = 0;
            methods[equip as usize].guard = 0;
            let reference = vm.invoke(total, args).unwrap_or_else(|e| panic!("{}", vm.describe(&e))).as_f32().to_bits();
            let reference_equip = vm.invoke(equip, equipment_args).unwrap_or_else(|e| panic!("{}", vm.describe(&e))).as_f32().to_bits();
            let methods = &mut Rc::get_mut(&mut vm.prog).unwrap().methods;
            methods[total as usize].guard = guards[0];
            methods[equip as usize].guard = guards[1];
            assert_eq!(optimized, reference, "total bonus kind {kind}, disabled {is_disabled}");
            assert_eq!(optimized_equip, reference_equip, "weapon bonus kind {kind}, disabled {is_disabled}");
        }
    }
}

#[test]
#[ignore = "requires assets and a late-game save from the verified installation"]
fn level_effects_match_the_interpreter_for_every_wish_perk_and_quirk() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let mut vm = late_game(&dll, &assets, &save);
    for (class, name) in [("WishesController", "wishEffect"), ("ItopodPerkController", "perkEffect"), ("BeastQuestPerkController", "quirkEffect")] {
        let controller = vm.eng.user_comps.iter().find_map(|v| v.as_obj().filter(|o| vm.types[o.ty as usize].name == class).cloned()).unwrap();
        let character = member(&vm, &controller, "character");
        let settings = member(&vm, &character, "settings");
        let slot = field(&vm, &settings, "rebirthDifficulty");
        let method = vm.find_method(controller.ty, name, 2).unwrap();
        assert_eq!(vm.prog.methods[method as usize].guard, 32);
        let mut above_one = 0;
        for difficulty in 0..3 {
            settings.f.borrow_mut()[slot] = Value::I32(difficulty);
            // past the last one, both answer with the same exception
            for id in -1..260 {
                let [native, interpreted] = [32, 0].map(|guard| {
                    Rc::get_mut(&mut vm.prog).unwrap().methods[method as usize].guard = guard;
                    vm.invoke(method, [Value::Obj(controller.clone()), Value::I32(id)]).ok().map(|value| value.as_f32().to_bits())
                });
                assert_eq!(native, interpreted, "{name} {id}, difficulty {difficulty}");
                above_one += usize::from(native.is_some_and(|value| f32::from_bits(value) > 1.0));
            }
        }
        println!("{name}: {above_one} above 1");
        Rc::get_mut(&mut vm.prog).unwrap().methods[method as usize].guard = 32;
    }
}

#[test]
#[ignore = "requires assets and a save from the verified installation"]
fn enum_labels_use_member_names_through_constrained_calls() {
    // `constrained. T callvirt Object::ToString` on an enum gives the member name, as the CLI boxes the value first:
    // item bonus names without their own text, card bonus names and wish difficulties.
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let mut vm = late_game(&dll, &assets, &save);
    let mut label = |controller: &str, method: &str, value: i32| {
        let component = vm.eng.user_comps.iter().find_map(|value| {
            value.as_obj().filter(|obj| vm.types[obj.ty as usize].name == controller).cloned()
        }).unwrap();
        let method = vm.find_method(component.ty, method, 2).unwrap();
        let text = vm.invoke(method, [Value::Obj(component), Value::I32(value)])
            .unwrap_or_else(|error| panic!("{controller} raised {}", vm.describe(&error)));
        clr::bcl_core::to_string(&mut vm, &text).unwrap_or_default()
    };
    assert_eq!(label("InventoryController", "effectName", 23), "Respawn");
    assert_eq!(label("InventoryController", "effectName", 6), "GoldDropRNG");
    assert_eq!(label("InventoryController", "effectName", 1), "Energy Power");
    assert!(label("WishesController", "difficultyString", 1).contains("EVIL DIFFICULTY WISH"));
    assert!(!label("CardsController", "getBonusName", 5).chars().all(|c| c.is_ascii_digit()));
}

/// The automatic boost and merge refresh the inventory after every slot. Leaving out the refreshes that change nothing
/// must leave the same save, with boosts and copies of items to move as with nothing to do.
#[test]
#[ignore = "requires assets and a late-game save from the verified installation"]
fn automatic_boost_and_merge_leave_the_same_save() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let run = |guarded: bool| {
        let mut vm = late_game(&dll, &assets, &save);
        let component = |vm: &Vm, name: &str| vm.eng.user_comps.iter().find_map(|value| {
            value.as_obj().filter(|obj| vm.types[obj.ty as usize].name == name).cloned()
        }).unwrap();
        let controller = component(&vm, "InventoryController");
        let names = component(&vm, "ItemNameDesc");
        let refresh = vm.find_method(controller.ty, "updateInventory", 1).unwrap();
        if !guarded {
            Rc::get_mut(&mut vm.prog).unwrap().methods[refresh as usize].guard = 0;
        }
        let loot = vm.find_method(names.ty, "makeLoot", 2).unwrap();
        let automatic = ["autoBoost", "autoMerge"].map(|name| vm.find_method(controller.ty, name, 1).unwrap());
        let mut states = Vec::new();
        let start = vm.steps;
        for round in 0..3 {
            if round > 0 {
                // Boosts of every kind, then two copies of some equipment.
                for id in [1, 2, 14, 15, 27, 28, 40, 40, 41, 41] {
                    vm.invoke(loot, vec![Value::Obj(names.clone()), Value::I32(id)])
                        .unwrap_or_else(|error| panic!("makeLoot raised {}", vm.describe(&error)));
                }
            }
            for method in automatic {
                tick(&mut vm, method, &controller);
                states.push(clr::autoplay::save_text(&mut vm).unwrap());
            }
        }
        (states, vm.steps - start)
    };
    let (states, steps) = run(true);
    let (reference, reference_steps) = run(false);
    println!("{steps} instructions instead of {reference_steps}");
    assert!(states == reference, "the saves differ");
    assert!(states[1] != states[3], "nothing moved");
    assert!(steps < reference_steps);
}

/// Guards 26 to 29: every page leaves the same save, and the Inventory page opens with the same item texts, bonuses and statistics.
#[test]
#[ignore = "needs prepared game data and a late-game save"]
fn pages_open_without_the_unseen_item_texts() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let run = |guarded: bool| {
        let mut vm = late_game(&dll, &assets, &save);
        if !guarded {
            for method in &mut Rc::get_mut(&mut vm.prog).unwrap().methods {
                if ["itemTooltipText", "updateEquipmentBonus", "updateBonuses", "updateDisplay"].contains(&method.name.as_ref()) {
                    method.guard = 0;
                }
            }
        }
        let mut states = Vec::new();
        let start = vm.steps;
        for menu in [0, 6, 8, 9, 13, 4, 16, 4] {
            clr::autoplay::swap_menu(&mut vm, menu);
            states.push(clr::autoplay::save_text(&mut vm).unwrap());
            if menu == 4 {
                let display = vm.eng.user_comps.iter().filter_map(Value::as_obj).find(|o| vm.types[o.ty as usize].name == "EquipmentDisplay").cloned().unwrap();
                let shown = clr::unity::with_comp(&Value::Obj(member(&vm, &display, "equipStats")), |c| if let clr::unity::CK::Text(text) = &c.k { text.text.clone() } else { String::new() }).unwrap();
                assert!(shown.contains("Special Bonuses"), "{shown}");
                states.push(shown);
                for value in vm.eng.user_comps.clone() {
                    let Some(slot) = value.as_obj() else { continue };
                    if vm.types[slot.ty as usize].name == "InventoryController" {
                        states.push(match &slot.f.borrow()[field(&vm, slot, "bonusDisplay")] { Value::Str(text) => text.to_string(), _ => String::new() });
                    }
                    if ["ItemController", "LoadoutController", "LoadoutDisplayController"].contains(&vm.types[slot.ty as usize].name.as_ref()) {
                        states.push(match &slot.f.borrow()[field(&vm, slot, "message")] { Value::Str(text) => text.to_string(), _ => String::new() });
                    }
                }
            }
        }
        (states, vm.steps - start)
    };
    let (states, steps) = run(true);
    let (reference, reference_steps) = run(false);
    println!("{steps} instructions instead of {reference_steps}, {} states", states.len());
    assert!(states.len() > 100 && states == reference, "the saves or the texts differ");
    assert!(steps < reference_steps);
}

#[test]
#[ignore = "Requires the player's prepared game and save"]
fn perks_are_ordered_by_cost() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let mut vm = late_game(&dll, &assets, &save);
    let perks = vm.eng.user_comps.iter().filter_map(Value::as_obj).find(|o| vm.types[o.ty as usize].name == "ItopodPerkController").cloned().expect("perk controller");
    let order = vm.find_method(perks.ty, "orderBaseCost", 1).unwrap();
    let fill = vm.find_method(perks.ty, "constructFullList", 1).unwrap();
    tick(&mut vm, fill, &perks);
    let numbers = |vm: &Vm, name: &str| -> Vec<f64> {
        match &*member(vm, &perks, name).x.borrow() {
            Ext::List(items) | Ext::Arr(items) => items.iter().map(|v| match v { Value::F64(x) => *x, v => v.as_i64() as f64 }).collect(),
            _ => panic!("{name} is not a list"),
        }
    };
    let (mut expected, cost) = (numbers(&vm, "curValidUpgradesList"), numbers(&vm, "cost"));
    expected.sort_by(|a, b| cost[*a as usize].total_cmp(&cost[*b as usize]));
    let dictionary = vm.type_id("System.Collections.Generic.Dictionary`2");
    let slot = field(&vm, &perks, "dictDouble");
    perks.f.borrow_mut()[slot] = Value::Obj(Obj::new(dictionary, 0, Ext::Dict(Default::default())));
    let start = std::time::Instant::now();
    tick(&mut vm, order, &perks);
    println!("{} perks ordered in {:?}", expected.len(), start.elapsed());
    assert!(expected.len() > 100 && numbers(&vm, "curValidUpgradesList") == expected);
}

#[test]
#[ignore = "requires assets and a late-game save from the verified installation"]
fn training_levels_match_the_interpreter() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let mut vm = late_game(&dll, &assets, &save);
    for (class, kind, title) in [("OffenseTraining", "attack", "Attack"), ("DefenseTraining", "defense", "Defense")] {
        let skills: Vec<_> = vm.eng.user_comps.iter().filter_map(|v| v.as_obj().filter(|o| vm.types[o.ty as usize].name == class).cloned()).collect();
        assert_eq!(skills.len(), 6);
        let method = vm.find_method(skills[0].ty, "levelUp", 1).unwrap();
        assert_eq!(vm.prog.methods[method as usize].guard, 38);
        let character = member(&vm, &skills[0], "character");
        let training = member(&vm, &character, "training");
        let (menu, total) = (field(&vm, &character, "menuID"), field(&vm, &training, &format!("_total{title}Levels")));
        let (levels, progress) = (member(&vm, &training, &format!("_{kind}Training")), member(&vm, &training, &format!("_{kind}BarProgress")));
        let bonuses = [(member(&vm, &member(&vm, &member(&vm, &character, "adventure"), "itopod"), "perkLevel"), 15), (member(&vm, &member(&vm, &character, "beastQuest"), "quirkLevel"), 17)];
        let wishes = member(&vm, &member(&vm, &character, "wishes"), "wishes");
        let wish = match &*wishes.x.borrow() {
            Ext::List(wishes) => object(&wishes[23]),
            _ => panic!("Expected the wishes"),
        };
        let wish_level = field(&vm, &wish, "level");
        let mut cheaper = 0;
        for shown in [0, 8] {
            for owned in 0..8 {
                for ((list, index), bit) in bonuses.iter().zip(0..) {
                    let Ext::List(items) = &mut *list.x.borrow_mut() else { panic!("Expected a list") };
                    items[*index] = Value::I64(owned >> bit & 1);
                }
                wish.f.borrow_mut()[wish_level] = Value::I32((owned >> 2 & 1) as i32);
                for skill in &skills {
                    let Value::I32(id) = skill.f.borrow()[field(&vm, skill, "id")] else { panic!("Expected a number") };
                    let unlock = (id as i64 + 1) * 5000;
                    for level in [0, unlock - 4, unlock - 3, unlock - 2, unlock - 1, unlock, i64::MAX - 9, i64::MAX - 5, i64::MAX - 2, i64::MAX] {
                        let [native, interpreted] = [38, 0].map(|guard| {
                            Rc::get_mut(&mut vm.prog).unwrap().methods[method as usize].guard = guard;
                            for (list, value) in [(&levels, Value::I64(level)), (&progress, Value::F32(1.0))] {
                                let Ext::Arr(items) = &mut *list.x.borrow_mut() else { panic!("Expected an array") };
                                items[id as usize] = value;
                            }
                            character.f.borrow_mut()[menu] = Value::I32(shown);
                            training.f.borrow_mut()[total] = Value::I64(level);
                            let start = vm.steps;
                            tick(&mut vm, method, skill);
                            let steps = vm.steps - start;
                            let lists = [&levels, &progress].map(|list| {
                                let Ext::Arr(items) = &*list.x.borrow() else { panic!("Expected an array") };
                                items.iter().map(|value| match value {
                                    Value::I64(level) => *level as u64,
                                    Value::F32(progress) => progress.to_bits() as u64,
                                    _ => panic!("Expected a number"),
                                }).collect::<Vec<_>>()
                            });
                            let Value::I64(total) = training.f.borrow()[total] else { panic!("Expected a total") };
                            ((lists, total), steps)
                        });
                        assert_eq!(native.0, interpreted.0, "{class} {id}, level {level}, bonuses {owned}, page {shown}");
                        cheaper += usize::from(native.1 < interpreted.1);
                    }
                }
            }
        }
        println!("{class}: {cheaper} without the interpreter");
        assert!(cheaper > 250);
    }
}

/// Every NGU for 120 updates, its page open, then the energy, magic and resource 3 bars filling from nothing: levels,
/// progress, bars and amounts, and the instructions it took.
fn ngu_updates(vm: &mut Vm, class: &str, list: &str, resource: &str, menu: i32, track: i32) -> (Vec<String>, u64) {
    let controllers: Vec<_> = vm.eng.user_comps.iter().filter_map(|v| v.as_obj().filter(|o| vm.types[o.ty as usize].name == class).cloned()).collect();
    let character = member(vm, &controllers[0], "character");
    character.f.borrow_mut()[field(vm, &character, "menuID")] = Value::I32(menu);
    let settings = member(vm, &character, "settings");
    settings.f.borrow_mut()[field(vm, &settings, "antiFlickerBars")] = Value::I32(1);
    settings.f.borrow_mut()[field(vm, &settings, "nguLevelTrack")] = Value::I32(track);
    let skills = match &*member(vm, &member(vm, &character, "NGU"), list).x.borrow() {
        Ext::List(items) => items.iter().map(object).collect::<Vec<_>>(),
        _ => panic!("Expected the list of NGU"),
    };
    // from bars that fill at every update to bars that barely move
    for (i, skill) in skills.iter().enumerate() {
        skill.f.borrow_mut()[field(vm, skill, resource)] = Value::I64([i64::MAX / 4, 1_000_000_000_000, 1_000][i % 3]);
        for level in ["level", "evilLevel", "sadisticLevel"] {
            skill.f.borrow_mut()[field(vm, skill, level)] = Value::I64(1_000 * i as i64);
        }
    }
    let update = vm.find_method(controllers[0].ty, "updateNGU", 1).unwrap();
    let amounts = [("Energy", "updateBar", character.clone(), "curEnergy"), ("MagicDisplay", "updateMagicBar", member(vm, &character, "magic"), "curMagic"),
        ("Resource3Display", "updateRes3Bar", member(vm, &character, "res3"), "curRes3")].map(|(class, name, owner, amount)| {
        let bar = vm.eng.user_comps.iter().find_map(|v| v.as_obj().filter(|o| vm.types[o.ty as usize].name == class).cloned()).unwrap();
        let slot = field(vm, &owner, amount);
        owner.f.borrow_mut()[slot] = Value::I64(0);
        (vm.find_method(bar.ty, name, 1).unwrap(), bar, owner, slot)
    });
    let (start, mut seen) = (vm.steps, vec![]);
    for _ in 0..120 {
        for controller in &controllers {
            tick(vm, update, controller);
            let slider = controller.f.borrow()[field(vm, controller, "slider")].clone();
            let bar = clr::unity::with_comp(&slider, |c| match &c.k { clr::unity::CK::Sel(s) => s.value.to_bits(), _ => panic!("Expected a bar") });
            seen.push(format!("{bar:?}"));
        }
        for (update, bar, owner, slot) in &amounts {
            tick(vm, *update, bar);
            let Value::I64(amount) = owner.f.borrow()[*slot] else { panic!("Expected an amount") };
            seen.push(amount.to_string());
        }
    }
    let steps = vm.steps - start;
    assert!(amounts.iter().any(|(_, _, owner, slot)| matches!(owner.f.borrow()[*slot], Value::I64(amount) if amount > 0)));
    seen.extend(skills.iter().map(|skill| format!("{:?}", ["level", "evilLevel", "sadisticLevel", "progress", "evilProgress", "sadisticProgress"].map(|name| {
        match &skill.f.borrow()[field(vm, skill, name)] {
            Value::I64(level) => *level as u64,
            Value::F32(progress) => progress.to_bits() as u64,
            _ => panic!("Unexpected {name}"),
        }
    }))));
    (seen, steps)
}

#[test]
#[ignore = "requires assets and a late-game save from the verified installation"]
fn ngu_and_resource_bars_match_the_interpreter() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let runs = [true, false].map(|guarded| {
        let mut vm = late_game(&dll, &assets, &save);
        if !guarded {
            for method in Rc::get_mut(&mut vm.prog).unwrap().methods.iter_mut().filter(|m| matches!(m.guard, 34 | 35 | 37)) {
                method.guard = 0;
            }
        }
        (0..3).flat_map(|track| [
            ngu_updates(&mut vm, "NGUController", "skills", "energy", 8, track),
            ngu_updates(&mut vm, "NGUMagicController", "magicSkills", "magic", 37, track),
        ]).collect::<Vec<_>>()
    });
    for (native, interpreted) in runs[0].iter().zip(&runs[1]) {
        assert_eq!(native.0, interpreted.0);
        println!("{} instead of {}", native.1, interpreted.1);
        assert!(native.1 < interpreted.1);
    }
}

/// Guards 3, 39 and 40: hacks, augments, blood magic and wishes all at work, levels included, leave the same save.
#[test]
#[ignore = "requires assets and a late-game save from the verified installation"]
fn everything_at_work_leaves_the_same_save() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let run = |guarded: bool| {
        let mut vm = late_game(&dll, &assets, &save);
        if !guarded {
            for method in Rc::get_mut(&mut vm.prog).unwrap().methods.iter_mut().filter(|m| matches!(m.guard, 3 | 35 | 39 | 40)) {
                method.guard = 0;
            }
        }
        let mut steps: Vec<String> = [
            "hacks.hacksOn,true", "hacks.hacks[*].target,0", "wishes.wishesOn,true",
            "augments.augs[*].augEnergy,1000000000000", "augments.augs[*].upgradeEnergy,1000000000000", "realGold,1E+300",
            "bloodMagic.ritual[*].magic,1000000000000",
            // the Augments page open, its bars without flicker: they ask for the same speeds
            "menuID,5", "settings.antiFlickerBars,1",
        ].map(String::from).into();
        for wish in 0..4 {
            for (field, value) in [("energy", "1000000000000"), ("magic", "1000000000000"), ("res3", "1000000000"), ("level", "0")] {
                steps.push(format!("wishes.wishes[{wish}].{field},{value}"));
            }
        }
        // Hack 13, the speed of them all, gains levels while the others are at every stage of theirs.
        for hack in 0..15 {
            steps.push(format!("hacks.hacks[{hack}].res3,{}", if hack == 13 { 1_000_000_000 } else { 10i64.pow(hack % 10) }));
            steps.push(format!("hacks.hacks[{hack}].level,{}", if hack == 13 { 0 } else { 1000 }));
        }
        // one that ends during the run
        steps.push("wishes.wishes[2].progress,0.9999".into());
        clr::script::run_steps(&mut vm, &steps.iter().map(|step| format!("set,Character.{step}")).collect::<Vec<_>>());
        let updates: Vec<_> = vm.eng.user_comps.iter().filter_map(|value| {
            let object = value.as_obj()?;
            let name = match &*vm.types[object.ty as usize].name {
                "HacksController" => "updateAllHacks",
                "AugmentController" => "updateAug",
                "BloodMagicController" => "updateBloodMagic",
                "WishesController" => "updateAllWishes",
                _ => return None,
            };
            Some((vm.find_method(object.ty, name, 1)?, object.clone()))
        }).collect();
        assert!(updates.len() > 15);
        let start = vm.steps;
        let states: Vec<_> = (0..4).map(|_| {
            for _ in 0..150 {
                for (method, controller) in &updates { tick(&mut vm, *method, controller); }
            }
            let bars: Vec<_> = updates.iter().filter(|(_, c)| vm.types[c.ty as usize].name == "AugmentController").flat_map(|(_, controller)| {
                ["augSlider", "upgradeSlider"].map(|name| {
                    let slider = controller.f.borrow()[field(&vm, controller, name)].clone();
                    clr::unity::with_comp(&slider, |c| match &c.k { clr::unity::CK::Sel(s) => s.value.to_bits(), _ => panic!("Expected a bar") })
                })
            }).collect();
            (clr::autoplay::save_text(&mut vm).unwrap(), bars)
        }).collect();
        (states, vm.steps - start)
    };
    let (states, steps) = run(true);
    let (reference, reference_steps) = run(false);
    println!("{steps} instead of {reference_steps}");
    assert!(states == reference, "the saves or the bars of the augments differ");
    assert!(states[0] != states[3], "nothing advanced");
    assert!(steps < reference_steps);
}

/// Guard 39: the levels the hacks gain in the time away, the thirteenth raising the speed of the ones after it.
#[test]
#[ignore = "requires assets and a late-game save from the verified installation"]
fn hacks_gain_the_same_levels_away() {
    let dll = std::env::var("NGU_TEST_DLL").unwrap();
    let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
    let save = std::env::var("NGU_TEST_SAVE").unwrap();
    let run = |guarded: bool| {
        let mut vm = late_game(&dll, &assets, &save);
        if !guarded {
            for method in Rc::get_mut(&mut vm.prog).unwrap().methods.iter_mut().filter(|m| matches!(m.guard, 35 | 39)) {
                method.guard = 0;
            }
        }
        let steps: Vec<_> = (0..15).flat_map(|hack| [
            format!("set,Character.hacks.hacks[{hack}].res3,{}", 10i64.pow(5 + hack % 5)),
            format!("set,Character.hacks.hacks[{hack}].level,{}", if hack == 13 { 0 } else { 900 }),
        ]).collect();
        clr::script::run_steps(&mut vm, &steps);
        let character = vm.eng.user_comps.iter().find_map(|v| v.as_obj().filter(|o| vm.types[o.ty as usize].name == "Character").cloned()).unwrap();
        let away = vm.find_method(character.ty, "hacksOfflineProgress", 2).unwrap();
        let start = vm.steps;
        let hacks = vm.eng.user_comps.iter().find_map(|v| v.as_obj().filter(|o| vm.types[o.ty as usize].name == "HacksController").cloned()).unwrap();
        let cap = vm.find_method(hacks.ty, "hardCapLevel", 2).unwrap();
        let Ok(Value::I64(cap)) = vm.invoke(cap, [Value::Obj(hacks), Value::I32(13)]) else { panic!("Expected a level") };
        // the last time, the thirteenth reaches its highest level, and the next one is slow enough to show it
        let states: Vec<_> = [60, 3600, 28800, 3600].into_iter().zip(0..).map(|(seconds, round)| {
            if round == 3 {
                clr::script::run_steps(&mut vm, &[
                    format!("set,Character.hacks.hacks[13].level,{}", cap - 1), "set,Character.hacks.hacks[13].res3,1000000000000000".into(),
                    "set,Character.hacks.hacks[14].level,3000".into(), "set,Character.hacks.hacks[14].res3,100000".into(),
                ]);
            }
            vm.invoke(away, [Value::Obj(character.clone()), Value::I32(seconds)]).unwrap_or_else(|error| panic!("raised {}", vm.describe(&error)));
            clr::autoplay::save_text(&mut vm).unwrap()
        }).collect();
        (states, vm.steps - start)
    };
    let (states, steps) = run(true);
    let (reference, reference_steps) = run(false);
    println!("{steps} instead of {reference_steps}");
    assert!(states == reference, "the saves differ");
    assert!(states[0] != states[2], "no level gained");
    assert!(steps < reference_steps);
}
