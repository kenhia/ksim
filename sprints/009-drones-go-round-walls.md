# 009 — drones go round walls

korg proposal 5511, covering work item 5510. December 2026.

## Goal

Stop drones pinning against a bar and stalling a battle. Ken saw both forms
in sprint 008: a column of drones held against a wall with the enemy on the
other side, and a pinwheel battle where the winning fleet milled in the
middle while a few survivors sat out of sight. He asked for a cheap tweak
now, with real pathfinding left for later (korg 5507).

## What shipped

Two rules in `Flock::act`, both active only on a field with barriers.

**Way round.** When a bar lies between a drone and what it is heading for,
the drone heads for a point just past the bar's free end instead: on the
bar's centre line, one and a half margins beyond the end. Of two free ends
it takes the one that makes the shorter trip; a closed end (a pinwheel
corner) is never chosen. `Flock::way_round` uses the same `crosses` check
that already blocks shots. It applies to the attack aim and to the advance a
drone makes when it has nothing in sight.

**Beacon.** Once the enemy is in its last stand, drones with nothing in
sight head for a real surviving enemy rather than the enemy centre, which
for a few scattered survivors is often empty ground behind a wall. Each step
finds one beacon per fleet: the living drone nearest the other fleet's
centre. It is found in the serial part of the step, in drone order, so the
thread count cannot change it.

The slide rule from sprint 007 is unchanged. It still does the close-in work
of turning a drone along a wall; the new rules give it somewhere to go.

## Decisions

- **Cheap tweak now, pathfinding later** is Ken's (2026-12-17, comment on
  work item 5510). The two rules look at one bar at a time, so a layout with
  dead ends would still trap drones. None of the three layouts has one.
- **Barrier fields only.** The beacon would also help on open fields and
  among rocks, but applying it there would change every battle's result for
  a problem nobody has seen there. With no bars, no beacon is looked for.
- **The experiment's switch is gone.** Planning used a temporary on/off
  switch to compare before and after. The shipped code has no switch.

## Checks

`just check` passes on cleo and komarchy: 68 tests (46 + 3 + 19).

New tests:

- `a_blocked_drone_heads_for_the_nearer_free_end`: a clear line needs no
  detour; a blocked one is sent past the nearer end, the same from either
  side; no pinwheel bar ever sends a drone to its closed end.
- `battles_among_barriers_never_stall`: 54 battles over the three layouts,
  even and five-to-one fleets, with and without rocks. None may go 12 s
  without a kill, reach the time limit, or average 1% of drones touching a
  wall. Measured: longest lull 10.2 s, touching 0.01% to 0.45%. With both
  rules switched off the same test fails at once (1.57% touching on the
  single bar).

The earlier barrier tests pass unchanged with the rules on: mirror matches
among barriers and on mixed fields favour neither side, and results do not
depend on the thread count.

Planning measured 270 larger battles before and after: battles with over
10 s of no kills went from 5 to 0, the longest such stretch from 94 s to
8 s, and battles ended 10 to 20% sooner.

**Checksums.** The six reference battles without barriers are unchanged.
The four with barriers changed, as expected; the new values are equal on
both machines and at one thread:

| Battle | Was | Now |
|---|---|---|
| `--seed 7 --barriers pinwheel --size 1700x1000 --per-side 1500` | `fe560847560f438c` | `4b82a20826d3af1f` |
| `--seed 5 --barriers two-bars --size 2998x2248 --per-side 6000` | `c85b3b5e0862531b` | `f3f589190ac767fd` |
| `--seed 7 --barriers pinwheel --rocks 8 --size 1700x1000 --per-side 1500` | `d6004f62c235328e` | `0dd60a7bdd0324de` |
| `--seed 5 --barriers two-bars --rocks 4 --flow 1 --size 2998x2248 --per-side 6000` | `b9a8ac5c4050b97c` | `eaf529d3e2f03553` |

**Step time.** The pinwheel with rocks at 1,500 a side went from 0.48 ms to
0.85 ms a step on cleo (1.01 ms on komarchy). Most of that is the battle
itself changing: it used to run 7,000 steps with a long thin tail, and now
ends in 2,200 steps of dense fighting, so the whole battle takes 1.9 s
instead of 3.3 s. Two bars at 6,000 a side is level: 2.67 ms before, 2.55 ms
after. All of it is far inside a 60 fps frame.

**Window.** `ksim --fleet 1500 --barriers pinwheel --rocks 8` runs at
100 fps on cleo and 60 fps on komarchy. The saved frame shows the fleets
meeting inside the pinwheel within eleven seconds. Drones in a close fight
are still pressed along the walls of the pocket; they are fighting there,
not waiting.

## Follow-ups

None new. Still open: pathfinding for mazes and rooms (korg 5507, proposal
5513), moving barriers (korg 5508, proposal 5514), drawing performance
(korg 5492, proposal 5512).
