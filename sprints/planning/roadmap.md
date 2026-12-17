# Roadmap

> The general plan for this project. Keep it current; detail lives in the
> sprint records.

## Now

- Nothing in flight. Sprints 001 (native port), 002 (varied battles, unequal
  fleets, session stats), 003 (multithreaded step), 004 (settings flyout, the
  field fills the window) and 005 (rocks bounce and break up) are done; see
  `sprints/`.

## Next

- Decide the project's single home machine and deploy with `knarr` (after
  Ken's Christmas 2026 trip; until then there are two working clones).
- Rocks, two more sprints: an asteroid flow crossing the field (korg 5501),
  then static barriers including the pinwheel layout (korg 5502). Mazes and
  rooms need pathfinding and are not planned yet.
- Drawing is now the limit at large fleets, not the step: tracers and
  explosions are drawn on the CPU (korg 5492). GPU compute for the step is
  not needed: it fits a 60 fps frame at 50,000 a side.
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
