# 005 — rocks bounce off each other and break up

korg proposal 5500, covering work item 5497. December 2026. The first of three
rocks sprints that came out of the exploration in korg 5488; the asteroid flow
(korg 5501) and static barriers (korg 5502) follow.

## Goal

Rocks used to drift straight through each other. Make them solid to each
other: they bounce, and a hard hit can break a big one into pieces.

## What shipped

**Bounce.** Two rocks that touch bounce apart. A rock weighs as much as its
area, so a small rock is thrown back by a big one that barely notices. A
bounce gives back 90% of the closing speed.

**Break-up.** When two rocks close faster than 5 units a second, each of them
rolls to break. The chance rises with the closing speed, from 20% to 75%. A
rock breaks into two pieces, or three if it is big (radius 40 or more, four
times in ten). The pieces:

- together cover exactly the area the rock did;
- start inside the old rock's outline, so no drone is suddenly inside a rock;
- fly apart: two pieces part across the blow, three fan out away from it;
- get their own outline and spin.

**Limits.** A rock with a radius under 26 never breaks. A field never holds
more than 40 rocks (`MAX_ROCKS`); a break that would pass that does not
happen. No rock moves faster than 40 units a second, which is below the
slowest a drone can fly, so a drone can always outrun a rock.

**Clean start.** Rocks are now placed clear of each other, so a battle does
not open with a round of collisions. On a crowded field placement gives up
after 16 tries and the first steps ease the overlap apart.

**In the window.** A ring of dust spreads from where a rock broke. The
settings slider reads "rocks at the start" and a line under it says what rocks
now do. The stats panel already showed the live rock count.

**Headless.** `ksim-run battle` prints the rock count at the end beside the
count at the start.

## Decisions

- **One serial pass, its own random source.** `Flock::move_rocks` runs before
  anyone decides, visits pairs in index order, and draws from a generator
  seeded from the battle seed that nothing else uses. So what the rocks do is
  a function of the seed alone, whatever the thread count. The work item
  suggested hashing the seed, step and rock ids for each roll; a dedicated
  generator in a fixed order gives the same guarantee with no ids to keep.
- **No `sin` or `cos` in fragment directions.** They come from the direction
  of the blow by rotation with fixed constants and a square root. `sin` and
  `cos` can differ in the last bit between platforms; square root cannot.
- **Overlap is eased, not snapped.** Overlapping rocks move apart by at most
  0.6 units a step. A normal bounce never overlaps by more than that; the
  slow ease is what lets fresh fragments, which start overlapping, spread
  out smoothly instead of jumping.
- **The checksum now covers rocks**, when there are any. A battle without
  rocks hashes exactly as before.

## How fast rocks multiply

Rocks alone on a 1700 by 1000 field, four seeds each, counted at 15, 30, 60
and 120 seconds:

| at the start | 15 s | 30 s | 60 s | 120 s |
|---|---|---|---|---|
| 4 | 4 | 4 | 4–5 | 4–8 |
| 8 | 8–14 | 8–20 | 8–21 | 9–25 |
| 12 | 12–31 | 12–36 | 22–40 | 40 |

Few rocks rarely meet. Twelve usually double within a battle's length. These
are first guesses at the constants and are easy to change.

## Checked

- `just check` on cleo: 44 tests. New ones: rocks start clear of each other;
  rocks bounce and the lighter one is thrown back; a hard hit breaks a rock
  into pieces of the same total area; small rocks only bounce; a field of
  rocks left for two minutes stays within the count and speed limits with its
  area unchanged; the limit holds on a full field; mirror matches among rocks
  favour neither side over 24 battles.
- Checksums on cleo. Without rocks, unchanged: `8c2c18c7abb77741` (100 against
  300, seed 2) and `ea25c485738c6456` (6,000 a side, seed 5). With rocks the
  reference changes, as expected: seed 3, 4 rocks, wedge against squadrons,
  700 a side was `c566e0a5f1950160` and is now `ba2d9e8c2237322c`, the same
  on 1, 2, 7 and 32 threads.
- Step time on cleo, 12 rocks at the start, before and after: 1,500 a side
  0.68 to 0.74 ms; 6,000 a side 1.90 to 1.98 ms.
- The window on cleo: a frame at 20 s of `--fleet 1500` shows the five
  starting rocks become six, 100 fps.
- komarchy: `just check` green, 44 tests. The same checksums as cleo for all
  three reference battles, and for a 12-rock battle at 6,000 a side
  (`345150592d7d0265`, 2.17 ms a step). The window at 20 s of `--fleet 1500`:
  five rocks had become 18 on its taller field, 60 fps, 1.08 ms a step.

## Found along the way

- **Drones can be taken a little way off the field by a rock.** A rock keeps
  going until it is wholly past the edge, and drones near it are pushed or
  steered out with it, up to about 135 units on `main` before this sprint and
  about 120 after. The old test checked one seed for 15 seconds and missed
  it. The test now allows what a rock can cause and no more. Whether drones
  should hold the edge against a rock is a behaviour choice, not a repair, so
  nothing was changed.

- **The cleo build cache breaks itself, and now there is a lead.** The gate
  failed once this sprint with the same link error sprint 004 met (`LNK1120`),
  minutes after passing on the same code. Each time, rustc had just reported
  "Access is denied" finalising its incremental directory under `target`.
  Something on cleo holds those files open. Clearing the three crates' build
  output fixes it each time. Two lasting fixes are possible and they are
  Ken's choice: turn incremental builds off in this repo, or find and exclude
  whatever is holding the files. komarchy does not show it.

## Repaired in passing

- The sprint 004 record blamed an unlinkable build cache on the previous
  ship's cache prune. Nothing showed that; the record now says the cause is
  unknown.
