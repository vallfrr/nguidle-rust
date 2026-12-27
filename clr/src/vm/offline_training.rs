//! Basic Training catch-up with the game's AutoAdvance. Browser and console hosts (`eng.live_augment_costs`, ADR 0022).
//!
//! In the running game a skill that has the level the next one asks for hands it the energy above its own cap
//! (`OffenseTraining.autoAdvance`, `DefenseTraining.autoAdvance`). The game's catch-up (`Character.trainingOfflineProgress`)
//! gives levels only to the skills that had energy when the player left: the next ones stay at zero until the return.
//!
//! This plays the same time with the hand-overs. When none would happen, the game's own catch-up runs.

use super::*;

const TICKS_PER_SECOND: i64 = 50;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Skill {
    level: i64,
    energy: i64,
    cap: i64,
    bar: f32,
}

/// Plays `ticks` updates of the six skills of one side, `per` levels for each full bar. `true` if a skill handed energy over.
fn train(skills: &mut [Skill], mut ticks: i64, per: i64) -> bool {
    let mut moved = false;
    let last = skills.len().saturating_sub(1);
    let unlock = |i: usize| (i as i64 + 1) * 5000;
    while ticks > 0 {
        for i in 0..last {
            let over = skills[i].energy - skills[i].cap;
            if over > 0 && skills[i].level >= unlock(i) {
                skills[i].energy -= over;
                skills[i + 1].energy += over;
                moved = true;
            }
        }
        // A skill with energy to hand over is above its cap: a full bar at each update until it has the level.
        let step = (0..last)
            .filter(|&i| skills[i].energy > skills[i].cap)
            .map(|i| (unlock(i) - skills[i].level + per - 1) / per)
            .fold(ticks, i64::min);
        for skill in skills.iter_mut().filter(|s| s.energy > 0) {
            let rate = skill.energy.min(skill.cap) as f32 / skill.cap as f32;
            let first = (((1.0 - skill.bar) / rate).ceil() as i64).max(1);
            if step < first {
                skill.bar += rate * step as f32;
                continue;
            }
            let period = (1.0 / rate).ceil() as i64;
            skill.level = skill.level.saturating_add((1 + (step - first) / period) * per);
            skill.bar = rate * ((step - first) % period) as f32;
        }
        ticks -= step;
    }
    moved
}

