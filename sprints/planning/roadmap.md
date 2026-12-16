# Roadmap

> The general plan for this project. Keep it current; detail lives in the
> sprint records.

## Now

- Nothing in flight. Sprint 001 (flocking combat running natively on both
  machines) is done; see `sprints/001-flocking-combat-native.md`.

## Next

- Decide the project's single home machine and deploy with `knarr` (after
  Ken's Christmas 2026 trip; until then there are two working clones).
- Scale: multithread the step. Single-threaded it costs about 1.4 ms per
  1,000 drones a side at prototype crowding, so 60 fps ends near 6,000 a side.
  The step already writes to a second buffer, so the per-drone loop can be
  split across threads; damage needs a per-drone "fired at" output first. Only
  after that decide whether GPU compute is worth it.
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
