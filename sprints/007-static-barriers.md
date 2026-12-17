# 007 — static barriers

korg proposal 5502, covering work item 5499. December 2026. The last of the
three rocks sprints from the exploration in korg 5488.

## Goal

Obstacles that look built and stand still: straight bars that are solid and
block shots, in a few fixed layouts including Ken's pinwheel sketch.

## What shipped

**Bars.** A bar is a rectangle with its sides along the axes. It is solid, it
blocks line of fire, and it never moves. Its thickness is 4% of the field's
shorter side, so it reads as a wall on any field.

**Three layouts**, each its own image under a half turn of the field:

- **Bar**: one bar down the middle, 40% of the field's height.
- **Two bars**: two upright bars, staggered, leaving a crooked way through.
- **Pinwheel**: two L shapes turned about the centre, from Ken's sketch.

**How drones deal with a wall.** There is no pathfinding. A drone within 28
units of a bar steers away from it, and one flying into a bar also turns
along it. It keeps the way it is already going if it has one; head-on, it
makes for the nearer end. An end that runs into another bar (the corner of an
L) is not a way round, so it takes the other end.

**Settings.** "Barriers" joins the field picker, so Random now picks from
four. A second picker chooses the layout, or Random. A field with barriers
has no rocks and no flow.

**Command line.** `ksim-run battle --barriers pinwheel` and
`ksim --fleet N --barriers pinwheel`; the names are `bar`, `two-bars` and
`pinwheel`.

## Decisions

- **Barrier fields carry no rocks.** The work item left this open and said
  the simplest answer was no. Rocks would need to bounce off bars, and a flow
  would need to get round them. `Config` ignores `rocks` and `flow` when
  `barriers` is set.
- **A second picker for the layout**, not a random layout only. It lets one
  layout be watched over and over, which is how to judge it.
- **Corners are known to the layout, not found by the drones.** Each bar
  records which of its ends are free. That is a fact about the layout worked
  out once, not pathfinding, and it is what stops drones pouring into the
  inside corner of an L.

## The finding the work item asked for: do drones pile up?

No. With 1,500 a side on a 1700×1000 field, the share of drones touching a
bar at any moment was:

| Layout   | Average | Worst moment |
|----------|---------|--------------|
| Bar      | 2.6%    | 4.3%         |
| Two bars | 0.1%    | 1.3%         |
| Pinwheel | 0.2%    | 2.0%         |

Battles among barriers are decided in about the time open battles are (12 to
29 seconds in the small test fields). The single bar scores highest because
it stands exactly where the two fleets meet. There is a test that fails if
the average passes 5% or the worst moment 20%.

This says nothing about mazes or rooms. These three layouts have no dead
ends; a layout that has them will trap drones, and that needs pathfinding.

## Checks

- `just check` passes on cleo and komarchy: 61 tests (40 + 3 + 18). Eleven
  are new: the layouts' half-turn symmetry, the pinwheel's closed corners,
  line of fire through a bar, no drone ever inside a bar, no pile-up, thread
  count, mirror matches with each layout, and the window's choices.
- Battles without barriers are unchanged: checksums `8c2c18c7abb77741`,
  `ea25c485738c6456`, `ba2d9e8c2237322c` and, with a flow, `91bb3e7a7cc8eca6`.
- Barrier checksums, the same at 1 and all threads:
  `--seed 7 --barriers pinwheel --size 1700x1000 --per-side 1500` is
  `fe560847560f438c`; `--seed 5 --barriers two-bars --size 2998x2248
  --per-side 6000` is `c85b3b5e0862531b`.
- Both checksums are the same on komarchy.
- Time per step among barriers: cleo 0.70 ms at 1,500 a side and 2.58 ms at
  6,000 a side; komarchy 0.70 ms and 2.73 ms.
- In the window, `ksim --fleet 1500 --barriers pinwheel` for 12 seconds: cleo
  100 fps, komarchy 60 fps, the displays' own limits.


## Follow-ups

- Filed after Ken watched it: mixed fields, barriers with rocks or a flow
  (korg 5506); pathfinding, then mazes and a room with doors (korg 5507);
  moving barriers, doors that open and close (korg 5508).
