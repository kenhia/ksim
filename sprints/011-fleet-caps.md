# 011 — fleet caps, after trying a field that grows

korg proposal 5519, covering work item 5492. December 2026.
Branch `011-field-grows-with-fleets`: named for the first approach, which
was built, measured and then dropped.

## Goal

Sprint 010 found that large fleets are slow in the window because of the
step in a crowded field, not because of drawing. Ken chose to try a field
that grows with the fleets. Watching it run, he preferred the old look and
asked for caps instead.

## What shipped

The field is the size of the canvas, as before. Two caps on fleet size:

- **Soft cap, 6,000 a side.** Up to here both machines hold their display's
  frame rate. Above it the settings show a line saying the battle will drop
  below 60 frames a second and may run slower than real time.
- **Hard cap, 20,000 a side.** The fleet-size sliders stop here; they used
  to go to 50,000. `ksim --fleet N` is a timing tool and is not capped.

## What was tried first

The field grew once the fleets passed a set crowding, drawn scaled down,
with darts held at 60% of full size or more. It worked as a speed-up:

| Machine | Fleet a side | Canvas field | Grown, 300 a drone | Grown, 562 a drone |
|---|---|---|---|---|
| cleo | 12,000 | 98 fps | 100 fps | 100 fps |
| cleo | 25,000 | 26 fps | 69 fps | 77 fps |
| komarchy | 12,000 | 47 fps | 55 fps | 60 fps |

(Frame rates over 30 to 45 seconds, so they cover the melee. "A drone" is
square world units of field per drone.)

Ken's verdict on 2026-12-18, watching the runs: the smaller drones lose
something, and the battle looks slower. The second point is real. Drones
cover the same distance a second in the world, but a field three and a half
times as wide is drawn at under a third the scale, so they cross the screen
at under a third the speed, and the fleets take longer to meet.

The code for it is in this branch's history (commits `35eb88f` and `a7dd0fa`, kept on
the remote branch) and is not on main after the squash. If it comes
back, it wants zoom and pan with it.

## What the caps are based on

Canvas-sized field, `ksim --fleet N --exit-after 30`:

| Machine | Fleet a side | fps | Step | Battle time kept |
|---|---|---|---|---|
| cleo | 8,000 | 100 | 2.5 ms | all |
| cleo | 12,000 | 98 | up to 7.7 ms | all |
| cleo | 20,000 | 50 | 9 to 17 ms | 74% |
| cleo | 25,000 | 26 | 22 ms and up | 44% |
| komarchy | 6,000 | 60 | 1 to 5 ms | all |
| komarchy | 12,000 | 47 | up to 20 ms | 82% |
| komarchy | 20,000 | 24 | 31 ms | 40% |

So 6,000 a side is the most that holds the display rate on both machines,
and 20,000 is where the faster machine still gives a battle worth watching.
On komarchy the hard cap is slow; that is what the warning is for.

## Decisions

- **Caps, not a growing field**: Ken's, 2026-12-18.
- **The cap values are mine**, from the table above. They are two constants
  (`SOFT_CAP`, `HARD_CAP` in `flock_scene.rs`) and easy to change.
- **One pair of caps for both machines.** A cap measured on the machine at
  run time would be more exact and was not worth the machinery.
- **The command line is not capped**, so timing runs at 50,000 a side can
  still be compared with earlier sprints.

## Checks

`just check` passes on cleo and komarchy: 69 tests (47 + 3 + 19). The caps
add no test; a compile-time check keeps the launch fleet under the soft cap
and the soft cap under the hard one. Nothing in `ksim-flock` changed, so
the reference checksums stand.

A saved frame of the settings at 8,000 a side shows the warning line under
the sliders.

## Follow-ups

Making large fleets genuinely faster is still open as an idea, not as a
work item: a faster neighbour search, or the step on its own thread. Neither
is planned. Otherwise unchanged: pathfinding and mazes (korg 5507, proposal
5513), moving barriers (korg 5508, proposal 5514).
