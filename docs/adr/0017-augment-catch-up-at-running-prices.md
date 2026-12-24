# ADR 0017 — Augment catch-up at the running game's prices (browser and console hosts)

## Observation

In the running game an augment or upgrade level is paid when its bar starts (`AugmentController.advanceAug` and `advanceUpgrade`: `getAugCost` = base × level, `getUpgradeCost` = base × level², both times `augDiscount`). Without the gold, the bar waits, empty.

The game's offline catch-up (`Character.augmentOfflineProgress`, run when a save is opened and, through ADR 0016, after time away) prices the same time differently:

- the discount is left out;
- a bar already started is charged again, and a bar that had not started is charged one extra amount;
- a bar left part-filled at the end is not paid at all;
- when its own overcharge is more than the gold, it returns: that augment and every later one get nothing.

Measured on a maintainer save (boss 23, augment level 0 with a started bar): with 1,000,000 gold, an hour of play leaves 860,000 gold, level 4 and a bar at 0.07; the catch-up leaves 900,000 gold and the same levels, so one level is free. With 25,000 gold, an hour of play reaches level 2 and keeps 5,000 gold; the catch-up does nothing at all. In the browser that second case looked like an augment that never moves while the tab was away.

## Decision

On the browser host (`Session::set_live_augment_costs(true)`), the engine answers `augmentOfflineProgress` itself (`clr/src/vm/offline_augments.rs`). The maintainer authorised this departure from the original for the web version only on 10 December 2026.

- The time part stays the game's: speed per tick (`getAugProgressPerTick`/`getUpgradeProgressPerTick`, divided by `potionModifier` under the game's potion rule) and the levels and leftover bar for the time (`scaledLevelGain`).
- Every bar that starts is paid in order, at the running game's price, while the gold lasts; a started bar is already paid. If the gold runs out, the paid levels finish and the next bar waits, empty.
- Augments are handled in the game's order and none stops the others.
- The summary text is the game's own ("Gained N levels in X!").
- Every other host keeps the game's own catch-up.

On 24 December 2026 the maintainer extended it to the console: `ngu_init` turns it on. The PC keeps the game's own catch-up.

## Consequences

- The two cases above give exactly what an hour of play gives (gold, levels; the bar within 0.001).
- Augment targets (`hitAugmentTarget`, which moves energy to the next augment) are ignored by the catch-up, as in the game.
- The script step `live_augment_costs,1` switches it on in `clr play` for comparisons.
