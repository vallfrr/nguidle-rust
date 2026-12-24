//! Augment catch-up that pays what the running game pays. Browser and console hosts (`eng.live_augment_costs`, ADR 0017).
//!
//! In the running game (`AugmentController.advanceAug`/`advanceUpgrade`) a level is paid when its bar starts, at
//! `getAugCost`/`getUpgradeCost` (base × level, or base × level², times `augDiscount`). Without the gold the bar waits,
//! empty. The game's catch-up (`Character.augmentOfflineProgress`) prices the same time differently:
//! - the discount is left out;
//! - a bar already started is charged again, and a bar that had not started is charged one extra amount;
//! - a bar left part-filled at the end is not paid at all;
//! - when the overcharge is more than the gold, it stops: that augment and every later one get nothing.
//!
//! This replaces it with the same steps and the running game's prices. The game still decides the time part: speed per
//! tick (`getAugProgressPerTick`, slowed by its potion rule) and levels and leftover bar for the time
//! (`scaledLevelGain`). Then every bar that starts is paid in order while the gold lasts. If the gold runs out, the
//! levels already paid finish and the next bar waits, empty, as it would in the running game. The summary text is the
//! game's own ("Gained N levels in X!").

use super::*;

pub(crate) struct AugmentCostFields {
    discount: u32,
    potion_modifier: u32,
    scaled_gain: u32,
    rate: [u32; 2],
    base_cost: [u32; 2],
    augments: (u32, usize),
    entries: (u32, usize),
    energy: [(u32, usize); 2],
    progress: [(u32, usize); 2],
    level: [(u32, usize); 2],
    controllers: (u32, usize),
    controller_list: (u32, usize),
    name: [(u32, usize); 2],
    arbitrary: (u32, usize),
    potion_time: (u32, usize),
    seconds: (u32, usize),
    all_arbitrary: (u32, usize),
    gold: (u32, usize),
    message: (u32, usize),
    levels_added: (u32, usize),
    bar_added: (u32, usize),
}

impl AugmentCostFields {
    pub(crate) fn resolve(vm: &Vm) -> Option<Self> {
        let f = |ty, name| field_ref(vm, ty, name);
        let character = *vm.type_ids.get("Character")?;
        let controller = *vm.type_ids.get("AugmentController")?;
        let arbitrary_controller = *vm.type_ids.get("AllArbitraryController")?;
        Some(Self {
            discount: vm.find_method(character, "augDiscount", 1)?,
            potion_modifier: vm.find_method(arbitrary_controller, "potionModifier", 1)?,
            scaled_gain: vm.find_method(character, "scaledLevelGain", 5)?,
            rate: [
                vm.find_method(controller, "getAugProgressPerTick", 1)?,
                vm.find_method(controller, "getUpgradeProgressPerTick", 1)?,
            ],
            base_cost: [
                vm.find_method(controller, "getBaseAugCost", 1)?,
                vm.find_method(controller, "getBaseUpgradeCost", 1)?,
            ],
            augments: f("Character", "augments")?,
            entries: f("Augmentation", "augs")?,
            energy: [f("Aug", "augEnergy")?, f("Aug", "upgradeEnergy")?],
            progress: [f("Aug", "augProgress")?, f("Aug", "upgradeProgress")?],
            level: [f("Aug", "augLevel")?, f("Aug", "upgradeLevel")?],
            controllers: f("Character", "augmentsController")?,
            controller_list: f("AllAugsController", "augments")?,
            name: [f("AugmentController", "augName")?, f("AugmentController", "upgradeName")?],
            arbitrary: f("Character", "arbitrary")?,
            potion_time: f("Arbitrary", "energyPotion1Time")?,
            seconds: f("PlayerTime", "totalseconds")?,
            all_arbitrary: f("Character", "allArbitrary")?,
            gold: f("Character", "realGold")?,
            message: f("Character", "message")?,
            levels_added: f("Character", "levelsAdded")?,
            bar_added: f("Character", "barProgressAdded")?,
        })
    }
}

/// Gold for the levels after `from` up to `to`, the k-th costing `price × k` (augments) or `price × k²` (upgrades),
/// without the first one when its bar was already started (paid when it started).
pub(crate) fn levels_cost(from: i64, to: i64, price: f64, upgrade: bool, started: bool) -> f64 {
    if to <= from || price <= 0.0 {
        return 0.0;
    }
    let (a, b) = (from as f64, to as f64);
    let sum = |x: f64| if upgrade { x * (x + 1.0) * (2.0 * x + 1.0) / 6.0 } else { x * (x + 1.0) / 2.0 };
    let first = if upgrade { (a + 1.0) * (a + 1.0) } else { a + 1.0 };
    (price * (sum(b) - sum(a) - if started { first } else { 0.0 })).max(0.0)
}

/// What `gold` buys when `gained` levels fit in the time and the bar ends `leftover` filled: the levels completed, the
/// bar that remains, and the gold spent. Each bar is paid when it starts; one already started is paid.
pub(crate) fn catch_up(level: i64, started: bool, gained: i64, leftover: f32, price: f64, upgrade: bool, gold: f64) -> (i64, f32, f64) {
    let starts = gained + i64::from(leftover > 0.0);
    let cost = |n: i64| levels_cost(level, level + n, price, upgrade, started);
    if cost(starts) <= gold {
        return (gained, leftover, cost(starts));
    }
    // The most bars the gold starts (binary search: the cost only grows).
    let (mut low, mut high) = (0, starts);
    while low < high {
        let mid = low + (high - low + 1) / 2;
        if cost(mid) <= gold { low = mid } else { high = mid - 1 }
    }
    (low.min(gained), 0.0, cost(low))
}

