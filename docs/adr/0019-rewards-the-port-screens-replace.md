# ADR 0019 — Rewards behind the screens the port replaces

## Observation

Two rewards of the Steam game were lost in the port (audit of 11 December 2026, checked on the maintainer's save and in the original):

- The game's **Save Game** button calls `OpenFileDialog.startSaveStandalone`, which pays 200 AP once every 23 hours (`dailySaveRewardTime` at 82,800 s or more), even when the player then cancels the file dialog, and shows "You (tried) to manually save your file today! Here's 200 AP as a bribe!". The port opens its own save slots instead, so the reward was never paid: the timer stayed full and the button stayed green.
- **Info 'n Stuff** shows "Thanks for trying out NGU Idle on Steam!" with **Ooh, Free Stuff!** (`InfonStuffController.claimKartPromo`, then `claimSteamPromo` on Steam): 7 free daily spins and two portraits, once. The preparer hid it with the online services, but it needs no network.

## Decision

- A click on the game's Save Game button runs the same rule before the save slots open, with the game's own methods: `PlayerTime.reset`, `Character.addAP(200)` and the tooltip (`save_slots::daily_save_bribe`).
- `ngu-prep` no longer hides `Kart Promo Button`.

## Consequences

- Both rewards match the original. The full-game script checks the AP (`daily save reward`); the free stuff gives 7 spins once on the maintainer's save.
- The Steam data notice, the Discord links and the real-money shops stay hidden: they only point to services the port does not offer.
