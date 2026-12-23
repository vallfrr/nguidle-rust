use super::*;

pub(super) struct WishTickFields {
    pub(super) caller: u32,
    pub(super) character: (u32, usize),
    pub(super) wishes: (u32, usize),
    pub(super) entries: (u32, usize),
    pub(super) wish_type: u32,
    pub(super) resources: [usize; 3],
    controller: u32,
    level: usize,
    progress: usize,
    on: (u32, usize),
    speed: u32,
    max_level: u32,
}

impl WishTickFields {
    pub(super) fn resolve(vm: &Vm) -> Option<Self> {
        let field = |name, field| field_ref(vm, name, field);
        let character = field("WishesController", "character")?;
        let (wish_type, energy) = field("Wish", "energy")?;
        Some(Self {
            caller: vm.find_method(character.0, "updateAllWishes", 1)?,
            character,
            wishes: field("Character", "wishes")?,
            entries: field("Wishes", "wishes")?,
            wish_type,
            resources: [energy, field("Wish", "magic")?.1, field("Wish", "res3")?.1],
            controller: character.0,
            level: field("Wish", "level")?.1,
            progress: field("Wish", "progress")?.1,
            on: field("Wishes", "wishesOn")?,
            speed: vm.find_method(character.0, "progressPerTick", 2)?,
            max_level: vm.find_method(character.0, "maxWishLevel", 2)?,
        })
    }

    pub(super) fn entries(&self, controller: &Value) -> Option<Rc<Obj>> {
        let character = read_field(controller, self.character)?;
        let wishes = read_field(&character, self.wishes)?;
        let Value::Obj(entries) = read_field(&wishes, self.entries)? else { return None };
        Some(entries)
    }

    pub(super) fn unallocated(&self, wish: &Value) -> bool {
        let Value::Obj(wish) = wish else { return false };
        if wish.ty != self.wish_type { return false; }
        wish.f.try_borrow().is_ok_and(|fields| {
            self.resources.iter().any(|&slot| matches!(fields.get(slot), Some(Value::I64(0))))
        })
    }

    pub(super) fn no_progress(&self, stack: &[Value], caller: Option<&u32>) -> bool {
        if caller != Some(&self.caller) { return false; }
        let [controller, Value::I32(index), ..] = stack else { return false };
        let Some(entries) = self.entries(controller) else { return false };
        let Ok(entries) = entries.x.try_borrow() else { return false };
        let Ext::List(entries) = &*entries else { return false };
        entries.get(*index as usize).is_some_and(|wish| self.unallocated(wish))
    }

    pub(super) fn all_idle(&self, controller: &Value) -> Option<bool> {
        let entries = self.entries(controller)?;
        let entries = entries.x.try_borrow().ok()?;
        let Ext::List(entries) = &*entries else { return None };
        Some(entries.iter().all(|wish| self.unallocated(wish)))
    }
}

/// Field slots for the native `InventoryController.equipSpecBonus` / `specBonus` (guards 20, 21).
#[derive(Clone, Copy)]
pub(super) struct EquipSpecFields {
    pub(super) character: (u32, usize),
    pub(super) challenges: (u32, usize),
    pub(super) no_equipment: (u32, usize),
    pub(super) in_challenge: (u32, usize),
    pub(super) inventory: (u32, usize),
    pub(super) disabled: (u32, usize),
    pub(super) spec_type: [(u32, usize); 3],
    pub(super) spec_cur: [(u32, usize); 3],
    pub(super) boss_required: (u32, usize),
    /// Equipment: curAttack, curDefense
    pub(super) stats: [(u32, usize); 2],
    /// Inventory: weapon, head, chest, legs, boots, weapon2, accs
    pub(super) parts: [(u32, usize); 7],
    pub(super) weapon2_factor: u32,
}

