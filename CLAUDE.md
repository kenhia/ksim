<!-- kproject:begin — managed by kprojects; do not edit inside this block -->

## kproject conventions

This project uses the kproject minimal harness
(<https://github.com/kenhia/kprojects>). Keep context small; prefer doing
over ceremony.

### Layout

- `sprints/` — the project's evolution, one record per PR-sized unit of
  work (a "sprint")
  - `planning/` — planning docs; at minimum `roadmap.md` (the general plan)
  - `review/` — more formal reviews as the project matures
  - sprint records: `###-<short-name>.md` for small projects, or a
    `###-<short-name>/` directory of files for larger/more formal ones
  - a sprint record is one informal narrative: goal, decisions, what
    shipped, follow-ups — written during the sprint, not after
  - projects that deploy end the record with a `## Deployed` section:
    what shipped, where, when, and what was verified live — appended
    after the deploy, not predicted before it
- `docs/` — project documentation, architecture, usage
- `.scratch/` — git-ignored scratch space for user or agent ephemera;
  use it instead of /tmp
- `justfile` — dev recipes; default recipe is `@just --list`; `just check`
  runs the CI gates; `just deploy` (or variants) if the project deploys
- `.env` — git-ignored; tokens and environment vars

### Workflow

- One sprint ≈ one PR. Sprint proposals and work items are managed in
  `korg`; durable cross-project knowledge goes in `klams`.
- Mark each work item resolved as its work completes — don't batch the
  resolutions into sprint-ship. A proposal's progress should be readable
  while the sprint is running, which is the only time it is useful.
- If the korg or klams MCP tools are unavailable in your session, say so
  up front — don't silently work around missing infrastructure.
- A few projects share contract surfaces with siblings and have a
  **guiding plan** constraining how those change; most have none, and one
  grep is the whole cost of finding out. Grep the `index.md` routing
  table in `kai:~/src/tools/cross-project-planning` — a local path on
  kai, read through kaed from any other host (`root: "kai:src"`, path
  `tools/cross-project-planning/…`); don't clone a second copy. Not
  listed → nothing applies. Listed → read the mapped plan folder before
  planning sessions and before changing a contract surface it names, and
  amend the plan in the same ship when what you build diverges from it.
- TDD preferred: write the failing test first when practical.

### Tooling preferences

- Rust managed by `cargo`; format with `cargo fmt`, lint with
  `cargo clippy --all-targets` (test targets included deliberately — a gate
  that skips them is a gate that lies)
- Mirror `rust-toolchain.toml`, `rustfmt.toml` and `clippy.toml` from a
  sibling homelab repo rather than generating them
- License is MIT unless specifically directed otherwise

<!-- kproject:end -->

## Project

**ksim** is a sandbox for visual simulations in Rust: one window-and-renderer
shell hosting any number of sims, each sim a plain library that also runs
headless. The first sim is flocking drone combat. korg project: `ksim`.

**Status: the first sim runs.** Three crates: `ksim-flock` (the flocking
combat rules, no dependencies), `ksim-run` (headless battles, doctrine matrix,
benchmark) and `ksim-shell` (the window; binary `ksim`). The step runs on
every core.

### Decisions already made (do not reopen without Ken)

- **Simulation on the CPU, multithreaded; GPU for drawing only.** GPU compute
  is deferred until profiling shows the CPU is the limit. Combat (target
  choice, many shooters damaging one drone, removing the dead) is awkward in a
  compute shader, and one target machine has an integrated GPU.
- **wgpu + winit + egui**, not Bevy. A sim crate must never depend on a window
  or a GPU, so it can run in tests, benchmarks and balance sweeps.
- **Layout:** a shell crate (window, renderer, controls), one crate per sim
  (`crates/ksim-<name>`), and a headless runner.

### Build, run, test

- `just check` is the gate: `cargo fmt --check`, clippy with warnings as
  errors, `cargo test`. Extend it; do not weaken it.
- The toolchain is pinned in `rust-toolchain.toml`, mirrored from treecat.
- `just run` opens the window: settings for ten seconds, then random battles.
  `just battle`, `just matrix`, `just underdog` and `just bench` run headless.
- `ksim --exit-after 9 --screenshot f.png --at 7` runs the window unattended
  and saves a frame, which is how to check it over ssh (on komarchy set
  `XDG_RUNTIME_DIR` and `WAYLAND_DISPLAY` first). Unattended runs skip the
  ten second wait; `--settings` and `--wait` put the flyout and the wait back,
  and `--no-stats` and `--no-graph` stand in for the S and G keys. Its report
  ends with where a frame's time went: stepping, building the picture, and
  drawing and waiting.
- `ksim --fleet N` plays one fixed battle at that size. Use it for timing, so
  figures stay comparable between sprints. `--flow` puts that battle in an
  asteroid flow; `--barriers pinwheel` (or `bar`, `two-bars`, `rooms`,
  `maze`) among barriers, `--lopsided` draws rooms or a maze asymmetric, and
  `--doors` gives them doors; `--rocks N` sets its drifting rocks. These
  combine.
- The dev profile is optimised (`opt-level = 2`) because an unoptimised
  simulation is unwatchable.

### Read first

- `crates/ksim-shell/src/scene.rs` — the `Scene` trait, the only thing a new
  sim has to implement to appear in the window.
- `docs/flock-poc.md` — the prototype's rules, constants and findings. This is
  the spec for the port.
- `poc/flock.html` — the prototype itself; one file, open it in a browser.
  Reference only, not maintained.
- `sprints/planning/roadmap.md` — Now / Next / Later.

### Gotchas

- **It must run on two machines:** cleo (Windows 11, RTX 5060 Ti) and komarchy
  (Arch/Omarchy on Hyprland/Wayland, integrated Radeon Vega). Anything touching
  windowing or the GPU is not done until it has run on both.
- **Two working clones, temporarily:** `D:\ClaudeWorks\ksim` on cleo and
  `~/src/fun/ksim` on komarchy. Push and pull through GitHub; do not copy files
  between them. A single home and `knarr` deployment come later.
- **Fairness is a tested property.** The prototype once had a neighbour-scan
  cap that favoured one side 454–0 in mirror matches. Keep a mirror-match test,
  and never let a result depend on array or scan order.
- **eframe owns the window and re-exports wgpu and egui.** Use
  `eframe::egui_wgpu::wgpu`, never a direct `wgpu` dependency, or the two
  versions drift apart. These crates change their APIs often: read the source
  under `~/.cargo/registry` rather than trusting memory.
- **A battle's result is the same on both machines** for the same seed and
  settings (`ksim-run battle` prints a checksum). Keep it that way: no
  platform-dependent maths in a sim crate.
- **The window keeps `Setup` (what the controls say, Random included) apart
  from `Config` (one concrete battle).** Random never reaches `ksim-flock`;
  every random pick is a function of the battle seed.
- **A step is decide, then apply.** `Flock::act` only reads and may run on any
  thread; everything that writes happens afterwards in a serial pass in drone
  order. Keep new rules on the right side of that line, or results start to
  depend on the thread count (there is a test).
- **Rocks move, bounce and break in one serial pass** (`Flock::move_rocks`),
  before anyone decides, drawing from their own random source in rock order.
  The number of rocks changes during a battle, up to `MAX_ROCKS`. Fragment
  directions avoid `sin` and `cos` on purpose, so they match on any machine.
- **An asteroid flow's stream is a function of the seed and the rock's
  number alone** (`Flock::stream_rock`), never of what has happened in the
  battle. Stream rocks leave the field instead of wrapping; their pieces stay
  as ordinary rocks, and a flow stops breaking rocks at `FLOW_LOOSE_ROCKS`
  loose ones so the pieces cannot crowd the stream out. `Lane::pick` turns
  the lane half way round half the time; that coin is what keeps a session
  fair to both sides, so do not drop it.
- **Barriers are bars along the axes that never move** (`barrier.rs`). The
  three fixed layouts, and an even draw of rooms or a maze, are their own
  image under a half turn, which is what keeps them fair; there is a test.
  Barriers may share a field with rocks and a flow, and the two ignore each
  other: a rock drifts straight through a bar. Drones answer to both, and
  bars push drones out after rocks do, so a drone pressed between them ends
  up outside the bar (briefly inside the rock). In the
  window the rocks and the barriers are separate pickers. Among the fixed
  layouts drones have two cheap rules and no pathfinding: one whose way is
  blocked heads for just past the free end of the bar in the way
  (`Flock::way_round`), and a fleet mopping up heads for a real surviving
  enemy, the `beacon`, not the enemy centre. Both apply only among barriers,
  so battles without them are untouched.
- **Rooms and the maze are drawn from the battle seed and have dead ends, so
  they use routes** (`route.rs`). Each fleet has a map of the distance to its
  nearest enemy over a grid of 16-unit cells, refilled in the serial part of
  the step, one fleet every other step. A drone asks it only when a wall
  crosses its line to where it wants to go (`Flock::detour`), so a clear
  shot costs nothing. A draw never walls a fleet off; there is a test over
  seeds and field sizes. A draw may be asymmetric (`Config.lopsided`), which
  gives the two sides different ground on purpose: in the window that is one
  random battle in three among rooms or in a maze, and the statistics say
  "uneven". Fairness then holds over many draws, not within one battle.
- **Doors are the only bars that move** (`Config.doors`, off by default, so
  battles without them are unchanged). Among rooms every doorway has one; in
  a maze some of the ways between cells do. All the doors of a battle share
  one timer, a function of the seed and the step number alone, and a door
  slides across its doorway in a second. `Flock.bars` is the walls followed
  by the doors as far shut as they are now; `set_doors` rebuilds it at the
  end of each step, in the serial part. Routes keep two grids, doors open
  and doors shut, and a fleet that shut doors cut off follows the distances
  it would have were they open, which brings it to the door. In an even draw
  a door and its half-turn twin slide from opposite ends; keep that, it is
  what keeps doors fair, and there is a test.
- **A closing door puts a drone out sideways**, to the nearer side of the
  door, never along it (`Flock::clear_doorways`). Swept along, a drone ends
  up cornered where the door meets the walls.
- **A wall pushes a drone out by the face nearest the drone**, never the
  face nearest the point it is looking ahead to. For a fast drone and a thick
  wall those differ, and the second pins it against the wall.
- **Incremental builds are off** (`Cargo.toml`). On cleo the incremental
  cache was repeatedly left half-written and failed the link.
- **The field is the size of the canvas, whatever the fleets.** A field that
  grows with them was tried in sprint 011 and dropped for its look. Instead
  the fleet sliders stop at 20,000 a side (`HARD_CAP`) and the settings warn
  above 6,000 (`SOFT_CAP`), the most that holds the display rate on both
  machines. `--fleet N` is not capped.
- **Nothing in the window takes space from the field.** Settings, statistics
  and the graph are drawn over it. Settings changed in the flyout wait for the
  next battle; only doctrine can go into a running one ("apply now").
- This is a public repo: no host addresses, tailnet names or tokens in it.
