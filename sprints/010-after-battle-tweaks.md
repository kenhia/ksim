# 010 — after-battle tweaks and a frame breakdown

korg proposal 5512, covering work items 5515 and 5516. December 2026.
Branch `010-gpu-tracers-and-explosions`: the name is what the sprint set out
to do, not what it did.

## Goal

The sprint started as "draw tracers and explosions on the GPU" (work item
5492), on the belief that building them on the CPU each frame was what held
large fleets back. Ken added two small tweaks to do first. The sprint
measured before building, the belief turned out wrong, and it shipped as the
tweaks plus the measurement.

## What shipped

**Winners gather in the middle** (5515). After a battle the surviving fleet
used to fly to the upper left corner. A fleet's centre was its position sum
divided by its count, so a fleet with nobody left had its centre at (0, 0),
and the winners kept advancing on it while the result was shown. An empty
fleet's centre is now the middle of the field. Headless battles stop when
the battle is decided, so no result changes.

**Results stay up 12 seconds** (5516), was 6. `R` still starts the next
battle at once.

**A frame breakdown.** An unattended run (`--exit-after`) now prints a second
line saying where a frame's time went: stepping the simulation, building the
picture (the scene's draw calls), and the rest, which is egui, the GPU and
waiting for the display.

## The measurement

`ksim --fleet N --exit-after 12` on both machines, then the same with
tracers and explosions switched off entirely by a temporary switch (not
committed):

| Machine | Fleet a side | fps | Frame | Stepping | Building | Drawing and waiting | fps, effects off |
|---|---|---|---|---|---|---|---|
| cleo | 6,000 | 99 | 10.1 ms | 2.8 | 0.2 | 7.0 | 99 |
| cleo | 12,000 | 76 | 13.2 ms | 9.8 | 0.6 | 2.8 | 81 |
| komarchy | 6,000 | 60 | 16.7 ms | 4.8 | 0.2 | 11.7 | 60 |
| komarchy | 12,000 | 37 | 27.1 ms | 16.3 | 0.4 | 10.4 | 36 |

- Removing the effects changes nothing on komarchy and gains 5 fps on cleo.
  Moving them to the GPU could not do better than removing them.
- At 6,000 a side both machines sit at the display's refresh rate (100 Hz
  and 60 Hz); the large "drawing and waiting" there is the wait.
- At 12,000 a side the step is the larger part of the frame. A window-sized
  field is far more crowded than the headless reference field: a step takes
  7.7 ms on cleo and 20 ms on komarchy, against about 2.5 ms for 6,000 a
  side headless. On komarchy the battle then runs slower than real time.
- cleo already holds more than 60 fps at 12,000 a side, which was work item
  5492's own target.
- Not known: what komarchy's 10 ms of drawing and waiting at 12,000 a side
  is made of. It includes waiting for the next refresh after a frame that
  overran, and may include the integrated GPU's fill rate for 24,000 darts.

## Decisions

- **The GPU effects were not built.** Ken's call on 2026-12-18, on the
  measurement above: ship the tweaks.
- **Work item 5492 was released from this sprint and re-scoped** to the real
  limit, the step in a crowded field. It needs Ken's choice of direction
  before any work: a field that grows with the fleets, a faster neighbour
  search, or the step on its own thread. The options are written on the item.
- **The frame breakdown stays**, since the next performance sprint needs it.

## Checks

`just check` passes on cleo and komarchy: 69 tests (47 + 3 + 19).

New test: `the_winners_gather_in_the_middle_once_the_battle_is_over` steps a
decided battle on for ten seconds and checks the survivors are near the
middle.

Reference checksums are unchanged (four re-run: open field at 100 v 300 and
at 6,000 a side, the flow at 6,000, the pinwheel with rocks).

In the window on cleo, a 400-a-side battle run at four times speed was
saved eight seconds after it ended: the 45 survivors are circling the
middle of the field with the result still showing.

## Follow-ups

Large fleets in the window are limited by the step (korg 5492, re-scoped;
needs Ken's direction). Otherwise unchanged: pathfinding and mazes (korg
5507, proposal 5513), moving barriers (korg 5508, proposal 5514).
