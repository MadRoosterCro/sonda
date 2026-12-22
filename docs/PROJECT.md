# Project facts

This document holds the facts about Sonda. If it disagrees with `PROCESS.md` about a
fact, this document wins.

## Purpose

Read-only diagnostics for BMW F/G-series cars over an ENET cable. Fully local.

## Stack

- Rust, edition 2021, stable toolchain.
- Cargo workspace with two crates:
  - `crates/sonda-core`: library. Protocols, allowlist, readers, recorder, simulated
    car. No user interface and no process spawning.
  - `crates/sonda-cli`: the `sonda` binary. Arguments, printing, files, Ctrl+C.
- Planned: a Tauri desktop and mobile app on top of `sonda-core`. Not started.

## Commands

Run from the repository root. A change is done when all of these pass, in this order:

    cargo check --all-targets
    cargo clippy --all-targets -- -D warnings
    cargo test
    cargo fmt --check

`cargo fmt` runs last. If it rewrites files, repeat the three checks before it.

## Architecture

- `safety`: the allowlist. The only definition of what may be sent.
- `transport`: `Car::request` is the single path to the car. It checks the allowlist
  before sending. The links check it again.
- `hsfz`, `doip`: the two wire protocols. `net`: shared socket helpers.
- `discovery`: finds the car by UDP and opens a link.
- `uds`, `pids`: reading identifiers and OBD values, and decoding them.
- `faults`, `versions`, `record`: the three readers. They return data, they do not print.
- `sim`: a simulated car used by `--sim` and by tests.
- `i18n`: English and Croatian interface strings, written next to the code that uses
  them as `tr("English", "Hrvatski")`.

## Invariants

- Nothing that changes the car is ever sent: no clearing, coding, programming,
  actuator control or security access.
- No network connection other than to the car on the local link.
- No user data in the repository: no VIN, no recordings, no reports.
- The simulated car's data is made up and is marked as simulation in every output.

## Conventions

- Everything committed is in English: code, comments, documents, commit messages.
  Croatian appears only as interface strings.
- Line length up to 100 characters (`rustfmt.toml`).
- Function length up to 60 lines, cognitive complexity up to 15 (`clippy.toml`).
- Nesting up to 3 levels of control flow inside a function. Clippy counts the `impl`
  and `fn` blocks too, so its threshold is 5.
- Comments are short and say why, not what.
- Output files: `faults_*.json`, `faults_*.txt`, `versions_*.json`, `drive_*.csv`,
  with `SIM_` in the name for simulated data. Field and column names are English.

## Dependencies

Each one needs explicit approval before it is added.

| Crate | Used by | Why |
|---|---|---|
| serde_json | core, cli | JSON reports |
| chrono | core | local timestamps |
| socket2 | core | bind sockets to the cable's interface, UDP broadcast |
| if-addrs | core | list local network interfaces |
| clap | cli | command line arguments |
| ctrlc | cli | stop a recording cleanly |

Status: approved by the owner on 2026-12-22.

## Known gaps

- DoIP is not confirmed on a real car.
- The programming date layout was not compared against ISTA.
- No duplication checker is set up yet. It would be a new dev dependency.
- No analysis of recordings and no graphical interface yet.