impl Vm {
    /// `Character.trainingOfflineProgress(seconds)` with AutoAdvance. `None` leaves it to the game.
    pub(super) fn offline_training(&mut self, base: usize) -> Option<Value> {
        let character = self.slots.get(base)?.clone();
        let &Value::I32(seconds) = self.slots.get(base + 1)? else { return None };
        let slot = |vm: &Vm, object: &Value, name: &str| {
            vm.types[object.as_obj()?.ty as usize].fields.iter().position(|field| field == name)
        };
        let path = |vm: &Vm, names: &[&str]| {
            names.iter().try_fold(character.clone(), |object, name| {
                let slot = slot(vm, &object, name)?;
                let value = object.as_obj()?.f.try_borrow().ok()?.get(slot).cloned();
                value
            })
        };
        let list = |value: Value| match &*value.as_obj()?.x.try_borrow().ok()? {
            Ext::Arr(items) | Ext::List(items) => Some(items.clone()),
            _ => None,
        };
        if path(self, &["purchases", "hasAutoAdvance"])?.as_i32() == 0 {
            return None;
        }
        let perk = list(path(self, &["adventure", "itopod", "perkLevel"])?)?.get(15)?.as_i64();
        let quirk = list(path(self, &["beastQuest", "quirkLevel"])?)?.get(17)?.as_i64();
        let wish = list(path(self, &["wishes", "wishes"])?)?.get(23)?.clone();
        let wish = read_field(&wish, field_ref(self, "Wish", "level")?)?.as_i64();
        let per = 1 + [perk, quirk, wish].iter().filter(|level| **level >= 1).count() as i64;

        let mut sides = Vec::new();
        let mut moved = false;
        for (kind, controllers, class, toggle) in [
            ("attack", "allOffenseController", "OffenseTraining", "autoAdvanceToggle"),
            ("defense", "allDefenseController", "DefenseTraining", "autoadvanceToggle"),
        ] {
            let trainer = list(path(self, &[controllers, "trains"])?)?.first()?.clone();
            if !crate::unity_api::toggle_is_on(&read_field(&trainer, field_ref(self, class, toggle)?)?) {
                return None;
            }
            let arrays = [format!("_{kind}Training"), format!("_{kind}Energy"), format!("_{kind}BarProgress")];
            let arrays = arrays.iter().map(|name| path(self, &["training", name])).collect::<Option<Vec<_>>>()?;
            let caps = list(path(self, &["training", &format!("_{kind}Caps")])?)?;
            let (levels, energy, bars) = (list(arrays[0].clone())?, list(arrays[1].clone())?, list(arrays[2].clone())?);
            let mut skills = Vec::new();
            for (((level, energy), bar), cap) in levels.iter().zip(&energy).zip(&bars).zip(&caps) {
                let (Value::I64(level), Value::I64(energy), Value::F32(bar), Value::I32(cap)) = (level, energy, bar, cap) else { return None };
                if *cap <= 0 {
                    return None;
                }
                skills.push(Skill { level: *level, energy: *energy, cap: i64::from(*cap), bar: *bar });
            }
            let before = skills.clone();
            moved |= train(&mut skills, i64::from(seconds) * TICKS_PER_SECOND, per);
            sides.push((kind, arrays, before, skills));
        }
        if !moved {
            return None;
        }

        // The summary is the game's own: attack then defense for each skill, with its number format.
        let format = path(self, &["format"])?;
        let training = path(self, &["training"])?;
        let suffix = self.find_method(format.as_obj()?.ty, "suffixFormat", 2)?;
        let mut message = String::new();
        for id in 0..sides[0].3.len() {
            for (kind, _, before, after) in &sides {
                if after.get(id)?.energy <= 0 {
                    continue;
                }
                let gained = (after[id].level - before[id].level) as f64;
                let name = self.find_method(training.as_obj()?.ty, &format!("{kind}Name"), 2)?;
                let gained = self.invoke(suffix, [format.clone(), Value::F64(gained)]).ok()?;
                let name = self.invoke(name, [training.clone(), Value::I32(id as i32)]).ok()?;
                let (gained, name) = (crate::bcl_core::to_string(self, &gained).ok()?, crate::bcl_core::to_string(self, &name).ok()?);
                message.push_str(&format!("\nGained {gained} levels in {name}!"));
            }
        }
        message.push('\n');

        // Everything is worked out: only writes from here.
        let text = slot(self, &character, "message")?;
        let totals = [slot(self, &training, "_totalAttackLevels")?, slot(self, &training, "_totalDefenseLevels")?];
        for ((_, arrays, before, after), total) in sides.iter().zip(totals) {
            let gained: i64 = after.iter().zip(before).map(|(a, b)| a.level - b.level).fold(0, i64::saturating_add);
            let mut fields = training.as_obj()?.f.borrow_mut();
            fields[total] = Value::I64(fields[total].as_i64().saturating_add(gained));
            drop(fields);
            let columns: [fn(&Skill) -> Value; 3] = [|s| Value::I64(s.level), |s| Value::I64(s.energy), |s| Value::F32(s.bar)];
            for (array, column) in arrays.iter().zip(columns) {
                if let Ext::Arr(items) | Ext::List(items) = &mut *array.as_obj()?.x.borrow_mut() {
                    for (item, skill) in items.iter_mut().zip(after) {
                        *item = column(skill);
                    }
                }
            }
        }
        self.set_field(&character, text as u32, Value::str(&message)).ok()?;
        Some(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::{train, Skill};

    fn fresh(energy: i64, cap: i64) -> [Skill; 6] {
        let mut skills = [Skill { level: 0, energy: 0, cap, bar: 0.0 }; 6];
        skills[0].energy = energy;
        skills
    }

    /// The running game, one update after the other.
    fn played(skills: &mut [Skill], ticks: i64, per: i64) {
        for _ in 0..ticks {
            for i in 0..skills.len() {
                let over = skills[i].energy - skills[i].cap;
                if i < 5 && over > 0 && skills[i].level >= (i as i64 + 1) * 5000 {
                    skills[i].energy -= over;
                    skills[i + 1].energy += over;
                }
                skills[i].bar += skills[i].energy.min(skills[i].cap) as f32 / skills[i].cap as f32;
                if skills[i].bar >= 1.0 {
                    skills[i].bar = 0.0;
                    skills[i].level += per;
                }
            }
        }
    }

    #[test]
    fn the_time_away_trains_like_the_running_game() {
        for (energy, cap, per) in [(1000, 1, 1), (1000, 1, 3), (100, 32, 1), (100, 32, 4), (3, 1, 2)] {
            for ticks in [1, 4_999, 5_001, 90_000, 200_000] {
                let (mut away, mut live) = (fresh(energy, cap), fresh(energy, cap));
                train(&mut away, ticks, per);
                played(&mut live, ticks, per);
                for (a, l) in away.iter().zip(&live) {
                    assert!((a.level - l.level).abs() <= 6 * per && a.energy == l.energy, "{energy} {cap} {per} {ticks}: {away:?} {live:?}");
                }
            }
        }
    }

    #[test]
    fn nothing_is_handed_over_without_energy_above_the_cap() {
        let mut skills = fresh(1, 1);
        assert!(!train(&mut skills, 90_000, 1));
        assert_eq!((skills[0].level, skills[1].energy), (90_000, 0));
        assert!(!train(&mut fresh(1000, 1), 4_000, 1), "the player came back before the next skill");
    }
}
