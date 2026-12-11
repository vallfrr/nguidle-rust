# ADR 0020 — Text lines placed like Unity's

## Observation

The 58 menus of the original (window 960 x 600, `OfflineProbe.cs` with `NGU_OFFLINE_PROBE_SHOTS`) and of the port, on the same late save, differed in text placement:

- Sellout Shop titles end with a new line: the original centres the empty last line too, so they sit half a line higher.
- With vertical Truncate, the original aligns only the lines it keeps: "Toggle." wraps its dot to a line that does not fit, and "Toggle" stays on the header line. A line is kept when its letters fit (font size), not its whole line height: the three Gold Diggers GPS lines stay.
- Line heights are whole pixels in the original (FreeType), 16 pixels for Stat Breakdowns where the port used 15.9 and drifted 4 pixels over 26 lines. The baseline uses a whole-pixel ascent.
- A space that ends a line in the text itself counts for right alignment ("Modifier: " keeps its gap before "x"); only the space where a line wraps is dropped.

## Decision

`Renderer::layout_text` follows these four rules.

## Consequences

- The pixels that differ from the original over the 58 menus fell from 1,592,783 to 1,434,716; no menu got worse by more than one pixel row of titles.
- Left: "0 / 1 Mayo Generators Running" wraps in the original and fits here (192 of 195 pixels); some titles are one pixel apart. The original's own wrapping changes with the window size (at 1440 x 900 it cuts "Advance Energy"); the port lays text out at 960 x 600 for every window.
