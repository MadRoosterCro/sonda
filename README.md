# Sonda

Read-only diagnostics for BMW F/G-series cars over an ENET cable.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/faults-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/faults-light.png">
  <img src="docs/screenshots/faults-light.png" width="800" alt="The Faults view of Sonda: six modules answered, three faults listed with code, module and status, read from the simulated car">
</picture>

Sonda reads fault memory, software versions, programming dates and live engine data.
It records a drive and charts what the engine was asked for against what it delivered.

- **Read only.** It cannot clear faults, code, or program anything. Every request
  passes one allowlist before it is sent.
- **Local only.** It runs entirely on your computer: no account, no server, no
  telemetry, and no network traffic except to the car.
- **Try it without a car.** A simulated car with made-up data is built in. Every
  picture on this page shows it.
- **Window and command line.** Both do the same reads and write the same files.
- **English and Croatian.**

Status: early. Confirmed on one car, a 2019 G20 320d, over HSFZ. DoIP is implemented
from the public protocol description and has not been confirmed on a real car. The
window was built and run on macOS only. The command line has no system-specific parts
but was not run on Windows or Linux.

## What you need

- A BMW F- or G-series car and an ENET cable (OBD to Ethernet), for a real read.
- [Rust](https://www.rust-lang.org/tools/install), to build it. There are no ready
  downloads yet.

## Get it

    git clone https://github.com/MadRoosterCro/sonda.git
    cd sonda
    cargo run -p sonda-app

The first build takes a few minutes. In the window, open Settings, turn on
"Simulated car" and press "Check connection" to look around without a car.

For the command line:

    cargo build --release
    target/release/sonda --sim faults

## With a real car

Connect the ENET cable, switch the ignition on and start the engine. On G-series cars
the engine, gearbox and stability modules only answer with the engine running. Then
check the connection first; the reads are offered once the car has answered.

## The window

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/analysis-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/analysis-light.png">
  <img src="docs/screenshots/analysis-light.png" width="800" alt="The Analysis view: the list of recordings on the left, and on the right the open one with boost pressure commanded against actual, two stretches marked as deviating by 61 percent">
</picture>

*Analysis: a recording charted as commanded against actual. A marked stretch is a
place to look, not a diagnosis.*

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/record-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/record-light.png">
  <img src="docs/screenshots/record-light.png" width="800" alt="The Recording view while recording at 5 rows per second: engine speed, road speed and coolant temperature as large readouts">
</picture>

*Recording: live values while the drive is written to a CSV file.*

Reports and recordings are saved to `Documents/Sonda`. Faults, software and live values are
also saved as CSV tables for a spreadsheet.

## The command line

    sonda check              find the car, connect, show the VIN
    sonda faults             read the fault memory of all modules
    sonda versions           software versions and last programming dates
    sonda versions --all     the same for every module
    sonda pids               which live values the engine module provides
    sonda record             record live engine data to CSV until Ctrl+C

Options that work with every command:

    --sim          use a simulated car with made-up data
    --lang hr      Croatian interface (default is English, or SONDA_LANG)
    --out DIR      where reports and recordings are saved (default: sonda-data)
    --hide-vin     hide the serial part of the VIN on screen and in saved files
    --ip ADDRESS   address of the car, if discovery fails

## What "read-only" means

Every request passes one allowlist before it is sent. Allowed are OBD modes 01 and 09,
session control for the default and extended sessions, reading faults, reading
identification and data, and tester present. Everything else is rejected before it
reaches the network. See `crates/sonda-core/src/safety.rs`.

## Limits

- Fault codes are shown in BMW's hexadecimal form. Sonda does not know what a code
  means, because BMW's descriptions are not public.
- The programming date comes from the module's software list. Tuning tools usually do
  not update it, so it shows the last programming with BMW's own tools.
- Sonda recognises about a thousand BMW, MINI and Rolls-Royce types by VIN, mostly
  those sold in the United States, from NHTSA's public vPIC data. For other cars you
  enter the engine power yourself, and the mass always.
- The power figure on the analysis view is an estimate from acceleration for the
  mass you enter. It does not know the road's slope or the wind, and is not a dyno
  run.
- Composite diesel values marked `(?)` use a byte layout that was not confirmed on a
  real car. Actual boost pressure is confirmed; EGR, rail pressure, exhaust temperatures and
  DPF pressure are not yet. Raw bytes are always recorded next to the decoded values.

## Privacy

Reports and recordings contain your VIN unless you use `--hide-vin`, or "Hide the VIN" in
the window's settings. They stay in the output folder on your computer. Nothing is
uploaded. Hide the VIN before you share a file or a screenshot.

## Development

The checks a change must pass, the architecture and the known gaps are in
`docs/PROJECT.md`. How work on the project is done is in `docs/PROCESS.md`. Found a
problem or read a car Sonda has not seen? Open an issue, without your VIN in it.

## License

MIT. Sonda is not affiliated with or endorsed by BMW AG.
