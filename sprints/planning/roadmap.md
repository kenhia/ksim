# Roadmap

> The general plan for this project. Keep it current; detail lives in the
> sprint records.

## Now

- Nothing in flight. Sprints 001 (native port), 002 (varied battles, unequal
  fleets, session stats), 003 (multithreaded step), 004 (settings flyout, the
  field fills the window), 005 (rocks bounce and break up), 006 (asteroid
  flow), 007 (static barriers), 008 (mixed fields), 009 (drones go round walls) and
  010 (after-battle tweaks, frame breakdown) are done; see `sprints/`.

## Next

- Decide the project's single home machine and deploy with `knarr` (after
  Ken's Christmas 2026 trip; until then there are two working clones).
- Pathfinding for layouts with dead ends, then mazes and a room with doors
  (korg 5507, proposal 5513). Sprint 009's way-round rule handles the three
  open layouts without it.
- Moving barriers: doors that open and close (korg 5508, proposal 5514).
- Large fleets in the window are limited by the step in a crowded field,
  not by drawing: sprint 010 measured it (korg 5492). At 12,000 a side a
  step takes 7.7 ms on cleo and 20 ms on komarchy; at 50,000 a side packed
  into a window-sized field, 100 ms or more. Needs a direction from Ken: a
  field that grows with the fleets, a faster neighbour search, or the step
  on its own thread.
- Balance: Phalanx loses to Pincer 0 of 16 and Skirmish wins little, so
  retreat and tight formation do not yet pay for themselves. `just matrix` is
  the tool for this.
- Shell polish: zoom and pan, and a camera that follows the fight on large
  fields.

## Later / Ideas

- A second sim, to prove the shell is generic.
- Browser build of the shell (wgpu on WebGPU).
- Projectiles instead of instant hits; drone classes; objectives to hold.
- Replays from a seed, so a good battle can be watched again.
