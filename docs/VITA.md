# PS Vita port

The Vita runs the player's own game assembly in the shared CIL interpreter, always in [console mode](CONSOLE-MODE.md):
960 x 544, buttons, touch, the scale chosen in Settings (120 % by default). Installation, controls and build are in the
[Vita repository](https://github.com/vallfrr/nguidle-vita). The first month of the port is kept in
[archive/VITA-2026-11.md](archive/VITA-2026-11.md); its figures no longer describe the game.

## Measured

Two consoles, 444/222 MHz, 23 December 2026, engine v0.12.25, scripted scenarios with real button presses. One save has every
feature unlocked and filled, the other is in the middle of the game.

| What | Result |
| --- | --- |
| Speed of the game | 100 to 101 % of real time on the heaviest pages (`speed` scenario, fails under 99 %) |
| One hour of play | 100.0 % of real time on both consoles, 60 pictures a second, memory flat, no error. Freezes of 1.3 to 4.4 s every 15 or 30 minutes, when the game boosts and merges items by itself; mostly removed in v0.12.26 |
| Start | 7.4 s to load the game, then 0.4 s to the first picture (13.5 s and 2.9 s before) |
| Automatic save | holds the game for about 0.1 s; the file is written by another thread |
| Opening a dense page | 0.3 to 0.5 s, of which about 0.16 s is the game's own code building its texts |

The goal of 16.7 ms for every frame is therefore not met when a page opens or a save is taken. Between these moments the
picture stays at 60 a second.

## Checked

- The pages of the game were looked at on the console, on the save with everything unlocked.
- Every control of every page was reached and pressed with the buttons, on the PC with the console's layout.
- Saves made on the Vita are read by the PC, and the other way round.

## Not checked

- A real sleep of more than an hour, then waking up.
- A whole game played by hand with the buttons only.

How to measure: [VITA-60.md](VITA-60.md).
