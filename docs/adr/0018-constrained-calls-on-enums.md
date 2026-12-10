# ADR 0018 — Constrained calls on enums box the value first

## Observation

`constrained. T callvirt Object::ToString` on an enum `T` gives the member name in the original runtime: the CLI dereferences `this` and boxes it as `T`, because an enum does not implement `ToString` itself. The interpreter dropped the constraint and called `ToString` on the bare integer, so the game showed numbers where the original shows names.

The game uses this form in six places: `InventoryController.effectName` and `Equipment.effectName` (item bonuses without their own text: "23" instead of "Respawn", reported by the maintainer on a Stapler and a Triple Flubber), `CardsController.getBonusName` and `getShortBonusName` (card bonuses), `WishesController.difficultyString` ("0 DIFFICULTY WISH" instead of "NORMAL") and `AdventureController.displayEnemyStats` ("Type:" of the enemy). A scan of every constrained call in the game found no other enum target; the generic ones dispose list enumerators.

## Decision

`constrained. T callvirt` with an enum `T` is lowered to `Op::ConstrainedEnum`: the receiver is dereferenced and boxed as `T`, then the call runs as before. Other constrained calls are unchanged.

## Consequences

- Item, card, wish and enemy labels match the original. Values outside an enum still print as numbers, as in the original.
- `enum_labels_use_member_names_through_constrained_calls` (`clr/tests/wish_tick.rs`, needs the game data) checks item bonuses 23, 6 and 1, the Evil wish difficulty and a card bonus name.
