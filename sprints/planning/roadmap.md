# Roadmap

> The general plan for this project. Keep it current; detail lives in the
> sprint records.

## Now

- **001 — flocking combat running natively.** Port the POC's rules into
  `ksim-flock` as a headless core, with a mirror-match fairness test and a
  benchmark. Add the window shell (winit + wgpu, instanced drawing, egui
  controls) and run it on both target machines.

## Next

- Decide the project's single home machine and deploy with `knarr` (after
  Ken's Christmas 2026 trip; until then there are two working clones).
- Scale: multithread the step, measure drones-at-60-fps on each machine, and
  only then decide whether GPU compute is worth it.
- Balance: make retreat and flanking pay for themselves, using headless
  doctrine-versus-doctrine sweeps.

## Later / Ideas

- A second sim, to prove the shell is generic.
- Browser build of the shell (wgpu on WebGPU).
- Projectiles instead of instant hits; drone classes; objectives to hold.
- Replays from a seed, so a good battle can be watched again.
