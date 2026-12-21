//! Headless runner: play battles without a window.
//!
//! ```text
//! ksim-run battle [--seed N] [--per-side N] [--na N] [--nb N] [--a NAME] [--b NAME]
//!                 [--fa NAME] [--fb NAME] [--rocks N] [--flow 1] [--barriers NAME] [--lopsided 1] [--doors 1]
//!                 [--size WxH]
//! ksim-run matrix [--seeds N] [--per-side N] [--rocks N] [--size WxH]
//! ksim-run underdog [--seeds N] [--small N] [--a NAME] [--b NAME]
//! ksim-run bench  [--steps N] [--threads N]
//! ```

use ksim_flock::{Config, Doctrine, Flock, Formation, Layout, Outcome, DT};
use std::collections::HashMap;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

const USAGE: &str = "\
usage: ksim-run <battle|matrix|bench> [options]

  battle   play one battle and print the result
           --seed N  --per-side N  --rocks N  --flow 1  --size WxH
           --barriers NAME       bars, with or without rocks and a flow
           --lopsided 1          rooms or a maze drawn unevenly for the two sides
           --doors 1             rooms or a maze with doors that open and shut
           --na N --nb N         fleet size for the left and right side
           --a NAME --b NAME     doctrine for the left and right side
           --fa NAME --fb NAME   formation for the left and right side
           --threads N           threads for the step (never changes the result)
  matrix   every doctrine against every other, both sides, over many seeds
           --seeds N  --per-side N  --rocks N  --size WxH
  underdog uneven battles, scored by each candidate formula
           --seeds N  --small N (the smaller fleet)  --a NAME --b NAME
  bench    milliseconds per step at several fleet sizes (build with --release)
           --steps N  --threads N (default: every core)

doctrines:  Swarm Phalanx Pincer Skirmish
formations: Block Wall Wedge Column Wings Squadrons Scatter Ring Core
barriers:   Bar Two-bars Pinwheel Rooms Maze";

type Options = HashMap<String, String>;

fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut options = Options::new();
    let mut it = args.iter();
    while let Some(key) = it.next() {
        let name = key
            .strip_prefix("--")
            .ok_or_else(|| format!("unexpected argument `{key}`"))?;
        let value = it.next().ok_or_else(|| format!("`{key}` needs a value"))?;
        options.insert(name.to_string(), value.clone());
    }
    Ok(options)
}

fn number<T: std::str::FromStr>(options: &Options, key: &str, default: T) -> Result<T, String> {
    match options.get(key) {
        None => Ok(default),
        Some(v) => v
            .parse()
            .map_err(|_| format!("`--{key} {v}` is not a valid number")),
    }
}

fn base_config(options: &Options) -> Result<Config, String> {
    let mut cfg = Config {
        size: [number(options, "per-side", 700)?; 2],
        rocks: number(options, "rocks", 0)?,
        flow: number(options, "flow", 0u8)? != 0,
        lopsided: number(options, "lopsided", 0u8)? != 0,
        doors: number(options, "doors", 0u8)? != 0,
        seed: number(options, "seed", 1)?,
        ..Config::default()
    };
    if let Some(size) = options.get("size") {
        let parsed = size
            .split_once('x')
            .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
        (cfg.width, cfg.height) =
            parsed.ok_or_else(|| format!("`--size {size}` should look like 1024x768"))?;
    }
    for (key, slot) in [("na", 0), ("nb", 1)] {
        cfg.size[slot] = number(options, key, cfg.size[slot])?;
    }
    for (key, slot) in [("a", 0), ("b", 1)] {
        if let Some(name) = options.get(key) {
            cfg.doctrine[slot] =
                Doctrine::from_name(name).ok_or_else(|| format!("unknown doctrine `{name}`"))?;
        }
    }
    if let Some(name) = options.get("barriers") {
        cfg.barriers =
            Some(Layout::from_name(name).ok_or_else(|| format!("unknown barriers `{name}`"))?);
    }
    for (key, slot) in [("fa", 0), ("fb", 1)] {
        if let Some(name) = options.get(key) {
            cfg.formation[slot] =
                Formation::from_name(name).ok_or_else(|| format!("unknown formation `{name}`"))?;
        }
    }
    Ok(cfg)
}

