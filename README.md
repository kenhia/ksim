# ksim

A sandbox for visual simulations, written in Rust. One window-and-renderer
shell hosts any number of sims; each sim is a plain library that also runs
headless.

The first sim is **flocking drone combat**: two fleets that flock, dogfight
and win or lose on local superiority. It began as a look at how combat works
in Universal Paperclips and a browser prototype, which is kept in
[`poc/flock.html`](poc/flock.html) and written up in
[`docs/flock-poc.md`](docs/flock-poc.md). Open the HTML file in a browser to
try it.

## Status

The flocking combat sim runs natively on Windows and Linux. The step runs on every core; the window holds 60 fps to roughly 12,000 drones
a side on a desktop GPU.

| Crate | What it is |
|---|---|
| `ksim-flock` | The rules. No dependencies, no window, deterministic from a seed. |
| `ksim-run` | Headless battles, a doctrine-versus-doctrine table, a benchmark. |
| `ksim-shell` | The window (binary `ksim`): GPU drawing, settings and statistics. |

## Plan

- **Simulation on the CPU**, multithreaded, with no dependency on graphics.
- **Rendering on the GPU** with wgpu, so the same code runs on Windows and
  Linux, and can later be built for the browser.
- GPU compute is left for later, if profiling shows the CPU is the limit.

See [`sprints/planning/roadmap.md`](sprints/planning/roadmap.md).

## Development

This repo uses the [kprojects](https://github.com/kenhia/kprojects) harness.

```sh
just          # list recipes
just check    # format check, clippy, tests
just run      # open the window: settings for ten seconds, then random battles
just battle   # one battle, no window
just matrix   # which doctrine beats which
just underdog # how uneven battles score
just bench    # step time at several fleet sizes
```

In the window: Tab or Esc opens the settings (and pauses), Space pauses, R
starts a new battle, S hides the statistics, G hides the graph, and 1 2 4 8
set the speed.

## License

MIT. See [LICENSE](LICENSE).
