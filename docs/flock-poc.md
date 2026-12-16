# The flocking combat POC

`poc/flock.html` is the single-file browser prototype that started this
project (2026-12-16). Open it in any browser. It is the reference for the Rust
port, not something to maintain.

## Where it came from

Universal Paperclips' probe combat has no targeting, hit points or shooting.
Each frame, every 10-pixel grid cell holding ships from both sides rolls a die
per ship, weighted by the head-count ratio in that cell. Movement is a crude
boid model shared by both sides. The one idea worth keeping is that **local
superiority decides fights**, which makes formation and manoeuvre matter.

## Rules in the POC

All distances are CSS pixels, all times seconds, fixed step 1/60.

- **Neighbourhood.** A uniform grid with cell size 48 (the perception radius),
  rebuilt each step by counting sort. Each drone scans its 3×3 block.
- **Flocking.** With teammates in range: alignment, cohesion, and separation
  inside 13 px. Separation applies to enemies too and is added after the other
  steering is clamped, so intent can never squeeze drones together.
- **Flight.** Drones cannot stop: speed is held between 45 and 95 × the
  doctrine's speed factor, steering authority 260 px/s².
- **Targeting.** The target is the enemy minimising
  `distance² × (1.7 − cos(angle off the nose))`, so targets ahead beat targets
  that are merely close. Pursuit leads the target by 0.25 s.
- **Firing.** Needs cooldown (0.55 s ± 20%), range 44, the target within about
  23° of the nose, and no rock on the line. A hit does 1 damage; drones have 6.
- **Evasion.** If an enemy within 1.3 × range has its nose on you, break
  perpendicular to its heading.
- **Nerve.** If enemies in range exceed `nerve × (friends + 1)`, break off:
  steer away from the local enemy centre and back toward the fleet centroid.
  Disabled once a side is under 6% of its starting strength.
- **No contact.** With no enemy in range, head for the enemy fleet centroid,
  offset sideways by the doctrine's flank factor (each drone belongs to one of
  two wings).
- **Simultaneity.** Damage is accumulated during the step and applied after
  every drone has acted. Teams are interleaved in the arrays.
- **Rocks.** Circles that drift and wrap. Drones steer around them using a
  0.3 s look-ahead and are pushed out if they touch.

Doctrines reweight the same rules:

| Doctrine | cohesion | alignment | separation | attack | nerve | flank | speed |
|---|---|---|---|---|---|---|---|
| Swarm | 0.5 | 0.6 | 1.6 | 1.4 | 3.0 | 0.0 | 1.00 |
| Phalanx | 1.3 | 1.2 | 1.3 | 0.9 | 1.6 | 0.0 | 0.88 |
| Pincer | 0.8 | 1.0 | 1.4 | 1.2 | 1.9 | 1.0 | 1.00 |
| Skirmish | 0.9 | 0.9 | 1.5 | 1.2 | 1.0 | 0.4 | 1.08 |

Starting formations: Block, Wall, Wedge, Column, Wings, Squadrons, Scatter,
Ring, Core.

## What it taught us

- **A neighbour cap scanned in fixed order is a fairness bug.** Capping the
  scan at 128 neighbours, with cells always visited top-left first, gave the
  left side mirror-match wins like 454–0. With the cap removed, six mirror
  matches split 3–3. The port needs a mirror-match test, and any cap it adds
  must not depend on scan order.
- **Balance is not there yet.** On one battle per side per matchup, without
  rocks: Swarm > Pincer > Skirmish ≳ Phalanx. Pure aggression wins; retreating
  and flanking do not yet pay for themselves.
- **Cost follows neighbour count.** Single-threaded JS with Canvas 2D took
  1.4–5 ms per step at 700 a side, and 15–28 ms at 3,000 a side on a 1024×768
  field. Dense starts are slowest; it speeds up as drones die.
- **Battles last 20–45 simulated seconds** at 700 a side.