/// Run `f` over `jobs` on every available core, keeping the results in order.
fn par_map<T: Sync, R: Send>(jobs: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let results = Mutex::new((0..jobs.len()).map(|_| None).collect::<Vec<Option<R>>>());
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(jobs.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(job) = jobs.get(i) else { break };
                let result = f(job);
                results.lock().expect("a worker panicked")[i] = Some(result);
            });
        }
    });
    let results = results.into_inner().expect("a worker panicked");
    results
        .into_iter()
        .map(|r| r.expect("every job ran"))
        .collect()
}

fn battle(options: &Options) -> Result<(), String> {
    let cfg = base_config(options)?;
    let mut flock = Flock::new(&cfg);
    flock.threads = number(options, "threads", flock.threads)?;
    let started = Instant::now();
    let outcome = flock.run();
    let wall = started.elapsed().as_secs_f64();
    let steps = f64::from((flock.time / DT).round());

    let side = |t: usize| format!("{} / {}", cfg.doctrine[t].name, cfg.formation[t].name());
    println!(
        "left   {:<22} {:>6} of {} left",
        side(0),
        flock.count[0],
        cfg.size[0]
    );
    println!(
        "right  {:<22} {:>6} of {} left",
        side(1),
        flock.count[1],
        cfg.size[1]
    );
    println!(
        "field  {}x{}, {} rocks{} ({} at the end), seed {}",
        cfg.width,
        cfg.height,
        cfg.rocks,
        match (cfg.barriers, cfg.flow) {
            (Some(layout), flow) => format!(
                "{}, barriers: {}{}{}",
                if flow { " and a flow" } else { "" },
                layout.name(),
                if cfg.lopsided { " (lopsided)" } else { "" },
                if cfg.doors { " with doors" } else { "" }
            ),
            (None, true) => " and a flow".to_string(),
            (None, false) => String::new(),
        },
        flock.rocks.len(),
        cfg.seed
    );
    if let Some(doors) = &flock.doors {
        let (open, shut, first) = doors.timing();
        let seconds = |steps: u64| steps as f32 * ksim_flock::DT;
        println!(
            "doors  {}, open {:.1} s and shut {:.1} s in turn, first closing at {:.1} s",
            doors.doors.len(),
            seconds(open),
            seconds(shut),
            seconds(first)
        );
    }
    let timed_out = if flock.count[0] > 0 && flock.count[1] > 0 {
        " (time limit)"
    } else {
        ""
    };
    match outcome {
        Outcome::Win(0) => println!("result left wins{timed_out}"),
        Outcome::Win(_) => println!("result right wins{timed_out}"),
        Outcome::Draw => println!("result draw{timed_out}"),
    }
    println!("time   {:.1} s simulated, {steps} steps", flock.time);
    println!(
        "wall   {:.2} s, {:.3} ms per step",
        wall,
        wall * 1000.0 / steps.max(1.0)
    );
    let tally = flock.tally();
    println!("kills  left {}, right {}", tally.kills(0), tally.kills(1));
    println!(
        "score  left {:.0}% right {:.0}% by the square law; {:.0}% and {:.0}% by the linear law",
        tally.square_share(0) * 100.0,
        tally.square_share(1) * 100.0,
        tally.linear_share(0) * 100.0,
        tally.linear_share(1) * 100.0
    );
    println!("check  {:016x}", flock.checksum());
    Ok(())
}

fn matrix(options: &Options) -> Result<(), String> {
    let seeds: u64 = number(options, "seeds", 8)?;
    let base = Config {
        size: [number(options, "per-side", 300)?; 2],
        ..base_config(options)?
    };
    let all = Doctrine::ALL;

    // Every ordered pair plays every seed, so each matchup is played from both sides.
    let mut jobs = Vec::new();
    for left in 0..all.len() {
        for right in 0..all.len() {
            for seed in 0..seeds {
                jobs.push((left, right, seed));
            }
        }
    }
    let started = Instant::now();
    let outcomes = par_map(&jobs, |&(left, right, seed)| {
        let cfg = Config {
            doctrine: [all[left], all[right]],
            seed,
            ..base.clone()
        };
        // The battles already fill every core between them.
        let mut flock = Flock::new(&cfg);
        flock.threads = 1;
        flock.run()
    });

    // wins[r][c]: battles doctrine r won against doctrine c, from either side.
    let mut wins = vec![vec![0u64; all.len()]; all.len()];
    let mut left_wins = 0;
    let mut decided = 0;
    for (&(left, right, _), outcome) in jobs.iter().zip(&outcomes) {
        if let Outcome::Win(team) = outcome {
            let (winner, loser) = if *team == 0 {
                (left, right)
            } else {
                (right, left)
            };
            wins[winner][loser] += 1;
            decided += 1;
            left_wins += u64::from(*team == 0);
        }
    }

    println!(
        "{} battles, {} a side, {}x{}, {} rocks, {} seeds, {:.1} s",
        jobs.len(),
        base.size[0],
        base.width,
        base.height,
        base.rocks,
        seeds,
        started.elapsed().as_secs_f64()
    );
    println!(
        "\nwins for the row doctrine against the column doctrine, of {} battles",
        seeds * 2
    );
    println!("(the diagonal is a mirror match: a doctrine against itself)\n");
    print!("{:<10}", "");
    for d in all {
        print!("{:>10}", d.name);
    }
    println!();
    for (r, row) in wins.iter().enumerate() {
        print!("{:<10}", all[r].name);
        for won in row {
            print!("{won:>10}");
        }
        println!();
    }
    println!("\nleft side won {left_wins} of {decided} decided battles");
    Ok(())
}

