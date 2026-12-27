# ADR 0022 — Basic Training catch-up with AutoAdvance (browser and console hosts)

## Observation

In the running game, with AutoAdvance bought and ticked, a Basic Training skill that has the level the next one asks for hands it the energy above its own cap. The game's offline catch-up (`Character.trainingOfflineProgress`) gives levels only to the skills that already had energy when the player left. The next skills stay at zero until the return.

At one level per update (50 a second) the last skill opens 25 minutes after a rebirth. A player who leaves before that loses all the levels of the skills not opened yet. A player of the browser version reported it: after 2 h 15 min away, five skills had about 400,000 levels and the last one 3,515, the levels of the 70 seconds since the return.

Measured on a save reset to the start of a rebirth, 1,000 energy on the first skill, caps of 1, 30 minutes:

| | Skill 1 | Skill 2 | Skill 6 |
| --- | --- | --- | --- |
| Game left open | 90,000 | 85,000 | 15,000 |
| Away, the game's catch-up | 90,171 | 3 | 0 |
| Away, this catch-up | 90,171 | 85,171 | 15,171 |

(The away rows include three more seconds of play.)

## Decision

On the hosts that already use ADR 0017 (`live_augment_costs`), the engine answers `trainingOfflineProgress` itself when AutoAdvance is bought and ticked and at least one skill hands energy over during the absence (`clr/src/vm/offline_training.rs`, guard 41). In every other case the game's own catch-up runs. The maintainer approved this departure from the original on 27 December 2026.

- The same setting covers both catch-ups: time away gives what the running game gives. The name `live_augment_costs` stays, since the hosts call it.
- The PC keeps the game's own catch-up.
- The summary text is the game's own.

## Consequences

- Levels match the same time played within a few updates (a skill may start one update earlier or later).
- The energy also moves to the next skills, as it does in the running game.
- Challenges without offline progress still give nothing: the game decides that before this step.
