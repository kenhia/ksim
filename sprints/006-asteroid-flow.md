# 006 — asteroid flow

korg proposal 5501, covering work item 5498. December 2026. The second of the
three rocks sprints from the exploration in korg 5488; static barriers
(korg 5502) follow.

## Goal

A new kind of field: a steady stream of rocks crossing along one lane and
leaving, with a few ordinary rocks drifting about.

## What shipped

**The lane.** Each flow battle gets one lane from its seed. It starts on an
edge, between 15% and 85% of the way along it, and passes within about an
eighth of the field of the centre. The lane is 140 units wide.

**The stream.** Rocks arrive at a steady rate just off the field and travel
along the lane at 26 to 38 units a second, slower than any drone. The rate is
set so that about 16 rocks are on the lane at once, never closer than 80 units
apart on average. Four in five are too small to break (radius 12 to 25); one
in five is big (26 to 38). A stream rock does not wrap: once it is off the
field and still heading away, it is gone, wherever it has been knocked to.

**The battle opens with the stream already there**, but only across the
middle of the field. The fleets form up at the two ends, and a rock must not
appear on top of them; on a lane that runs end to end the stream reaches them
a few seconds in.

**Pieces stay.** When a stream rock breaks, the pieces are ordinary rocks:
they scatter, wrap and stay for the rest of the battle (Ken's decision,
2026-12-16). Stream rocks that are not broken carry on and leave.

**Limits.** The field still never holds more than 40 rocks. In a flow, rocks
also stop breaking once 20 loose ones are drifting about. Without that the
pieces fill the field in a couple of minutes and there is no room left for
the stream. An arrival that finds the field full is skipped.

**Settings.** A "field" picker replaces the "random, up to this many" box:
Open, Rocks, Asteroid flow, or Random (the launch default, one of the three
each battle). The "rocks at the start" slider is the exact number for Rocks,
and the upper limit when the field is Random. A flow takes at most four
drifting rocks whatever the slider says.

**Command line.** `ksim-run battle --flow 1` and `ksim --fleet N --flow`.

## Decisions

- **The lane is turned half way round half the time.** The work item said a
  lane enters at the top or right and leaves at the bottom or left, and also
  that a lane and its half-turn image must be equally likely. Those two cannot
  both hold: the half-turn image of such a lane enters at the bottom or left.
  Fairness won. A lane is picked as described and then, on a coin flip, turned
  half way round, so streams run in every direction and neither side sees
  more rocks coming at it over a session.
- **Arrivals depend on the seed and the rock's number, nothing else.** Rock
  `k` arrives at step `k × interval` with its size, speed and place across the
  lane hashed from the seed and `k`. So the stream is the same however the
  battle around it goes, and the same on any machine and thread count.
- **`Config` gained `flow: bool`** beside `rocks`. Open, Rocks and Flow are
  the window's words; the sim only needs the count and the switch.
- **The lane is not drawn.** The stream shows where it is.

## Checks

- `just check` passes on cleo and komarchy: 50 tests (30 + 3 + 17). Six are
  new: the lane's fairness over 4,000 seeds, the opening stream, rocks crossing
  and leaving, a flow lasting four minutes among its own pieces, replay and
  thread count, and mirror matches in a flow.
- Battles without a flow are unchanged: checksums `8c2c18c7abb77741`,
  `ea25c485738c6456`, `345150592d7d0265` and `ba2d9e8c2237322c` as in 005.
- Flow checksums, the same at 1, 7 and all threads:
  `--seed 7 --rocks 3 --flow 1 --size 1700x1000 --per-side 1500` is
  `91bb3e7a7cc8eca6`; `--seed 5 --rocks 4 --flow 1 --size 2998x2248
  --per-side 6000` is `ca73b83c5cdf03e9`.

- Both checksums are the same on komarchy.
- Time per step with a flow: cleo 0.76 ms at 1,500 a side and 2.00 ms at
  6,000 a side; komarchy 0.92 ms and 2.32 ms. The flow costs nothing that
  shows: 6,000 a side with 12 plain rocks was 2.01 ms on cleo.
- In the window, `ksim --fleet 1500 --flow` for 22 seconds: cleo 100 fps,
  0.73 ms a step; komarchy 60 fps, 0.80 ms a step. Both are the displays'
  own limits, as before.


## Repaired in passing

- **Incremental builds are off** (`Cargo.toml`), at Ken's direction. The
  incremental cache on cleo was left half-written twice in two sprints, each
  time failing the link.
- The header comment of `ksim-run` had a garbled line where the `matrix`
  usage should be.

## Follow-ups

- The stream's rate, speeds and sizes are first guesses, like the break
  chances in 005. Tune after watching.
