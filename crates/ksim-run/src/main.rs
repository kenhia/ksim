//! Headless runner: play battles without a window.
//!
//! ```text
//! ksim-run battle [--seed N] [--per-side N] [--a NAME] [--b NAME]
//!                 [--fa NAME] [--fb NAME] [--rocks N] [--size WxH]
//! ksim-run matrix [--seeds N] [--per-side N] [--rocks N] [--size WxH]
//! ksim-run bench  [--steps N]
//! ```

use ksim_flock::{Config, Doctrine, Flock, Formation, Outcome, DT};
use std::collections::HashMap;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

const USAGE: &str = "\
usage: ksim-run <battle|matrix|bench> [options]

  battle   play one battle and print the result
           --seed N  --per-side N  --rocks N  --size WxH
           --a NAME --b NAME     doctrine for the left and right side
           --fa NAME --fb NAME   formation for the left and right side
  matrix   every doctrine against every other, both sides, over many seeds
           --seeds N  --per-side N  --rocks N  --size WxH
  bench    milliseconds per step at several fleet sizes (build with --release)
           --steps N

doctrines:  Swarm Phalanx Pincer Skirmish
formations: Block Wall Wedge Column Wings Squadrons Scatter Ring Core";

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
        per_side: number(options, "per-side", 700)?,
        rocks: number(options, "rocks", 0)?,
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
    for (key, slot) in [("a", 0), ("b", 1)] {
        if let Some(name) = options.get(key) {
            cfg.doctrine[slot] =
                Doctrine::from_name(name).ok_or_else(|| format!("unknown doctrine `{name}`"))?;
        }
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
    let started = Instant::now();
    let outcome = flock.run();
    let wall = started.elapsed().as_secs_f64();
    let steps = f64::from((flock.time / DT).round());

    let side = |t: usize| format!("{} / {}", cfg.doctrine[t].name, cfg.formation[t].name());
    println!(
        "left   {:<22} {:>6} of {} left",
        side(0),
        flock.count[0],
        cfg.per_side
    );
    println!(
        "right  {:<22} {:>6} of {} left",
        side(1),
        flock.count[1],
        cfg.per_side
    );
    println!(
        "field  {}x{}, {} rocks, seed {}",
        cfg.width, cfg.height, cfg.rocks, cfg.seed
    );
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
    println!("check  {:016x}", flock.checksum());
    Ok(())
}

fn matrix(options: &Options) -> Result<(), String> {
    let seeds: u64 = number(options, "seeds", 8)?;
    let base = Config {
        per_side: number(options, "per-side", 300)?,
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
        Flock::new(&cfg).run()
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
        base.per_side,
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

fn bench(options: &Options) -> Result<(), String> {
    let steps: usize = number(options, "steps", 300)?;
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
                per_side,
                width: 1024.0 * s,
                height: 768.0 * s,
                ..Config::default()
            };
            let mut flock = Flock::new(&cfg);
            let opening = time(&mut flock);
            let melee = time(&mut flock);
            let field = format!("{:.0}x{:.0}", cfg.width, cfg.height);
            println!("{per_side:>9} {field:>12} {opening:>12.3} {melee:>12.3}");
        }
        println!();
    }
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
        assert_eq!((cfg.per_side, cfg.seed), (50, 9));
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