fn number(value: Value) -> Option<f64> {
    match value {
        Value::F32(x) => Some(f64::from(x)),
        Value::F64(x) => Some(x),
        Value::I32(x) => Some(f64::from(x)),
        Value::I64(x) => Some(x as f64),
        _ => None,
    }
}

impl Vm {
    /// `Character.augmentOfflineProgress(seconds)` with the running game's prices. `None` leaves it to the game.
    pub(super) fn offline_augments(&mut self, base: usize) -> Option<Value> {
        let fields = self.augment_cost_fields.take()?;
        let result = self.offline_augments_with(&fields, base);
        self.augment_cost_fields = Some(fields);
        result
    }

    fn offline_augments_with(&mut self, f: &AugmentCostFields, base: usize) -> Option<Value> {
        let character = self.slots.get(base)?.clone();
        let seconds = self.slots.get(base + 1)?.clone();
        let Value::Obj(entries) = read_field(&read_field(&character, f.augments)?, f.entries)? else { return None };
        let Value::Obj(controllers) = read_field(&read_field(&character, f.controllers)?, f.controller_list)? else { return None };
        let list = |array: &Rc<Obj>| match &*array.x.borrow() {
            Ext::Arr(items) | Ext::List(items) => Some(items.clone()),
            _ => None,
        };
        let (entries, controllers) = (list(&entries)?, list(&controllers)?);
        let potion = number(read_field(&read_field(&character, f.arbitrary)?, f.potion_time).and_then(|t| read_field(&t, f.seconds))?)? > 0.0;
        let all_arbitrary = read_field(&character, f.all_arbitrary)?;
        let discount = number(self.invoke(f.discount, [character.clone()]).ok()?)?;
        let mut message = String::new();
        for (entry, controller) in entries.iter().zip(controllers.iter()) {
            for part in 0..2 {
                let upgrade = part == 1;
                if !matches!(read_field(entry, f.energy[part])?, Value::I64(e) if e > 0) {
                    continue;
                }
                let mut rate = number(self.invoke(f.rate[part], [controller.clone()]).ok()?)? as f32;
                if potion {
                    rate /= number(self.invoke(f.potion_modifier, [all_arbitrary.clone()]).ok()?)? as f32;
                }
                if rate <= 1e-9 {
                    continue;
                }
                let Value::F32(progress) = read_field(entry, f.progress[part])? else { return None };
                let Value::I64(level) = read_field(entry, f.level[part])? else { return None };
                self.invoke(f.scaled_gain, [character.clone(), Value::F32(progress), Value::F32(rate), seconds.clone(), Value::I64(level)]).ok()?;
                let Value::I64(gained) = read_field(&character, f.levels_added)? else { return None };
                let Value::F32(leftover) = read_field(&character, f.bar_added)? else { return None };
                let price = number(self.invoke(f.base_cost[part], [controller.clone()]).ok()?)? * discount;
                let Value::F64(gold) = read_field(&character, f.gold)? else { return None };
                let (levels, bar, spent) = catch_up(level, progress > 0.0, gained.max(0), leftover, price, upgrade, gold);
                self.set_field(&character, f.gold.1 as u32, Value::F64(gold - spent)).ok()?;
                self.set_field(entry, f.level[part].1 as u32, Value::I64((level + levels).max(0))).ok()?;
                self.set_field(entry, f.progress[part].1 as u32, Value::F32(bar)).ok()?;
                let name = read_field(controller, f.name[part])?;
                let name = crate::bcl_core::to_string(self, &name).ok()?;
                message.push_str(&format!("Gained {levels} levels in {name}!\n"));
            }
        }
        if !message.is_empty() {
            message.push('\n');
        }
        self.set_field(&character, f.message.1 as u32, Value::str(&message)).ok()?;
        self.set_field(&character, f.levels_added.1 as u32, Value::I64(0)).ok()?;
        self.set_field(&character, f.bar_added.1 as u32, Value::F32(0.0)).ok()?;
        Some(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::{catch_up, levels_cost};

    #[test]
    fn levels_cost_what_the_running_game_pays() {
        assert_eq!(levels_cost(0, 3, 10.0, false, false), 60.0); // 10 + 20 + 30
        assert_eq!(levels_cost(0, 3, 10.0, false, true), 50.0); // level 1 already paid
        assert_eq!(levels_cost(2, 4, 5.0, true, false), 125.0); // 5 × 9 + 5 × 16
        assert_eq!(levels_cost(2, 4, 5.0, true, true), 80.0);
        assert_eq!(levels_cost(7, 8, 10.0, false, true), 0.0);
        assert_eq!(levels_cost(4, 4, 10.0, false, false), 0.0);
    }

    #[test]
    fn bars_start_while_the_gold_lasts() {
        // Started bar, 4 levels of time and a fifth bar begun: levels 2..=5 are paid (20 + 30 + 40 + 50).
        assert_eq!(catch_up(0, true, 4, 0.07, 10.0, false, 1e6), (4, 0.07, 140.0));
        // No gold: the started level still finishes, then the next bar waits empty.
        assert_eq!(catch_up(0, true, 4, 0.07, 10.0, false, 0.0), (1, 0.0, 0.0));
        // Gold for two more bars only.
        assert_eq!(catch_up(0, true, 4, 0.07, 10.0, false, 55.0), (3, 0.0, 50.0));
        // Not started and no gold: nothing moves.
        assert_eq!(catch_up(3, false, 2, 0.5, 10.0, false, 5.0), (0, 0.0, 0.0));
        // Time runs out first: the bar keeps its progress and is paid.
        assert_eq!(catch_up(3, false, 0, 0.5, 10.0, false, 100.0), (0, 0.5, 40.0));
    }
}
