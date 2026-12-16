//! Flocking drone combat: two fleets of drones that flock, dogfight and win or
//! lose on local superiority.
//!
//! This crate is the headless simulation core and must never depend on a
//! window or a GPU, so it can run in tests, benchmarks and balance sweeps.
//!
//! It is an empty scaffold. The rules to port live in `poc/flock.html` and are
//! written up in `docs/flock-poc.md`; sprint 001 ports them here.
