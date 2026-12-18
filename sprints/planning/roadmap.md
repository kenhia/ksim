# Roadmap

> The general plan for this project. Keep it current; detail lives in the
> sprint records.

## Now

- Nothing in flight. Sprints 001 (native port), 002 (varied battles, unequal
  fleets, session stats), 003 (multithreaded step), 004 (settings flyout, the
  field fills the window), 005 (rocks bounce and break up), 006 (asteroid
  flow), 007 (static barriers), 008 (mixed fields) and 009 (drones go round walls)
  are done; see `sprints/`.

## Next

- Decide the project's single home machine and deploy with `knarr` (after
  Ken's Christmas 2026 trip; until then there are two working clones).
- Pathfinding for layouts with dead ends, then mazes and a room with doors
  (korg 5507, proposal 5513). Sprint 009's way-round rule handles the three
  open layouts without it.
- Moving barriers: doors that open and close (korg 5508, proposal 5514).
- Drawing is now the limit at large fleets, not the step: tracers and
  explosions are drawn on the CPU (korg 5492, proposal 5512). At 50,000 a side the step fits a
  60 fps frame only on a field big enough to spread the fleets out; packed
  into a window-sized field it takes 100 ms or more (measured on cleo after
  sprint 006).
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
