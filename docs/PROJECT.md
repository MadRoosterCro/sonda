# Project facts

This document holds the facts about Sonda. If it disagrees with `PROCESS.md` about a
fact, this document wins.

## Purpose

Read-only diagnostics for BMW F/G-series cars over an ENET cable. Fully local.

## Stack

- Rust, edition 2021, stable toolchain.
- Cargo workspace with three crates:
  - `crates/sonda-core`: library. Protocols, allowlist, readers, recorder, simulated
    car. No user interface and no process spawning.
  - `crates/sonda-cli`: the `sonda` binary. Arguments, printing, files, Ctrl+C.
  - `crates/sonda-app`: the Tauri 2 app. Rust commands in `src`, the window in `ui`.
    The window is plain HTML, CSS and JavaScript: no Node, no bundler, no web fonts.
- Plain `cargo build` and `cargo run` skip the app (`default-members`), because it
  pulls in the whole GUI stack. Use `-p sonda-app` or `--workspace` to include it.

## Commands

Run from the repository root. A change is done when all of these pass, in this order:

    cargo check --workspace --all-targets
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    node --check crates/sonda-app/ui/app.js
    node --check crates/sonda-app/ui/render.js
    node --check crates/sonda-app/ui/strings.js
    cargo fmt --check

Run the app in development with `cargo run -p sonda-app`.

`cargo fmt` runs last. If it rewrites files, repeat the three checks before it.

## Architecture

- `safety`: the allowlist. The only definition of what may be sent.
- `transport`: `Car::request` is the single path to the car. It checks the allowlist
  before sending. The links check it again.
- `hsfz`, `doip`: the two wire protocols. `net`: shared socket helpers.
- `discovery`: finds the car by UDP and opens a link.
- `uds`, `pids`: reading identifiers and OBD values, and decoding them.
- `faults`, `versions`, `record`: the three readers. They return data, they do not print.
- `session`: connect to a real or simulated car and identify it. Shared by the
  command line and the app, together with `faults::collect` and `versions::collect`.
- `analysis`: reads a recording back and pairs actual with commanded values. A
  stretch is marked when actual is more than 15 % from commanded for at least 1
  second and by more than a fixed amount per value (10 kPa boost, 50 bar rail, 5
  points for percentages). These limits are assumptions of this project, not BMW
  figures.
- `progress`: the steps of a slow read (module scan, then one step per module),
  as text for the terminal and as data for the window.
- `drive`: the recording loop with automatic reconnect. `files`: names and writes
  reports. Both are shared by the command line and the app.
- `sim`: a simulated car used by `--sim` and by tests.
- `i18n`: English and Croatian interface strings, written next to the code that uses
  them as `tr("English", "Hrvatski")`.

App:

- `sonda-app/src/commands.rs`: one function per thing the window can ask for. Each
  connects, reads and returns JSON. `src/lib.rs` only exposes them to the window.
- `sonda-app/ui`: `strings.js` (interface text), `render.js` (JSON to DOM), `app.js`
  (settings, tabs, calls). Text is always inserted as text, never as HTML.
- The content security policy allows only the app's own files and the bridge to Rust.
  Object prototypes are frozen (`freezePrototype`). Settings read from storage are
  untrusted: only known keys of the right type are kept.
- Look: the Sonda design system. `ui/tokens.css`, `ui/components.css` (the `sd-`
  classes), `ui/fonts` and `ui/assets` are copied from it unchanged; change them there,
  not here. `ui/style.css` holds layout only. `ui/theme.js` sets light or dark from the
  system or from the Theme setting. `ui/trace.js` draws the charts as SVG, with no
  chart library. The Connection view lists what is checked before a read: an
  adapter with a 169.254.x.x address, the car found, the engine module answering.
  Motion is short and on transform and opacity only (entrance, button
  press, shake on an error); the owner asked for it on top of the design system, which
  allows only the live status dot. Values that refresh every second never animate.
- The interface is in English by default with Croatian as an option. The design system
  is written for Croatian only; the owner chose both languages earlier.
- Icons in `icons/` are generated from `icons/sonda-app-icon.svg` with `sips` and
  `iconutil`.

- The app saves reports and recordings to `Documents/Sonda`. Recording runs on its
  own thread and reports to the window through `record` events.

## Invariants

- Nothing that changes the car is ever sent: no clearing, coding, programming,
  actuator control or security access.
- No network connection other than to the car on the local link.
- No user data in the repository: no VIN, no recordings, no reports.
- The simulated car's data is made up and is marked as simulation in every output.

## Conventions

- Everything committed is in English: code, comments, documents, commit messages.
  Croatian appears only as interface strings.
- Line length up to 100 characters (`rustfmt.toml`). Exceptions: `ui/strings.js`, where
  one interface sentence stays on one line, the security policy string in
  `tauri.conf.json`, which JSON cannot wrap, and `ui/tokens.css` and
  `ui/components.css`, which are copied from the design system.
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
| tauri, tauri-build | app | the window and the bridge between it and Rust |
| serde | app | read the settings the window sends |

Status: the first six approved by the owner on 2026-12-22. The app's three were added
when the owner asked for the Tauri app the same day.

## Known gaps

- DoIP is not confirmed on a real car.
- The programming date layout was not compared against ISTA.
- No duplication checker is set up yet. It would be a new dev dependency.
- The app records at a fixed 5 rows per second and does not keep the computer awake
  while recording. The command line does both.
- The app was built and started on macOS only. Its window was checked in a browser
  with simulated data, not inside the app itself. Windows, Linux, iOS and Android
  builds were not tried. Mobile builds need the Tauri CLI, Xcode and Android Studio.
- The window's scripts have no automated test in the repository.
- The adapter step lists every interface with a 169.254.x.x address. It cannot tell
  whether the cable is plugged in: the adapter library reports no link state, and a
  system may keep such an address on an unplugged adapter.
- The analysis charts were tried on simulated recordings only. On the real car the
  commanded and actual values come from composite PIDs whose layout is not confirmed.
