# 001 — flocking combat running natively

korg proposal 5482, covering work items 5478 (headless core), 5479 (runner and
benchmark) and 5480 (window shell). December 2026.

## Goal

Take the browser prototype (`poc/flock.html`) and make it a native Rust
program that runs on both target machines: cleo (Windows 11, RTX 5060 Ti) and
komarchy (Arch on Hyprland, integrated Radeon). The rules live in a library
with no window, so they can be tested and timed on their own.

## What shipped

**`ksim-flock`** — the rules, with no dependencies. `Flock::new(&Config)`
builds a battle from a seed; `step()` advances it by 1/60 s. It exposes the
drones, rocks, and each step's shots and deaths, which is all a renderer needs.
Four doctrines and nine starting formations, as in the prototype.

**`ksim-run`** — three commands, no window:

- `battle` runs one battle and prints the result and a checksum of the final
  state.
- `matrix` plays every doctrine against every other, on both sides, across
  several seeds, in parallel.
- `bench` times the step at several fleet sizes.

**`ksim-shell`** (binary `ksim`) — the window. Controls for doctrine and
formation per side, fleet size (100 to 50,000 a side), rocks, pause, restart
and speed; a strength graph and a balance bar; the result shown at the end,
then the next battle starts by itself.

## Decisions

- **eframe rather than winit and wgpu wired by hand.** eframe is egui's own
  window layer over those two crates. It still draws with wgpu (the decision
  recorded in `CLAUDE.md`), and it removed several hundred lines of surface
  and event-loop code that change with every wgpu release. The cost is that
  egui owns the frame; so far nothing wants otherwise.
- **Drones are one instanced draw call.** Each frame the shell uploads one
  small record per drone (position, heading, colour) and the vertex shader
  builds the triangle. It runs inside egui's render pass as a paint callback.
  Rocks, tracers, explosions and the graph use egui's painter, since there are
  few of them.
- **A `Scene` trait between the shell and a sim** (`ksim-shell/src/scene.rs`).
  The flocking adapter is one file. A second sim is a second adapter. There is
  no separate "core" crate for this yet; one trait in the shell is enough
  until a second sim says what it really needs.
- **The step writes to a second buffer, and damage is applied after every
  drone has acted.** No result depends on the order drones are processed in.
  This is what the prototype got wrong once (see Fairness below), and it is
  also what will let the loop be split across threads later.
- **No cap on the neighbour scan.** The prototype's cap was the cause of its
  side bias. Dense piles are slower as a result; the benchmark shows by how
  much.
- **The window can run unattended:** `ksim --exit-after 9 --screenshot f.png`
  saves a frame, prints frame and step timings, and exits. That is how the
  window was checked on komarchy over ssh. The PNG writer is forty lines in
  the shell, to avoid an image library for one screenshot.

## Checked

`just check` passes on both machines (20 tests).

**Same result on both machines.** `ksim-run battle --seed 3 --rocks 4 --fa
wedge --fb squadrons` gives Swarm the win with 274 of 700 left after 1,570
steps, checksum `c566e0a5f1950160`, on cleo and on komarchy.

**Fairness.** A doctrine against itself should win about half the time from
either side. The tests check this for Swarm and Phalanx over 24 seeds each.
The matrix (8 seeds, 300 a side, no rocks) had the left side winning 66 of 128
battles.

**Doctrine matrix** — wins for the row against the column, of 16:

|          | Swarm | Phalanx | Pincer | Skirmish |
|----------|------:|--------:|-------:|---------:|
| Swarm    |     8 |      12 |      9 |       15 |
| Phalanx  |     4 |       8 |      0 |        7 |
| Pincer   |     7 |      16 |      8 |       11 |
| Skirmish |     1 |       9 |      5 |        8 |

Swarm and Pincer are about even and both beat the other two. Same order as the
prototype. Balance is not part of this sprint.

**The window.** Both machines drew through Vulkan.

| | GPU | Window | Drones at start | Frame rate |
|---|---|---|---|---|
| cleo | RTX 5060 Ti | 1280×800 | 1,600 | 99 fps |
| komarchy | Radeon (RADV Renoir) | 1890×1018, tiled | 2,200 | 60 fps |

Each was a nine-second unattended run with a saved frame that was looked at.
Ken then ran it by hand on both;
see Follow-ups.

**Step time** (release build, one thread, milliseconds per step; 16.7 ms is
one frame at 60 fps). "Opening" is the first 300 steps, "melee" the next 300.

Field scaled so crowding stays the same as the prototype's default:

| Per side | cleo opening | cleo melee | komarchy opening | komarchy melee |
|---------:|-------------:|-----------:|-----------------:|---------------:|
|      700 |         1.21 |       1.35 |             1.54 |           1.63 |
|    3,000 |         3.51 |       8.81 |             4.48 |          11.53 |
|    6,000 |         7.16 |       8.75 |             8.99 |          11.70 |
|   12,000 |        14.1  |      18.9  |            18.4  |          22.2  |
|   50,000 |        66.5  |      71.7  |            79.8  |          90.5  |

Fixed 1024×768 field, which gets very crowded:

| Per side | cleo opening | cleo melee | komarchy opening | komarchy melee |
|---------:|-------------:|-----------:|-----------------:|---------------:|
|      700 |         2.16 |       2.10 |             1.54 |           1.63 |
|    3,000 |        15.3  |       8.9  |            18.7  |          11.1  |
|    6,000 |        46.2  |      23.5  |            58.5  |          31.1  |

(The cleo 700 row was measured while other work was running; an earlier run
gave 1.25 and 1.33.)

What this says: on one thread the Rust step is only one to two times faster
than the browser prototype, because the prototype was already a tight loop.
60 fps holds to about 6,000 a side at normal crowding on both machines. The
laptop is about 25% slower than the desktop. Going further needs threads, not
the GPU: komarchy has 16 hardware threads sitting idle.

## Repaired in passing

- Overlapping rocks could leave a drone inside one, because pushing it out of
  the first pushed it into the second. The push-out now runs twice.
- A first attempt at speeding up the neighbour scan (cell-ordered copies of
  the position arrays) gave about 10% and the same checksum. Kept.

## Follow-ups

- Ken watched it on both machines. Early observation, not yet measured: a
  noticeable slowdown at the start of a battle with 5,000 or more a side,
  which fits the benchmark. No tuning yet.
- Filed for later sprints: random doctrine and formation (korg 5483), random
  rock count (5484), unequal fleet sizes (5485), session stats with an
  underdog score (5486).
- Multithread the step — on the roadmap under Next, with the numbers above as
  the baseline.
- Balance — Phalanx never beats Pincer; on the roadmap.
- On a large window the fight uses the middle third of the field. Zoom and a
  camera that follows the action are on the roadmap.
- Single home and `knarr` deployment — korg work item 5481, parked until after
  the Christmas trip.
- The prototype copy at `D:\ClaudeWorks\swarm-poc` on cleo can be deleted by
  hand; everything in it is in `poc/`.