impl EquipSpecFields {
    pub(super) fn resolve(vm: &Vm) -> Option<Self> {
        let f = |t, n| field_ref(vm, t, n);
        Some(Self {
            character: f("InventoryController", "character")?,
            challenges: f("Character", "challenges")?,
            no_equipment: f("Challenges", "noEquipmentChallenge")?,
            in_challenge: f("Challenge", "inChallenge")?,
            inventory: f("Character", "inventory")?,
            disabled: f("Inventory", "disabled")?,
            spec_type: [f("Equipment", "spec1Type")?, f("Equipment", "spec2Type")?, f("Equipment", "spec3Type")?],
            spec_cur: [f("Equipment", "spec1Cur")?, f("Equipment", "spec2Cur")?, f("Equipment", "spec3Cur")?],
            boss_required: f("Equipment", "bossRequired")?,
            stats: [f("Equipment", "curAttack")?, f("Equipment", "curDefense")?],
            parts: ["weapon", "head", "chest", "legs", "boots", "weapon2", "accs"].map(|n| f("Inventory", n)).into_iter().collect::<Option<Vec<_>>>()?.try_into().ok()?,
            weapon2_factor: vm.find_method(f("InventoryController", "character")?.0, "weapon2Factor", 1)?,
        })
    }
}

/// Field slots for the native `wishEffect`, `perkEffect` and `quirkEffect` (guard 32).
#[derive(Clone, Copy)]
pub(super) struct LevelEffectFields {
    settings: (u32, usize),
    difficulty: (u32, usize),
    /// WishesController: character, properties; Character.wishes, Wishes.wishes, Wish.level; WishProperties: difficultyRequirement, effectPerLevel
    wish: [(u32, usize); 7],
    /// ItopodPerkController: character, perkDifficultyReq, effectPerLevel; Character.adventure, Adventure.itopod, Itopod.perkLevel
    perk: [(u32, usize); 6],
    /// BeastQuestPerkController: character, quirkDifficultyReq, effectPerLevel; Character.beastQuest, BeastQuest.quirkLevel
    quirk: [(u32, usize); 5],
}

impl LevelEffectFields {
    pub(super) fn resolve(vm: &Vm) -> Option<Self> {
        let f = |t, n| field_ref(vm, t, n);
        Some(Self {
            settings: f("Character", "settings")?,
            difficulty: vm.effective_boss_fields?[2],
            wish: [
                f("WishesController", "character")?,
                f("WishesController", "properties")?,
                f("Character", "wishes")?,
                f("Wishes", "wishes")?,
                f("Wish", "level")?,
                f("WishProperties", "difficultyRequirement")?,
                f("WishProperties", "effectPerLevel")?,
            ],
            perk: [
                f("ItopodPerkController", "character")?,
                f("ItopodPerkController", "perkDifficultyReq")?,
                f("ItopodPerkController", "effectPerLevel")?,
                f("Character", "adventure")?,
                f("Adventure", "itopod")?,
                f("ITOPOD", "perkLevel")?,
            ],
            quirk: [
                f("BeastQuestPerkController", "character")?,
                f("BeastQuestPerkController", "quirkDifficultyReq")?,
                f("BeastQuestPerkController", "effectPerLevel")?,
                f("Character", "beastQuest")?,
                f("BeastQuest", "quirkLevel")?,
            ],
        })
    }
}

/// Field slots for the native `levelUp` of the basic training (guard 38), for the attack or the defense skills.
#[derive(Clone, Copy)]
pub(super) struct TrainingFields {
    character: (u32, usize),
    id: (u32, usize),
    menu: (u32, usize),
    training: (u32, usize),
    progress: (u32, usize),
    levels: (u32, usize),
    total: (u32, usize),
}

