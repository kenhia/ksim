# 013 — doors that open and shut

korg proposal 5514, covering work item 5508. December 2026.
Branch `013-moving-barriers`.

## Goal

Until now a barrier never moved. This sprint adds the first that does: a
door across a doorway, which shuts and opens again through the battle.
Ken's answers to the design questions (2026-12-18) set the shape: doors
run on a timer only, all the doors of a layout share that timer, a door
slides shut over about a second and pushes drones aside without harming
them, and a fleet that is cut off gathers at the door on its way.

## What shipped

- **Doors among rooms and in a maze.** Among rooms every doorway has a
  door, so when they shut each room is sealed. In a maze about a third of
  the open ways between cells get one, and always at least one. The three
  fixed layouts have no doorways and so no doors.
- **One timer for all the doors of a battle**, drawn from the seed: open
  for 9 to 15 seconds, shut for 5 to 8, round and round. A battle always
  starts with the doors open and they stay open for at least half of the
  first open spell. The timer is a function of the seed and the step
  number and of nothing that happens in the battle.
- **A door slides.** It comes out of one end of its doorway and crosses
  it in 60 steps, one second. Where a way through the maze meets the edge
  of the field, the door comes in from beyond the edge.
- **A door is an ordinary bar while it is there.** It is solid and blocks
  shots, as far across the doorway as it has got.
- **Nobody is shut in a door.** After the door moves each step, any drone
  it now overlaps is put out to whichever side of the door is nearer.
- **Routes for both states.** The grid of open and closed cells is worked
  out twice when the battle is set up: doors open, doors shut. Drones use
  the shut one from the moment the doors start to close until the moment
  they start to open, and both fleets' distances are refreshed at once
  when that changes.
- **A fleet that is cut off goes to the door.** When the doors are shut
  and a fleet has a drone with no way to any enemy, a third set of
  distances is worked out for that fleet: the ones there would be were
  the doors open. A cut-off drone follows those, which brings it to the
  door on its way, and it waits there until the door opens.
- **In the window.** A door is drawn in amber over the walls. An open
  doorway that has a door shows a faint outline. For a second before the
  doors move they flash: the outline before they shut, the door itself
  before it opens. The settings have a "Doors / No doors" picker beside
  the symmetry picker; left to chance, half the battles among rooms or in
  a maze have doors.
- **On the command line.** `--doors` on `ksim` (with `--fleet`) and
  `--doors 1` on `ksim-run battle`, which also prints the timer.
- **The checksum covers the doors**: how far shut they are goes into it.
  A battle without doors hashes as it always did.

## Decisions

- **Doors are a choice, off unless asked for.** `Config.doors` is false
  by default, so every earlier battle and checksum is unchanged. The
  proposal did not say whether doors are always present; an option keeps
  the plain rooms and maze, and the reference battles, as they were.
- **Even draws stay even.** In an even draw a door and its half-turn twin
  are picked together and slide from opposite ends, so the doors are
  their own image under a half turn at every moment. A way through the
  maze that is its own twin gets no door, because a door slides from one
  end and could not be even. There is a test, and a mirror-match test.
- **A closing door puts drones out sideways, never along itself.** The
  first version used the ordinary push to the nearest face. A drone ahead
  of the door's leading edge was then swept along the doorway into the
  corner where the door meets the walls, and in a maze it could end up
  inside a bar. The proposal's wording, "pushed to whichever side is
  nearer", is what was built in the end.
- **The third set of distances is only worked out when needed.** The
  proposal said routes are worked out twice. The two grids are; but a
  cut-off fleet also needs distances through the shut doors, and filling
  those for every fleet on every refresh cost about a tenth of the step
  at 6,000 a side. Now they are filled only for a fleet that has a drone
  cut off.
- **Left out, as agreed:** doors that react to fleets. Also left out:
  bars that slide about rather than close a doorway, which the work item
  mentioned. Neither is filed.

## Checks

`just check` passes on cleo and on komarchy: 95 tests (71 in `ksim-flock`,
3 in `ksim-run`, 21 in `ksim`), up from 83.

New tests cover: the timer and its warning; even draws staying even all
the way shut; a door sliding from one end and lapping into the walls;
shut doors sealing the rooms; a cut-off drone being sent to the door and
not through it; battles with doors fought to a finish with no drone ever
inside a wall or a door; the same result at 1, 4 and 7 threads; mirror
matches; drones lined up in the doorways as the doors close; a fleet shut
in its room waiting at the door; and half of random room and maze battles
having doors.

Mirror matches with doors, same doctrine both sides, 24 seeds, left
against right: rooms 9–15, maze 16–8. Both are inside the test's range of
5 to 19; the maze figure moved from 12–12 to 16–8 with one change to the
push, so it is noise at this sample size and not a lean.

Reference battles, `ksim-run battle` with the options shown. Each checksum
is the same on cleo and komarchy. Milliseconds per step, headless.

| Options | Checksum | cleo | komarchy |
|---|---|---|---|
| `--seed 7 --barriers rooms --doors 1 --size 1700x1000 --per-side 1500` | `977a2551d8b0884a` | 0.70 | 0.95 |
| `--seed 7 --barriers maze --doors 1 --size 1700x1000 --per-side 1500` | `d05d52d8e057ae47` | 0.75 | 1.03 |
| `--seed 7 --barriers maze --doors 1 --lopsided 1 --rocks 6 --size 1700x1000 --per-side 1500` | `466f594347c3a537` | 0.98 | 1.44 |
| `--seed 5 --barriers maze --doors 1 --size 2998x2248 --per-side 6000` | `5962e1ef87388a31` | 3.26 | 4.49 |
| `--seed 5 --barriers rooms --doors 1 --lopsided 1 --size 2998x2248 --per-side 6000` | `d1945696f4d83f44` | 2.59 | 3.73 |

The checksums from sprint 012, without doors, are unchanged: rooms seed 7
`1c0a0e2cb7499875`, maze seed 7 `551b6579054b4c4f`, maze seed 5 at 6,000
`79c8860cc288a179`, two bars seed 5 at 6,000 `ec9ad5d54ffc17b4`.

In the window, 19 seconds each, 6,000 a side:

| Machine | Battle | Frames a second | ms per step |
|---|---|---|---|
| cleo | maze with doors | 100 | 3.98 |
| komarchy | maze with doors | 59 | 4.37 |
| komarchy | maze, no doors | 60 | 4.06 |
| komarchy | rooms with doors | 57 | 3.45 |
| komarchy | rooms, no doors | 57 | 3.34 |

So doors cost about one frame a second on komarchy at the soft cap. Rooms
at 6,000 a side run at 57 there with or without doors: sprint 012 timed
the maze at that size on komarchy and not the rooms, so its line that the
soft cap holds the display rate among the new layouts was a little too
broad. The fleets start packed into their rooms, which is the crowded
case sprint 010 found to be the limit.

## Follow-ups

- Whether to lower the soft cap, or leave it and accept 57 frames a second
  among rooms on komarchy at 6,000 a side. Not filed: it is a three-frame
  shortfall on one layout, and the cap is a warning in the settings, not
  a limit.
