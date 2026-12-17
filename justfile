# Windows: `just` runs recipes through `sh`, which Windows does not ship — put
# Git for Windows' `usr\bin` on PATH (it holds `sh.exe`) or run from Git Bash.
# (Upstream's own requirement: "sh must be available in the PATH".)

# List available recipes
default:
    @just --list

# Run CI gates (lint, typecheck, tests)
check:
    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test

# Apply formatting
fmt:
    cargo fmt

# Open the ksim window (e.g. `just run --fleet 3000`)
run *ARGS:
    cargo run --release -p ksim-shell -- {{ARGS}}

# Run one battle with no window (arguments pass through, e.g. --seed 3)
battle *ARGS:
    cargo run --release -q -p ksim-run -- battle {{ARGS}}

# Doctrine-versus-doctrine wins table, both sides
matrix *ARGS:
    cargo run --release -q -p ksim-run -- matrix {{ARGS}}

# Time the simulation step at several fleet sizes
bench *ARGS:
    cargo run --release -q -p ksim-run -- bench {{ARGS}}

# Uneven battles scored by each candidate underdog formula
underdog *ARGS:
    cargo run --release -q -p ksim-run -- underdog {{ARGS}}
