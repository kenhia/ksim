# 004 — the whole window is the field

korg proposal 5495, covering work items 5493 (settings flyout and timed start)
and 5494 (stats panel, S and G toggles). December 2026. Window crate only;
`ksim-flock` is untouched, so checksums and fairness are as they were.

## Goal

Give the whole window to the field. The control bar across the top goes;
settings move to a flyout, and the figures the bar carried move into the stats
panel.

## What shipped

**Settings flyout.** Everything the bar held is in a panel drawn over the top
left of the field: doctrine, formation and fleet size per side, random sizes,
rocks and random rocks, speed, Reset stats, New battle. Opening it holds the
sim still; closing it carries on. Tab or Esc opens and closes it, and there is
a small Settings button in the corner for the mouse.

**Changes wait for the next battle.** Nothing in the flyout restarts the
battle in progress any more. Two ways round that:

- **apply now** (a checkbox): when the flyout closes, a change of doctrine
  goes into the battle that is running, with no restart. Doctrine only;
  formation, fleet size and rocks are fixed once a battle starts, and the
  flyout says so. A side left on Random keeps what the battle's seed chose.
- **New battle** (or R): start again now with the settings as they stand.

**Timed start.** On launch the flyout is up for ten seconds with a countdown,
then closes and the battles start. A click, a key or the scroll wheel stops
the countdown and leaves the flyout open until it is closed by hand.

**Everything random by default.** An untouched window plays random doctrines
and formations, random fleet sizes up to 1,500 a side and up to 12 rocks.
`--random` is still accepted but no longer needed.

**Stats panel.** The live count per side ("flying") joins wins, kills and
scores, with three lines for the battle in progress below: frame rate and
step cost, drones and rocks, seed and time. All of it stands still from the
moment a battle is decided until the next one starts, frame rate included.
S shows and hides the panel; G does the same for the graph.

**Other keys.** Space pauses (a small "paused" note appears at the top), and
1, 2, 4 and 8 set the speed.

**Options.** `--fleet N` now means one fixed battle at that size (Swarm in a
wedge against Pincer in squadrons, five rocks), which is what the timing runs
in earlier records used. Runs with `--fleet`, `--exit-after` or `--screenshot`
skip the ten second wait. `--settings` and `--wait` put the flyout and the
wait back for such a run, and `--no-stats` and `--no-graph` stand in for the
S and G keys, so each of these can be checked in a saved frame.

## Decisions

- **"Apply now" changes doctrine live** rather than restarting (Ken,
  2026-12-16). Restarting is the New battle button.
- **The flyout is drawn over the field**, not docked beside it, so opening it
  does not change the field's shape under a running battle.
- **Keys are ignored while a number is being typed** into a slider's box.
- **A battle with a live doctrine change no longer replays from its seed and
  settings.** That is accepted in the window; `ksim-run` cannot do it.
- **The first battle is no longer sized to the window.** The launch default of
  up to 1,500 a side replaces it.
- **The `Scene` trait changed:** `controls` became `settings`, with
  `settings_closed` and `frozen` added, and `overlay` now receives a `Hud`
  saying what to show.

## Checked

`just check` passes on both machines (37 tests: 17 + 3 + 17). New tests cover
the launch defaults, live against next-battle doctrine changes, Random under
"apply now", the stats lines standing still after a decision, and the
countdown running out once or being stopped by input.

Saved frames, inspected on both machines:

- the flyout with its countdown ("Starting in 6 s"), the sim held still
  behind it;
- a `--wait` run of 13 s that had taken 180 steps at exit, so the battles
  started by themselves at ten seconds;
- a running session with the panel and the graph, and one with both hidden.

Timing is unchanged by the new layout: `--fleet 12000` on cleo gave 66 fps at
8.6 ms a step (65 fps and 8.9 ms in sprint 003).

**Not exercised:** the keys themselves and the mouse. Nothing in an unattended
run presses a key, so Tab, Esc, Space, R, S, G and the speed keys were checked
by reading the code and through the options that set the same state, not by
pressing them.

## Repaired in passing

- The build cache for the workspace's own crates on cleo was unlinkable at the
  start of the sprint (`LNK2019` on a `ksim_flock` symbol). The cause is not
  known. An earlier version of this record blamed the previous ship's cache
  prune; nothing showed that. Sprint 005 saw rustc report "Access is denied"
  on its incremental directory on cleo, which points at something on the
  machine holding files open rather than at the prune.
  Cleared with `cargo clean -p` for the three crates; the gate then passed.

## Follow-ups

- Rocks next: korg 5488. Then drawing performance: korg 5492.
