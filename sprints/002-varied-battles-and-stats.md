# 002 — varied battles and session stats

korg proposal 5487, covering work items 5483 (random doctrine and formation),
5484 (random rocks), 5485 (unequal fleet sizes) and 5486 (session stats and an
underdog score). December 2026.

## Goal

Make a window left running more interesting to watch: battles that differ from
one to the next, fleets of different sizes, and a running tally that is fair
to the smaller fleet.

## What shipped

**Unequal fleets (`ksim-flock`).** `Config` takes a size per side
(`size: [usize; 2]`) in place of one `per_side`. Drones are still placed
alternately, one from each side, until the smaller fleet runs out. A battle
between equal fleets is unchanged: the sprint 001 replay check (seed 3, 4
rocks, wedge against squadrons, 700 a side) still gives `c566e0a5f1950160`.

**Scoring (`ksim-flock::Tally`).** A battle's starting and remaining numbers,
with two scores built from them (see The underdog score, below).

**Runner (`ksim-run`).** `--na` and `--nb` set the two fleet sizes; `battle`
prints kills and both scores; a new `underdog` command produces the table
below. `just underdog` runs it.

**Window (`ksim-shell`).**

- Each doctrine and formation dropdown starts with **Random**. A side set to
  Random gets a new pick every battle, shown as "Random: Pincer".
- A fleet-size slider per side, and a **random sizes** box: each battle, each
  side gets between 20% and 100% of its slider value.
- A **random rocks** box: each battle has between none and the slider's
  number of rocks.
- A **stats panel** (top right): battles, wins, kills, mean score and the last
  battle's score per side, with a Reset stats button. The result plate shows
  both starting sizes and the score.
- `ksim --random` starts with every random option on; `--speed 8` is new.

Every random pick comes from the battle's seed, so a battle still replays from
its seed and the control settings.

## The underdog score

Ken's test case: 10 amber fight 100 cyan; cyan wins but loses 20. Amber should
outscore cyan.

Both candidates come from Lanchester's laws. Each gives a side a share of the
fighting between 0 and 100%, and the two shares add to 100%.

- **Linear law** — kills made against losses taken. In the example amber has
  20 kills for 10 losses: 67%.
- **Square law** — the enemy strength removed, counting strength as the square
  of the numbers. Amber removed 100² − 80² = 3,600; cyan removed 10² = 100.
  Amber scores 97%.

Both pass the example. They differ on what counts as an even fight. A score is
right for this sim if two fleets that fight equally well score 50% each
*whatever their sizes*. So the test is a doctrine against itself at several
size ratios (`ksim-run underdog`, 24 battles per row, 150 on the small side):

Swarm against Swarm:

| Ratio | Sizes | Big side left | Square law predicts | Small side, linear | Small side, square | Fitted exponent |
|---|---|---:|---:|---:|---:|---:|
| 1.25:1 | 150 v 188 | 119 | 113 | 31% | 48% | 2.12 |
| 1.5:1 | 150 v 225 | 184 | 168 | 21% | 42% | 2.44 |
| 2:1 | 150 v 300 | 271 | 260 | 16% | 43% | 2.28 |
| 3:1 | 150 v 450 | 426 | 424 | 14% | 49% | 2.04 |
| 5:1 | 150 v 750 | 729 | 735 | 12% | 57% | 1.85 |
| 10:1 | 150 v 1500 | 1483 | 1492 | 10% | 69% | 1.71 |

The other three doctrines give the same picture (fitted exponents 1.66 to
2.61, the same drift with ratio).

What it says:

- **This sim follows the square law closely.** The larger fleet's survivors
  are within a few percent of `sqrt(big² − small²)` at every ratio.
- **The linear score is wrong for it.** It scores an equally skilled small
  fleet at 10–30%, so it would punish the underdog for being outnumbered,
  which is the opposite of what is wanted.
- **The square score is near 50% up to about 3:1** and drifts in the
  underdog's favour beyond that (69% at 10:1). At extreme ratios the big
  fleet cannot bring everyone to bear at once, so the small fleet does a
  little better than the law expects. The "fitted exponent" column is the
  exponent that would call each battle exactly even: 2 is the square law.

**Decided: the square law.** Ken chose it after seeing this table (korg 5486). It is shown
in the panel as "score", with the note "50% = fought evenly, for its size".
Changing it is one function (`Session::record` calls `square_share`;
`Tally::share(team, exponent)` takes any exponent).

## Decisions

- **Random picks are resolved in the shell, not the sim.** The window keeps
  what the controls say (`Setup`, where Random is `None`) and turns it into a
  concrete `Config` per battle. `ksim-flock` never sees "random".
- **Random sizes are 20–100% of each side's slider, drawn separately.** So the
  ratio between sides ranges up to 5:1 with equal sliders, and the sliders
  still bias it.
- **The strength graph draws both sides against the larger starting fleet,**
  so an outnumbered side visibly starts lower.
- **Session score is the mean of per-battle shares,** not a pooled total, so
  one huge battle does not swamp ten small ones.

## Checked

`just check` passes on cleo and komarchy (30 tests). New tests: unequal fleets
favour neither side when swapped (16 seeds each way), a one-sided field is
already decided, the scoring maths including Ken's example, random picks stay
in range, replay from the seed and cover every option, and the session tally.

Same checksums on both machines: `c566e0a5f1950160` for the equal replay
check, `8c2c18c7abb77741` for `--na 100 --nb 300 --seed 2`.

The window ran unattended with `--random --speed 8` on both: six battles in 45
seconds on cleo (100 fps), six in 40 on komarchy (60 fps), with the saved
frame looked at each time. One example from cleo: Phalanx with 625 beat Pincer
with 522 and had 346 left; the square law predicts 344, and the score was
50% each.

## Repaired in passing

- The rocks slider's label had been pushed off the control bar; "rocks" is now
  a label before the slider.
- Sliders are narrower so the control bar fits a 1280-wide window in two rows.

## Follow-ups

- Nothing filed. If the drift at extreme ratios matters, a fitted exponent
  near 1.8 would flatten it; that is a tuning choice for after watching it.