/// Uneven battles, scored by each candidate formula.
///
/// A formula is a good underdog score if two sides that fight equally well
/// score even whatever their sizes. So play a doctrine against itself at
/// several size ratios and see which formula stays near 50%.
fn underdog(options: &Options) -> Result<(), String> {
    let seeds: u64 = number(options, "seeds", 12)?;
    let small: usize = number(options, "small", 150)?;
    let ratios = [1.0, 1.25, 1.5, 2.0, 3.0, 5.0, 10.0];
    let pairs: Vec<[Doctrine; 2]> = match (options.get("a"), options.get("b")) {
        (None, None) => Doctrine::ALL.into_iter().map(|d| [d, d]).collect(),
        _ => vec![base_config(options)?.doctrine],
    };

    println!(
        "{small} drones on the small side; each ratio is played {} times, half with the small",
        seeds * 2
    );
    println!("side on the left. The field grows with the fleets so crowding stays constant.");
    println!("First doctrine named is the small side's.\n");
    println!("  survivors  what the big side had left, and what the square law predicts");
    println!("  linear     the small side's score by kills against losses (50% = fought evenly)");
    println!("  square     the small side's score by the square law       (50% = fought evenly)");
    println!("  exponent   the law that would call the battle even: 1 = linear, 2 = square\n");

    for pair in pairs {
        println!("{} (small) against {} (big)", pair[0].name, pair[1].name);
        println!(
            "{:>6} {:>10} {:>9} {:>10} {:>10} {:>8} {:>8} {:>9}",
            "ratio", "sizes", "big wins", "survivors", "predicted", "linear", "square", "exponent"
        );
        for ratio in ratios {
            let big = (small as f64 * ratio).round() as usize;
            let mut jobs = Vec::new();
            for seed in 0..seeds {
                jobs.push((seed, 0usize));
                jobs.push((seed, 1usize));
            }
            let tallies = par_map(&jobs, |&(seed, small_side)| {
                let mut size = [big; 2];
                size[small_side] = small;
                let mut doctrine = [pair[1]; 2];
                doctrine[small_side] = pair[0];
                let s = ((small + big) as f32 / 1400.0).sqrt();
                let cfg = Config {
                    size,
                    doctrine,
                    width: 1024.0 * s,
                    height: 768.0 * s,
                    seed,
                    ..Config::default()
                };
                let mut flock = Flock::new(&cfg);
                flock.threads = 1;
                flock.run();
                (flock.tally(), small_side)
            });

            let n = tallies.len() as f64;
            let mean = |f: &dyn Fn(&(ksim_flock::Tally, usize)) -> f64| {
                tallies.iter().map(f).sum::<f64>() / n
            };
            let big_wins = tallies
                .iter()
                .filter(|(t, s)| t.left[1 - s] > t.left[*s])
                .count();
            let mut exponents: Vec<f64> =
                tallies.iter().filter_map(|(t, _)| t.exponent()).collect();
            exponents.sort_by(f64::total_cmp);
            let exponent = match exponents.len() {
                0 => "-".to_string(),
                len => format!("{:.2}", exponents[len / 2]),
            };
            println!(
                "{:>6} {:>10} {:>9} {:>10.0} {:>10.0} {:>7.0}% {:>7.0}% {:>9}",
                format!("{ratio}:1"),
                format!("{small}v{big}"),
                format!("{big_wins}/{}", tallies.len()),
                mean(&|(t, s)| t.left[1 - s] as f64),
                tallies[0].0.square_law_survivors(),
                mean(&|(t, s)| t.linear_share(*s)) * 100.0,
                mean(&|(t, s)| t.square_share(*s)) * 100.0,
                exponent,
            );
        }
        println!();
    }
    Ok(())
}

