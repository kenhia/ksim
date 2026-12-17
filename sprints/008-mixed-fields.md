# 008 — mixed fields

korg proposal 5509, covering work item 5506. December 2026.

## Goal

Let a battle have barriers together with rocks or an asteroid flow, and let
the Random default produce such fields. Ken's rule: both affect the drones,
and the barriers and the rocks do not affect each other.

## What shipped

**Rocks and bars on one field.** A field with barriers no longer drops its
rocks and its flow. Drones steer round both, are pushed out of both, and
have their shots blocked by both. Rocks and stream rocks pass through bars
as if the bars were not there, and may start on top of one.

**Two pickers.** The single field picker is gone. "Rocks" chooses None,
Rocks, Asteroid flow or Random; "barriers" chooses None, Bar, Two bars,
Pinwheel or Random. The "at the start" slider is unchanged.

**Random odds.** Rocks draw evenly among none, rocks and a flow. Barriers
draw none half the time, otherwise one of the three layouts. Of every six
battles, then: one is open, two have rocks only, one has barriers only and
two have both. A test counts this over 6,000 seeds.

**Drawing.** Bars are drawn over rocks, so a wall stays readable while a
rock drifts through it.

**Command line.** `ksim-run battle` already took `--rocks`, `--flow 1` and
`--barriers NAME`; they now combine. `ksim --fleet N` gained `--rocks N`
and combines the three the same way.

## Decisions

- **Two pickers and the odds above** are Ken's, from planning on 2026-12-17
  (comment on work item 5506).
- **The bar wins.** A rock drifting through a bar can press a drone against
  it. Bars push drones out after rocks do, so the drone ends up outside the
  bar and may be inside the rock for a moment. Nothing new was written for
  this; the order was already so, and there is now a test and a comment
  saying it is on purpose.
- **Each random pick stays its own seeded draw**, so a battle still replays
  from its seed. Barriers use two draws: whether, then which.
- **The window's `Field` type is gone**, replaced by `Rocks` and `Bars`, one
  per picker. `FlockScene::new` takes a `Reference` (rocks, flow, barriers)
  for the fixed `--fleet` battle instead of two loose arguments.

## Checks

`just check` passes on cleo and komarchy: 66 tests (44 + 3 + 19).

New tests: rocks follow exactly the same paths with and without bars (and do
cross them); a rock driven through a bar never leaves a drone inside it;
mixed fields are fought out with no drone in a bar and the same result on
one thread and five; mirror matches on mixed fields favour neither side; the
random shares; a layout asked for arrives with or without rocks.

The eight reference checksums from earlier sprints are unchanged. Two new
ones, equal on both machines and at one thread:

| Battle | Checksum |
|---|---|
| `--seed 7 --barriers pinwheel --rocks 8 --size 1700x1000 --per-side 1500` | `d6004f62c235328e` |
| `--seed 5 --barriers two-bars --rocks 4 --flow 1 --size 2998x2248 --per-side 6000` | `b9a8ac5c4050b97c` |

Step time for those two: 0.49 ms and 3.08 ms on cleo, 0.56 ms and 3.30 ms on
komarchy. The larger one is two bars alone (2.64 ms on cleo) plus the flow.

In the window, `--fleet 1500 --barriers pinwheel --rocks 8` runs at 100 fps
on cleo and 60 fps on komarchy. A saved frame shows rocks lying under the
walls and drones flowing round both.

## Follow-ups

Ken, watching this build: drones can line up against a wall facing an enemy
across it and stay there, and with few survivors that stalls the battle until
the time limit (korg 5510). The steering dates from sprint 007. The likely
cure is a small pathfinder that a drone consults only when a bar lies between
it and what it is chasing (noted on korg 5507).

Still open from before: moving barriers (korg 5508), drawing performance
(korg 5492).