impl TrainingFields {
    pub(super) fn resolve(vm: &Vm, class: &str, kind: &str, title: &str) -> Option<Self> {
        let f = |t, n: &str| field_ref(vm, t, n);
        Some(Self {
            character: f(class, "character")?,
            id: f(class, "id")?,
            menu: f("Character", "menuID")?,
            training: f("Character", "training")?,
            progress: f("Training", &format!("_{kind}BarProgress"))?,
            levels: f("Training", &format!("_{kind}Training"))?,
            total: f("Training", &format!("_total{title}Levels"))?,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct ItemTextFields {
    character: (u32, usize),
    /// Character.menuSwapper, MenuSwapper.menuID: the page shown (Character.menuID goes back to 0 on a reset, whatever is shown)
    menu: [(u32, usize); 2],
    id: (u32, usize),
    kind: (u32, usize),
    level: (u32, usize),
    transform: u32,
    inventory: (u32, usize),
    /// Inventory: the bag, the accessories, the MacGuffins, each with the number its first slot has
    lists: [((u32, usize), i32); 3],
    /// AllItemListController: character, totalDiscovered, totalMaxxed; Inventory.itemList; ItemList: itemDropped, itemMaxxed
    count: [(u32, usize); 6],
    counted: [u32; 2],
    /// `updateTooltipMessage` of the slots of the Inventory page
    slots: [u32; 3],
}

impl ItemTextFields {
    pub(super) fn resolve(vm: &Vm) -> Option<Self> {
        let f = |t, n| field_ref(vm, t, n);
        let slot = |t| vm.find_method(f(t, "message")?.0, "updateTooltipMessage", 1);
        let character = f("InventoryController", "character")?;
        Some(Self {
            character,
            menu: [f("Character", "menuSwapper")?, f("MenuSwapper", "menuID")?],
            id: f("Equipment", "id")?,
            kind: f("Equipment", "type")?,
            level: f("Equipment", "level")?,
            transform: vm.find_method(character.0, "checkItemTransform", 2)?,
            inventory: f("Character", "inventory")?,
            lists: [(f("Inventory", "inventory")?, 0), (f("Inventory", "accs")?, 10_000), (f("Inventory", "macguffins")?, 1_000_000)],
            count: [
                f("AllItemListController", "character")?,
                f("AllItemListController", "totalDiscovered")?,
                f("AllItemListController", "totalMaxxed")?,
                f("Inventory", "itemList")?,
                f("ItemList", "itemDropped")?,
                f("ItemList", "itemMaxxed")?,
            ],
            counted: ["updateSaveListInfo", "updateDisplay"]
                .map(|n| vm.find_method(f("AllItemListController", "totalMaxxed")?.0, n, 1))
                .into_iter().collect::<Option<Vec<_>>>()?.try_into().ok()?,
            slots: [slot("ItemController")?, slot("LoadoutController")?, slot("LoadoutDisplayController")?],
        })
    }
}

/// `Mathf.Min((float)effectiveBossID / (float)bossRequired, 1f)`: NaN gives 1
fn boss_ratio(boss_id: i32, required: i32) -> f32 {
    let ratio = boss_id as f32 / required as f32;
    if ratio < 1.0 { ratio } else { 1.0 }
}

pub(super) struct TitanChecks {
    pub(super) scope: u32,
    pub(super) character: Rc<Obj>,
    pub(super) enabled: bool,
    pub(super) stats: [Option<f32>; 4],
}

impl Vm {
    pub(super) fn native_equip_spec_bonus(&self, base: usize) -> Option<Value> {
        let f = self.equip_spec_fields.as_ref()?;
        let (this, ty, equip) = (self.slots.get(base)?, self.slots.get(base + 1)?, self.slots.get(base + 2)?);
        let Value::I32(ty) = ty else { return None };
        let character = read_field(this, f.character)?;
        self.equip_spec_value(f, &character, *ty, equip).map(Value::F32)
    }

    /// `InventoryController.specBonus(type)`: sum over the equipped items in the IL's order (weapon, head, chest, legs, boots,
    /// weapon2 x weapon2Factor, accessories). The factor is only evaluated when weapon2 contributes (a zero term stays zero).
    pub(super) fn native_spec_bonus(&mut self, base: usize) -> Option<Value> {
        let Value::I32(ty) = *self.slots.get(base + 1)? else { return None };
        self.equipped_sum(base, |f, boss_id, equip| Self::item_spec(f, boss_id, ty, equip))
    }

    /// `InventoryController.attackBonus()` / `defenseBonus()`: the same sum over the attack or the defense of the items.
    pub(super) fn native_stat_bonus(&mut self, base: usize, attack: bool) -> Option<Value> {
        self.equipped_sum(base, |f, boss_id, equip| {
            let Value::Obj(equip) = equip else { return None };
            if equip.ty != f.boss_required.0 {
                return None;
            }
            let fields = equip.f.try_borrow().ok()?;
            let Value::I32(required) = fields.get(f.boss_required.1)? else { return None };
            let Value::F32(cur) = fields.get(f.stats[usize::from(!attack)].1)? else { return None };
            Some((cur * boss_ratio(boss_id, *required)).floor())
        })
    }

    /// `wishEffect(id)`, `perkEffect(id)`, `quirkEffect(id)`: 1 + level x effect per level, at least 1, and 1 below the
    /// difficulty it asks for. A late save asks for more than 200 of them at every step.
    pub(super) fn level_effect(&self, base: usize) -> Option<Value> {
        let f = self.level_effect_fields.as_ref()?;
        let this = self.slots.get(base)?;
        let Value::I32(id) = *self.slots.get(base + 1)? else { return None };
        let entry = |list: &Value| -> Option<Value> {
            let Value::Obj(list) = list else { return None };
            let list = list.x.try_borrow().ok()?;
            let Ext::List(items) = &*list else { return None };
            items.get(usize::try_from(id).ok()?).cloned()
        };
        let ty = this.as_obj()?.ty;
        let (character, required, effect, level);
        if ty == f.wish[0].0 {
            character = read_field(this, f.wish[0])?;
            let properties = entry(&read_field(this, f.wish[1])?)?;
            (required, effect) = (read_field(&properties, f.wish[5])?, read_field(&properties, f.wish[6])?);
            level = read_field(&entry(&read_field(&read_field(&character, f.wish[2])?, f.wish[3])?)?, f.wish[4])?;
        } else if ty == f.perk[0].0 {
            character = read_field(this, f.perk[0])?;
            (required, effect) = (entry(&read_field(this, f.perk[1])?)?, entry(&read_field(this, f.perk[2])?)?);
            level = entry(&read_field(&read_field(&read_field(&character, f.perk[3])?, f.perk[4])?, f.perk[5])?)?;
        } else {
            character = read_field(this, f.quirk[0])?;
            (required, effect) = (entry(&read_field(this, f.quirk[1])?)?, entry(&read_field(this, f.quirk[2])?)?);
            level = entry(&read_field(&read_field(&character, f.quirk[3])?, f.quirk[4])?)?;
        }
        let Value::I32(difficulty) = read_field(&read_field(&character, f.settings)?, f.difficulty)? else { return None };
        let (Value::I32(required), Value::F32(effect)) = (required, effect) else { return None };
        let level = match level {
            Value::I32(level) => level as f32,
            Value::I64(level) => level as f32,
            _ => return None,
        };
        let value = 1.0 + level * effect;
        Some(Value::F32(if difficulty < required || value < 1.0 { 1.0 } else { value }))
    }

    fn equipped_sum(&mut self, base: usize, item: impl Fn(&EquipSpecFields, i32, &Value) -> Option<f32>) -> Option<Value> {
        let f = *self.equip_spec_fields.as_ref()?;
        let [boss, settings, difficulty] = self.effective_boss_fields?;
        let this = self.slots.get(base)?.clone();
        let character = read_field(&this, f.character)?;
        let inv = read_field(&character, f.inventory)?;
        // The challenge, the disabled flag and the boss number are the same for every item of one call: read them once.
        let no_equipment = read_field(&read_field(&character, f.challenges)?, f.no_equipment)?;
        let Value::I32(in_challenge) = read_field(&no_equipment, f.in_challenge)? else { return None };
        let Value::I32(disabled) = read_field(&inv, f.disabled)? else { return None };
        if in_challenge != 0 || disabled != 0 {
            // every item contributes 0 (weapon2Factor() is a pure formula: 0 x factor stays 0)
            return Some(Value::F32(0.0));
        }
        let Value::I32(boss_id) = read_field(&character, boss)? else { return None };
        let Value::I32(difficulty) = read_field(&read_field(&character, settings)?, difficulty)? else { return None };
        let boss_id = boss_id.wrapping_add(301 * (i32::from(difficulty >= 1) + i32::from(difficulty >= 2)));
        let part = |i: usize| read_field(&inv, f.parts[i]);
        let mut num = item(&f, boss_id, &part(0)?)?;
        for i in 1..5 {
            num += item(&f, boss_id, &part(i)?)?;
        }
        let w2 = item(&f, boss_id, &part(5)?)?;
        let mut term = 0f32;
        if w2 != 0.0 {
            let m = f.weapon2_factor;
            let Value::F32(factor) = self.invoke(m, vec![this]).ok()? else { return None };
            term = w2 * factor;
        }
        num += term;
        let Value::Obj(accs) = part(6)? else { return None };
        let Ext::List(accs) = &*accs.x.try_borrow().ok()? else { return None };
        for acc in accs.iter() {
            num += item(&f, boss_id, acc)?;
        }
        Some(Value::F32(num))
    }

    /// `InventoryController.itemTooltipText(item)`, asked by a slot of the Inventory page while another page is open: the slot
    /// only keeps the text for the pointer, and opening the page writes it again. The one thing the text's code does besides,
    /// marking an item of level 100 as maxed, is done here as the game does it. Asked by the slot's number, an item without
    /// that mark is answered at once; the others go through the game's code, which looks for the item first.
    pub(super) fn unseen_item_text(&mut self, base: usize) -> Option<Value> {
        const INVENTORY: i32 = 4;
        let f = self.item_text_fields?;
        let item = self.slots.get(base + 1)?.clone();
        let by_number = matches!(item, Value::I32(_));
        let slot = self.callstack.iter().rev().nth(usize::from(!by_number))?;
        if !f.slots.contains(slot) {
            return None;
        }
        let this = self.slots.get(base)?.clone();
        let int = |object: &Value, field| if let Value::I32(v) = read_field(object, field)? { Some(v) } else { None };
        let character = read_field(&this, f.character)?;
        if int(&read_field(&character, f.menu[0])?, f.menu[1])? == INVENTORY {
            return None;
        }
        let item = match item {
            Value::I32(number) => {
                let (list, first) = f.lists.into_iter().rev().find(|(_, first)| number >= *first)?;
                let Value::Obj(list) = read_field(&read_field(&character, f.inventory)?, list)? else { return None };
                let list = list.x.try_borrow().ok()?;
                let Ext::List(items) = &*list else { return None };
                items.get((number - first) as usize)?.clone()
            }
            item => item,
        };
        let text = Value::Str("".into());
        let (id, kind, level) = (int(&item, f.id)?, int(&item, f.kind)?, int(&item, f.level)?);
        // the boosts (6..=8), the consumables (10) and the Death Note have a text of their own, without the mark
        if level >= 100 && id != 288 && !matches!(kind, 6..=8 | 10) {
            if by_number {
                return None;
            }
            self.invoke(f.transform, vec![this, item]).ok()?;
        }
        Some(text)
    }

    /// `levelUp` of a basic training away from its page: one level, and one more for each of three bonuses. Every skill at its
    /// cap does it at each update. The level that unlocks the next skill is left to the game.
    pub(super) fn training_level_up(&self, base: usize) -> Option<Value> {
        let this = self.slots.get(base)?;
        let ty = this.as_obj()?.ty;
        let f = self.training_fields.as_ref()?.iter().find(|f| f.character.0 == ty)?;
        let levels = self.level_effect_fields.as_ref()?;
        let Value::I32(id) = read_field(this, f.id)? else { return None };
        let slot = usize::try_from(id).ok()?;
        let character = read_field(this, f.character)?;
        if matches!(read_field(&character, f.menu)?, Value::I32(0)) { return None; }
        let entry = |list: Value, index: usize| -> Option<Value> {
            let Value::Obj(list) = list else { return None };
            let list = list.x.try_borrow().ok()?;
            let (Ext::List(items) | Ext::Arr(items)) = &*list else { return None };
            items.get(index).cloned()
        };
        let perk = entry(read_field(&read_field(&read_field(&character, levels.perk[3])?, levels.perk[4])?, levels.perk[5])?, 15)?;
        let quirk = entry(read_field(&read_field(&character, levels.quirk[3])?, levels.quirk[4])?, 17)?;
        let wish = read_field(&entry(read_field(&read_field(&character, levels.wish[2])?, levels.wish[3])?, 23)?, levels.wish[4])?;
        let (Value::I64(perk), Value::I64(quirk), Value::I32(wish)) = (perk, quirk, wish) else { return None };
        let gained = 1 + i64::from(perk >= 1) + i64::from(quirk >= 1) + i64::from(wish >= 1);
        let training = read_field(&character, f.training)?;
        let (progress, trained) = (read_field(&training, f.progress)?, read_field(&training, f.levels)?);
        let (Value::I64(level), Value::F32(_), Value::I64(total)) = (entry(trained.clone(), slot)?, entry(progress.clone(), slot)?, read_field(&training, f.total)?) else { return None };
        if level >= i64::MAX - 8 || level + gained == (i64::from(id) + 1) * 5000 { return None; }
        for (list, value) in [(progress, Value::F32(0.0)), (trained, Value::I64(level + gained))] {
            let mut list = list.as_obj()?.x.borrow_mut();
            let Ext::Arr(items) = &mut *list else { return None };
            items[slot] = value;
        }
        training.as_obj()?.f.borrow_mut()[f.total.1] = Value::I64(total.wrapping_add(gained));
        Some(Value::Null)
    }

    /// `updateAllWishes` when no wish ends: the wishes at work advance, the others (two hundred of them) are not looked at
    /// one by one. Everything is computed before the first write, so that the game can still do it all itself.
    pub(super) fn advance_wishes(&mut self, base: usize) -> Option<Value> {
        let this = self.slots.get(base)?.clone();
        let f = self.wish_tick_fields.as_ref()?;
        if this.as_obj()?.ty != f.controller { return None; }
        let wishes = read_field(&read_field(&this, f.character)?, f.wishes)?;
        if matches!(read_field(&wishes, f.on)?, Value::I32(0)) { return None; }
        let (speed, max_level, level, progress) = (f.speed, f.max_level, f.level, f.progress);
        let working: Vec<(i32, Rc<Obj>)> = {
            let entries = f.entries(&this)?;
            let entries = entries.x.try_borrow().ok()?;
            let Ext::List(entries) = &*entries else { return None };
            entries.iter().zip(0..).filter(|(wish, _)| !f.unallocated(wish)).map(|(wish, id)| Some((id, wish.as_obj()?.clone()))).collect::<Option<_>>()?
        };
        let mut advanced = Vec::with_capacity(working.len());
        for (id, wish) in working {
            let Value::F32(gain) = self.invoke(speed, [this.clone(), Value::I32(id)]).ok()? else { return None };
            let Value::I64(most) = self.invoke(max_level, [this.clone(), Value::I32(id)]).ok()? else { return None };
            let fields = wish.f.try_borrow().ok()?;
            let (Value::I32(level), Value::F32(progress)) = (fields.get(level)?, fields.get(progress)?) else { return None };
            if !(gain > 0.0) || i64::from(*level) >= most { continue; }
            let next = progress + gain;
            if !(next < 1.0) { return None; }
            drop(fields);
            advanced.push((wish, next));
        }
        for (wish, next) in advanced {
            wish.f.borrow_mut()[progress] = Value::F32(next);
        }
        Some(Value::Null)
    }

    /// `AllItemListController.updateEquipmentBonus`: counts the items found and maxed, then shows the totals with the game's code.
    pub(super) fn count_items(&mut self, base: usize) -> Option<Value> {
        let f = self.item_text_fields?;
        let [character, found, maxed, item_list, dropped, maxxed] = f.count;
        let this = self.slots.get(base)?.clone();
        let lists = read_field(&read_field(&read_field(&this, character)?, f.inventory)?, item_list)?;
        let flags = |field| -> Option<Vec<bool>> {
            let Value::Obj(list) = read_field(&lists, field)? else { return None };
            let list = list.x.try_borrow().ok()?;
            let Ext::List(items) = &*list else { return None };
            items.iter().map(|flag| if let Value::I32(flag) = flag { Some(*flag != 0) } else { None }).collect()
        };
        let (dropped, maxxed) = (flags(dropped)?, flags(maxxed)?);
        let count = |flags: &[bool]| Value::I32(flags.iter().filter(|flag| **flag).count() as i32);
        let totals = [(found, count(&dropped)), (maxed, count(maxxed.get(..dropped.len())?))];
        for ((_, slot), total) in totals {
            this.as_obj()?.f.borrow_mut()[slot] = total;
        }
        for method in f.counted {
            self.invoke(method, vec![this.clone()]).ok()?;
        }
        Some(Value::Null)
    }

    /// One item's share, once the challenge/disabled flags are known to be off (see `equip_spec_value`).
    pub(super) fn item_spec(f: &EquipSpecFields, boss_id: i32, ty: i32, equip: &Value) -> Option<f32> {
        let Value::Obj(equip) = equip else { return None };
        if equip.ty != f.boss_required.0 {
            return None;
        }
        let fields = equip.f.try_borrow().ok()?; // read in place: this runs for every item, many times a step
        let int = |(_, slot): (u32, usize)| if let Value::I32(v) = fields.get(slot)? { Some(*v) } else { None };
        if int(f.spec_type[0])? == 0 {
            return Some(0.0);
        }
        let ratio = boss_ratio(boss_id, int(f.boss_required)?);
        let mut num = 0f32;
        for i in 0..3 {
            if int(f.spec_type[i])? == ty {
                let Value::F32(cur) = fields.get(f.spec_cur[i].1)? else { return None };
                num += (cur * ratio).floor();
            }
        }
        Some(num)
    }

    pub(super) fn equip_spec_value(&self, f: &EquipSpecFields, character: &Value, ty: i32, equip: &Value) -> Option<f32> {
        let [boss, settings, difficulty] = self.effective_boss_fields?;
        let no_equipment = read_field(&read_field(character, f.challenges)?, f.no_equipment)?;
        let Value::I32(in_challenge) = read_field(&no_equipment, f.in_challenge)? else { return None };
        if in_challenge != 0 {
            return Some(0.0);
        }
        let Value::I32(disabled) = read_field(&read_field(character, f.inventory)?, f.disabled)? else { return None };
        if disabled != 0 {
            return Some(0.0);
        }
        let Value::I32(mut boss_id) = read_field(character, boss)? else { return None };
        let Value::I32(difficulty) = read_field(&read_field(character, settings)?, difficulty)? else { return None };
        boss_id = boss_id.wrapping_add(301 * (i32::from(difficulty >= 1) + i32::from(difficulty >= 2)));
        Self::item_spec(f, boss_id, ty, equip)
    }

    pub(super) fn effective_boss_id(&self, base: usize) -> Option<Value> {
        let [boss, settings, difficulty] = self.effective_boss_fields?;
        let character = self.slots.get(base)?;
        let Value::I32(mut boss_id) = read_field(character, boss)? else { return None };
        let settings = read_field(character, settings)?;
        let Value::I32(difficulty) = read_field(&settings, difficulty)? else { return None };
        // Normal is 0, Evil is 1, Sadistic is 2. IL uses wrapping addition.
        boss_id = boss_id.wrapping_add(301 * (i32::from(difficulty >= 1) + i32::from(difficulty >= 2)));
        Some(Value::I32(boss_id))
    }

    pub(super) fn begin_titan_checks(&self, scope: u32, base: usize) -> Option<TitanChecks> {
        let [controller_player, player_settings, setting] = self.titan_check_fields?;
        let character = read_field(self.slots.get(base)?, controller_player)?;
        let settings = read_field(&character, player_settings)?;
        let Value::I32(enabled) = read_field(&settings, setting)? else { return None };
        let Value::Obj(character) = character else { return None };
        Some(TitanChecks { scope, character, enabled: enabled != 0, stats: [None; 4] })
    }

    pub(super) fn is_titan_stat_eligibility(&self, base: usize) -> bool {
        let Some(checks) = &self.titan_checks else { return false };
        let Some(Value::Obj(character)) = self.slots.get(base) else { return false };
        if !Rc::ptr_eq(character, &checks.character) { return false; }
        match self.callstack.as_slice() {
            [.., current] if *current == checks.scope => true,
            [.., parent, current] => *parent == checks.scope && self.prog.methods[*current as usize].guard == 7,
            _ => false,
        }
    }

}
