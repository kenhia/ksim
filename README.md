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

A fresh scaffold. The workspace builds and holds one empty crate,
`ksim-flock`. The Rust port of the prototype has not started.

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
```

## License

MIT. See [LICENSE](LICENSE).
