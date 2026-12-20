# Roadmap

> The general plan for this project. Keep it current; detail lives in the
> sprint records.

## Now

- Nothing in flight. Sprints 001 (native port), 002 (varied battles, unequal
  fleets, session stats), 003 (multithreaded step), 004 (settings flyout, the
  field fills the window), 005 (rocks bounce and break up), 006 (asteroid
  flow), 007 (static barriers), 008 (mixed fields), 009 (drones go round walls),
  010 (after-battle tweaks, frame breakdown), 011 (fleet caps), 012
  (rooms, a maze, and routes round the walls) and 013 (doors that open and
  shut) are done;
  see `sprints/`.

## Next

- Decide the project's single home machine and deploy with `knarr` (after
  Ken's Christmas 2026 trip; until then there are two working clones).
- Balance: Phalanx loses to Pincer 0 of 16 and Skirmish wins little, so
  retreat and tight formation do not yet pay for themselves. `just matrix` is
  the tool for this.
- Shell polish: zoom and pan, and a camera that follows the fight on large
  fields.

## Later / Ideas

- A second sim, to prove the shell is generic.
- One rule for going round walls. The three fixed layouts still use sprint
  009's way-round rule and rooms and the maze use routes; moving the fixed
  layouts to routes would drop a rule but changes their battles.
- Faster large fleets. The step in a crowded field is the limit (sprint
  010), and sprint 011 settled for caps: 6,000 a side holds the display
  rate, 20,000 is the most the slider offers. A field that grows with the
  fleets was built and dropped because small, slow-looking drones lose the
  look; it would want zoom and pan. Other routes: a faster neighbour
  search, the step on its own thread.
- More that moves: doors that react to a fleet coming near, and bars that
  slide about instead of closing a doorway. Sprint 013 built doors on a
  timer only.
- Browser build of the shell (wgpu on WebGPU).
- Projectiles instead of instant hits; drone classes; objectives to hold.
- Replays from a seed, so a good battle can be watched again.