fn bench(options: &Options) -> Result<(), String> {
    let steps: usize = number(options, "steps", 300)?;
    let threads: Option<usize> = options
        .get("threads")
        .map(|_| number(options, "threads", 1))
        .transpose()?;
    if cfg!(debug_assertions) {
        println!("note: this is a debug build; use `cargo run --release` for real numbers\n");
    }
    let time = |flock: &mut Flock| {
        let started = Instant::now();
        for _ in 0..steps {
            flock.step();
        }
        started.elapsed().as_secs_f64() * 1000.0 / steps as f64
    };
    // The prototype's field, and one that grows with the fleet so the crowding
    // stays what it is at 700 a side.
    type Scale = fn(usize) -> f32;
    let fixed: Scale = |_| 1.0;
    let scaled: Scale = |n| (n as f32 / 700.0).sqrt();
    // The fixed field stops at 6,000: beyond that it is a solid mass of drones
    // and measures nothing but the crowding.
    let tables: [(&str, Scale, &[usize]); 2] = [
        (
            "fixed 1024x768 field (the prototype's)",
            fixed,
            &[700, 3000, 6000],
        ),
        (
            "field scaled to keep the crowding constant",
            scaled,
            &[700, 3000, 6000, 12000, 50000],
        ),
    ];
    for (title, scale, sizes) in tables {
        println!("{title}");
        println!(
            "{:>9} {:>12} {:>12} {:>12}",
            "per side", "field", "opening ms", "melee ms"
        );
        for &per_side in sizes {
            let s = scale(per_side);
            let cfg = Config {
                size: [per_side; 2],
                width: 1024.0 * s,
                height: 768.0 * s,
                ..Config::default()
            };
            let mut flock = Flock::new(&cfg);
            flock.threads = threads.unwrap_or(flock.threads);
            let opening = time(&mut flock);
            let melee = time(&mut flock);
            let field = format!("{:.0}x{:.0}", cfg.width, cfg.height);
            println!("{per_side:>9} {field:>12} {opening:>12.3} {melee:>12.3}");
        }
        println!();
    }
    println!(
        "threads: {}",
        threads.unwrap_or_else(|| Flock::new(&Config {
            size: [1; 2],
            ..Config::default()
        })
        .threads)
    );
    println!(
        "opening = first {steps} steps, melee = the next {steps}; 16.7 ms is one 60 fps frame"
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        println!("{USAGE}");
        return ExitCode::FAILURE;
    };
    let result = parse_options(rest).and_then(|options| match command.as_str() {
        "battle" => battle(&options),
        "matrix" => matrix(&options),
        "underdog" => underdog(&options),
        "bench" => bench(&options),
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        other => Err(format!("unknown command `{other}`")),
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(pairs: &[&str]) -> Options {
        parse_options(&pairs.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn options_build_a_config() {
        let cfg = base_config(&options(&[
            "--per-side",
            "50",
            "--a",
            "phalanx",
            "--fb",
            "ring",
            "--size",
            "640x480",
            "--seed",
            "9",
        ]))
        .unwrap();
        assert_eq!((cfg.size, cfg.seed), ([50, 50], 9));
        let uneven = base_config(&options(&["--per-side", "50", "--nb", "80"])).unwrap();
        assert_eq!(uneven.size, [50, 80]);
        assert_eq!((cfg.width, cfg.height), (640.0, 480.0));
        assert_eq!(cfg.doctrine[0], Doctrine::PHALANX);
        assert_eq!(cfg.formation[1], Formation::Ring);
    }

    #[test]
    fn bad_options_are_reported() {
        let strings = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(parse_options(&strings(&["seed", "1"])).is_err());
        assert!(parse_options(&strings(&["--seed"])).is_err());
        assert!(base_config(&options(&["--a", "nope"])).is_err());
        assert!(base_config(&options(&["--size", "big"])).is_err());
        assert!(base_config(&options(&["--per-side", "many"])).is_err());
    }

    #[test]
    fn par_map_keeps_order() {
        let jobs: Vec<u64> = (0..100).collect();
        assert_eq!(
            par_map(&jobs, |n| n * 2),
            jobs.iter().map(|n| n * 2).collect::<Vec<_>>()
        );
        assert!(par_map(&[] as &[u64], |n| *n).is_empty());
    }
}
