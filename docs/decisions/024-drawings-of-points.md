# The processor makes the drawings of points

Decided on 2026-12-31.

## Context

The mark, the banners, the gauges and some transitions are drawings of points. Each point must be on a whole pixel of the
screen. The toolkit draws quads, texts and pictures. It takes no shader of the app, and it cannot keep the picture of a page
that is on the screen.

## Decision

- A drawing makes a small picture on the processor, for example 268 by 84 points for a banner. The graphics card shows it.
- A new picture goes to the graphics card only if a point changed. The old one is dropped at once.
- Each drawing has its own view. A step of its motion renders this view and the views around it. A page beside it that is
  in the cache does not render.
- The scenes of the banners are loops of pictures made in advance, five files of 140 to 510 KB. The app opens only the
  scenes that are on the screen, and the banners of one scene share it.
- A transition between two pages covers the old page with points in the color of the page. Then the points leave the new one.

## Options

| Option | Advantage | Limit |
|---|---|---|
| A picture made on the processor | One code for the three systems | The views around the drawing render at each step |
| A texture that the graphics card changes in place | No render at all | The toolkit gives it to a renderer only, so each system needs its own code |
| Squares that the graphics card animates | No render at all | No phase, so a wave cannot cross them |

## Consequences

- A drawing that moves draws 60 times per second and not 144, because each picture takes time of the processor.
- A scene uses 5 to 11 MB of memory while a banner shows it.
- A new drawing needs no change of the toolkit.
