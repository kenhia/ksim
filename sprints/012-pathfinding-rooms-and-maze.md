# 012 — rooms, a maze, and routes round the walls

korg proposal 5513, covering work item 5507. December 2026.
Branch `012-pathfinding-rooms-and-maze`.

## Goal

Sprint 009 gave drones a cheap rule for going round a wall: head for just
past its free end. That is enough for the three open layouts and not for
anything with a dead end. This sprint adds real routes, used only when a
wall is in the way, and the two layouts that need them: rooms with
doorways, and a maze.

## What shipped

- **Rooms.** Each fleet starts in a room on its side of the field, with
  two doorways drawn from four places: high or low in the front wall, or
  in the top or bottom wall. Formations are drawn in to fit the room.
- **Maze.** Walls on the edges of a grid of cells about 210 units across,
  between 4 by 3 and 9 by 6 cells depending on the field. The columns the
  fleets start in have no level walls.
- **Both are drawn from the battle seed**, so a battle replays, and a draw
  never walls a fleet off from the other.
- **Asymmetric draws.** An even draw is its own image under a half turn,
  like the fixed layouts. A lopsided one gives the two sides different
  ground. Left to chance, one battle in three among rooms or in a maze is
  lopsided. The settings have a "Symmetric / Asymmetric" picker beside the
  barriers picker, and the statistics panel says "uneven" for such a battle.
- **Routes** (`route.rs`). A grid of 16-unit cells; a cell any wall touches
  is closed. Each fleet has a map of the distance from every open cell to
  its nearest enemy drone. A drone whose line to where it wants to go is
  crossed by a wall follows the map downhill a few cells instead. A drone
  with a clear line never asks.
- `--barriers rooms`, `--barriers maze` and `--lopsided` on `ksim`;
  `--lopsided 1` on `ksim-run battle`.

## Decisions

- **Ken's answers to the design questions** (recorded on the proposal):
  routes as recommended; asymmetry is allowed, about a third of random
  battles, because a fair field is not always the best to watch.
- **Only rooms and the maze can be asymmetric.** The fixed layouts have no
  draw to make lopsided, so the setting is ignored for them.
- **The maps are refilled in the serial part of the step**, one fleet
  every other step, so each is at most four steps old. Deciding stays
  read-only and the result does not depend on the thread count.
- **Routes keep off the walls.** A step into a cell beside a wall costs
  more, so a column of drones goes down the middle of a corridor where
  there is room. Without it 3.8% of drones were touching a wall in an
  average maze step; with it 2.8%.
- **The fixed layouts keep sprint 009's rule.** Moving them to routes
  would drop a rule but change their battles, and nothing was wrong with
  them. Noted on the roadmap under Later.
- **No coin for which side a lopsided draw favours.** The proposal's
  default was a seeded coin. The draw treats the two halves of the field
  alike, so it already favours neither side over many seeds, and a test
  holds it to that.
- **Not split in two.** I had said this might ship as routes and rooms
  first, then the maze. Both were ready together.

## Repaired in passing

- **A thick wall could pin a fast drone against itself.** The push away
  from a wall used the face nearest the point the drone was looking ahead
  to. For a fast drone and a 40-unit wall that point is past the middle,
  so the push was into the wall. It now uses the face nearest the drone.
  This showed up as maze battles that never finished; it was a fault in
  the 007 rule for every layout. There is a test. It changes the four
  barrier reference checksums below, and no others.
- **Joined walls showed a seam.** Each wall was drawn with its own
  outline, so a corner showed a line across it. All outlines are now drawn
  before all fills.

## Checks

`just check` passes on cleo and on komarchy: 83 tests (60 in `ksim-flock`,
3 in `ksim-run`, 20 in `ksim`), up from 69.

New tests: an even draw is its own half turn and a lopsided one seldom is;
a draw follows from its seed; every draw can be crossed (60 seeds, four
field sizes, both kinds); each room has two doorways; the fleets' columns
of a maze are open; routes lead round the end of a wall, step off a wall
on the drone's own side, and give nothing through a closed wall; battles
among rooms and in mazes finish, with no drone inside a wall and no lull
of 20 seconds; the result does not depend on the thread count; fleets
start inside their rooms; a thick wall turns a fast drone back; a third of
random drawn battles are lopsided.

Mirror matches, the same doctrine on both sides, 24 seeds, left wins to
right wins: rooms 10 to 14 even and 10 to 14 lopsided; maze 11 to 13 even
and 8 to 16 lopsided. The test allows 5 to 19.

Reference battles, `ksim-run battle` with the options shown. Each checksum
is the same on cleo and komarchy and at one thread. The six without
barriers are unchanged from sprint 009.

| Options | Checksum | ms per step, cleo | komarchy |
|---|---|---|---|
| `--seed 7 --barriers pinwheel --size 1700x1000 --per-side 1500` | `ccb89ba1ccf4236a` | 0.57 | 0.79 |
| `--seed 5 --barriers two-bars --size 2998x2248 --per-side 6000` | `ec9ad5d54ffc17b4` | 1.71 | 2.64 |
| `--seed 7 --barriers pinwheel --rocks 8 --size 1700x1000 --per-side 1500` | `aac94eb0586dbbfb` | 0.68 | 0.97 |
| `--seed 5 --barriers two-bars --rocks 4 --flow 1 --size 2998x2248 --per-side 6000` | `7380ee8329495518` | 1.62 | 2.47 |
| `--seed 7 --barriers rooms --size 1700x1000 --per-side 1500` | `1c0a0e2cb7499875` | 0.66 | 0.93 |
| `--seed 7 --barriers maze --size 1700x1000 --per-side 1500` | `551b6579054b4c4f` | 0.66 | 0.97 |
| `--seed 7 --barriers maze --lopsided 1 --rocks 6 --size 1700x1000 --per-side 1500` | `b4ab0ff05f9a0866` | 1.01 | 1.56 |
| `--seed 5 --barriers maze --size 2998x2248 --per-side 6000` | `79c8860cc288a179` | 2.40 | 3.64 |
| `--seed 5 --barriers rooms --lopsided 1 --size 2998x2248 --per-side 6000` | `a297b8db94620dc9` | 2.58 | 4.02 |

The first four replace sprint 009's barrier checksums, because of the wall
repair.

Routes cost little at the usual size and more with large fleets: at 6,000
a side a maze step is about 40% slower than a two-bars step.

In the window, 20 seconds each:

| Machine | Battle | Frames a second | ms per step |
|---|---|---|---|
| cleo | maze, 1,500 a side | 100 | 1.25 |
| cleo | maze, 6,000 a side | 100 | 3.30 |
| cleo | rooms, 6,000 a side | 100 | 3.56 |
| cleo | maze, 12,000 a side | 99 | 4.34 |
| komarchy | maze, 1,500 a side | 60 | 1.58 |
| komarchy | rooms, lopsided, 1,500 a side | 60 | 1.87 |
| komarchy | maze, 6,000 a side | 60 | 3.65 |

So the soft cap of 6,000 a side from sprint 011 still holds the display
rate on both machines among the new layouts.

## Follow-ups

- Doors that open and close: proposal 5514, work item 5508, next.
- One rule for going round walls, on the roadmap under Later.
