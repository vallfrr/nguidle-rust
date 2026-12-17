# ADR 0021 — Enlarged sprites stay sharp; meters changed by a click do not glide

## Observation

- Players on large windows and phones see the game's art enlarged. The original samples its sprites with Unity's bilinear filter, so an enlarged sprite blurs, which does not suit art drawn pixel by pixel in Paint. Nearest neighbour keeps the pixels but makes uneven pixel widths at non-integer scales.
- Yggdrasil has nine fruit panels for 21 fruits: Page 1, 2 and 3 give the same nine sliders to other fruits (`AllYggdrasil.changePage`). The port's meter motion (render-time gliding between game ticks) made the bar of the previous fruit slide to the new one over up to a second, so the bars looked wrong after every page change.

## Decision

- Sprites are sampled with sharp bilinear (`render::sharp_texel`, the same formula in the PC and browser shaders): each texel is flat, and only the screen pixel on a texel edge blends. At the original size or smaller the sampling is Unity's bilinear, unchanged. The glyph atlas and textures the game marks Point keep their own sampling. The maintainer and the players asked for this look.
- Changes made by a UI event (click, toggle, typed text) are shown at once: `Vm::invoke_event` runs without the motion clock, so `motion::slider_changed` drops the bar's glide. Meters still glide between game ticks.

## Consequences

- At 960 x 600 the captures used for the comparison with the original are unchanged for sprites drawn at their size; an enlarged sprite (an icon stretched by its layout) is now sharp there too.
- A driver without derivatives (`GL_OES_standard_derivatives`) gets the plain bilinear shader.
- `get`, `set` and `call` paths of the developer mode accept list elements (`Character.yggdrasil.fruits[0].seconds`), used to reproduce a growing fruit.
