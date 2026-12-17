# 003 — multithread the step

korg proposal 5491, covering work items 5489 (multithread the step) and 5490
(the result time kept counting after the battle). December 2026.

## Goal

Large battles slowed down: one thread capped both machines near 6,000 drones a
side. Use every core, without changing any battle's result.

## What shipped

**The step runs on every core (`ksim-flock`).** Each drone's part of a step is
now a function that only reads the world and returns a decision: where the
drone will be, its new cooldown, and whom it shot (`Flock::act`). Those
decisions are worked out on up to `Flock::threads` threads. Applying them
(shots, damage, movement, deaths) is a serial pass in drone order.

**Results do not depend on the thread count.** A test runs the same battle on
1, 2, 3, 5 and 16 threads and compares checksums, survivor counts and the
number of shots. The reference checksums from sprints 001 and 002 are
unchanged, on both machines:

- `c566e0a5f1950160` — seed 3, 4 rocks, wedge against squadrons, 700 a side
- `8c2c18c7abb77741` — 100 against 300, seed 2

**Runner.** `battle` and `bench` take `--threads N`. `matrix` and `underdog`
already play many battles at once, so each of their battles stays on one
thread.

**The result stays put (`ksim-shell`).** When a battle is decided the window
records the outcome, the numbers and the time, and the result plate and status
bar show those. The time is to one decimal ("25.3 s"). The sim keeps running
behind the plate so the survivors keep flying. Before, the plate read the live
sim, so the seconds kept climbing; in a battle that ended on the time limit
the survivor counts and even the winner could have changed while it was shown.

`ksim --fleet N` sets both fleets from the command line, for timing runs.

## Decisions

- **Plain `std::thread::scope`, started every step; no thread pool and no new
  dependency.** The worry was the cost of starting threads sixty times a
  second. Measured, it is small enough that threads pay off from about 300
  drones per thread, so the default 700-a-side battle already runs twice as
  fast. `ksim-flock` still depends on nothing.
- **Thread count follows the living drones:** one thread per 300 living
  drones, up to the core count. A battle sheds threads as it winds down.
- **Drones are split evenly by index.** Teams are interleaved and placed at
  random, so equal index ranges carry near-equal work; no work-stealing.
- **`threads` lives on `Flock`, not `Config`.** `Config` is "everything that
  determines a battle", and the thread count must not.

## Checked

`just check` passes on both machines (32 tests).

**Step time**, release build, milliseconds per step, field scaled to keep
crowding constant. "Opening" is the first 300 steps, "melee" the next 300.
16.7 ms is one frame at 60 fps.

cleo (20 threads):

| Per side | 1 thread, opening | 1 thread, melee | All, opening | All, melee | Speed-up (melee) |
|---------:|------:|------:|-----:|------:|-----:|
|      700 |  1.17 |  1.29 | 0.65 |  0.74 | 1.7× |
|    3,000 |  3.39 |  8.66 | 1.09 |  1.70 | 5.1× |
|    6,000 |  6.90 |  8.91 | 1.61 |  1.77 | 5.0× |
|   12,000 | 14.30 | 16.72 | 2.71 |  3.04 | 5.5× |
|   50,000 | 61.50 | 68.55 | 9.40 | 10.12 | 6.8× |

komarchy (16 threads):

| Per side | 1 thread, opening | 1 thread, melee | All, opening | All, melee | Speed-up (melee) |
|---------:|------:|------:|------:|------:|-----:|
|      700 |  1.56 |  1.64 |  0.58 |  0.84 | 2.0× |
|    3,000 |  4.53 | 11.63 |  0.87 |  1.69 | 6.9× |
|    6,000 |  9.09 | 11.79 |  1.46 |  1.77 | 6.7× |
|   12,000 | 18.42 | 22.26 |  2.74 |  3.19 | 7.0× |
|   50,000 | 79.86 | 90.52 | 11.43 | 12.68 | 7.1× |

The prototype's fixed, very crowded field at 6,000 a side went from 46.2 to
5.9 ms (opening) on cleo and from 58.7 to 7.0 ms on komarchy.

So the step alone now fits in a 60 fps frame at 50,000 a side on both machines.

**The window** (`ksim --fleet N --exit-after 12`, a 1280×800 field on cleo and
a tiled window on komarchy, which is far more crowded than the benchmark):

| Per side | cleo | komarchy |
|---------:|-----:|---------:|
|    6,000 | 100 fps, 3.5 ms/step | 56 fps, 3.1 ms/step |
|   12,000 | 65 fps, 8.9 ms/step | 27 fps, 9.9 ms/step |
|   20,000 | 7 fps, 37.5 ms/step | not run |

Before this sprint 6,000 a side was the edge on both. Now cleo holds 60 fps to
about 12,000 a side. Above 6,000 a side the frame rate is lower than the step
time alone would give, on both machines: **drawing is now the limit**, not the
simulation. That is filed as korg 5492.

The locked result time was checked in a saved frame on cleo ("with 42 left,
25.3 s" in the plate, 25.3 s in the status bar) and by a test that keeps
stepping after the decision and compares.

## Repaired in passing

- A battle that ended on the time limit could show a result that kept
  changing, because the plate read live counts. Found while fixing the time;
  the same captured result fixes both.

## Follow-ups

- korg 5492 — drawing is the limit at large fleets. Tracers and explosions
  are drawn through egui on the CPU; that is the suspect, but it has not been
  profiled, and whether to move them to the GPU, thin them out, or both is a
  choice about how battles look.
- Rocks next: korg 5488.
