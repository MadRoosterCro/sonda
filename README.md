# Sonda

Read-only diagnostics for BMW F/G-series cars over an ENET cable.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/faults-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/faults-light.png">
  <img src="docs/screenshots/faults-light.png" width="800" alt="The Faults view of Sonda: six modules answered, three faults listed with code, module and status, read from the simulated car">
</picture>

Sonda reads fault memory, software versions, programming dates and live engine data.
It records a drive, finds the full-throttle pulls in it and charts what the engine was
asked for against what it delivered.

- **Read only.** It cannot clear faults, code, or program anything. Every request
  passes one allowlist before it is sent.
- **Local only.** It runs entirely on your computer: no account, no server, no
  telemetry, and no network traffic except to the car.
- **Try it without a car.** A simulated car with made-up data is built in. Every
  picture on this page shows made-up data.
- **Window and command line.** Both do the same reads and write the same files.
- **English and Croatian.**

Status: early. Confirmed on one car, a 2019 G20 320d, over HSFZ. DoIP is implemented
from the public protocol description and has not been confirmed on a real car. The
window was run on macOS only; it is built and tested on Linux on every change, and was
never built on Windows. The command line has no system-specific parts.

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
  <img src="docs/screenshots/analysis-light.png" width="800" alt="The Analysis view: the list of recordings on the left; on the right the open one, with a summary of two full-throttle pulls, and the first pull charted with boost pressure 61 percent under its setpoint">
</picture>

*Analysis: a recording charted as setpoint against actual, one full-throttle pull at a
time or as a whole. A marked stretch is a place to look, not a diagnosis.*

- **Faults and software** of every module that answers, with the date each was last
  programmed.
- **Live values** as a table or as a chart that draws while the engine runs.
- **Recording** of a drive to a CSV file, and a list of recordings that can be
  searched, with removed ones kept in a Deleted folder until you erase them.
- **Analysis** of a recording: the pulls it holds, where actual stays away from the
  setpoint, and an estimate of power at the wheels once you enter the car's mass.
- **Out of the window:** every read is saved as a report and as a CSV table, a chart
  can be saved as a picture, and a read can be printed or saved as a PDF.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/live-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/live-light.png">
  <img src="docs/screenshots/live-light.png" width="800" alt="The Live values view as a chart: four picked values, boost pressure and rail pressure drawn against their setpoints">
</picture>

*Live values: up to four values drawn as they arrive.*

<img src="docs/screenshots/chart-picture.png" width="800" alt="A chart saved as a picture: pull 1 of 2 with wheel power, boost pressure, torque and positions, the deviations hatched, and one sentence naming the largest">

*A chart saved as a picture, always light, for sending to someone.*

Reports, recordings and pictures are saved to `Documents/Sonda`.

## The command line

    sonda check              find the car, connect, show the VIN
    sonda faults             read the fault memory of all modules
    sonda versions           software versions and last programming dates
    sonda versions --all     the same for every module
    sonda pids               which live values the engine module provides
    sonda record             record live engine data to CSV until Ctrl+C
    sonda sweep --module 12 --from 4000 --to 40FF
                             list which data identifiers a module answers
    sonda compare a.csv b.csv
                             what differs between two saved sweeps

Options that work with every command:

    --sim          use a simulated car with made-up data
    --lang hr      Croatian interface (default is English, or SONDA_LANG)
    --out DIR      where reports and recordings are saved (default: sonda-data)
    --hide-vin     hide the serial part of the VIN on screen and in saved files
    --ip ADDRESS   address of the car, if discovery fails
    --adapter DEV  go through an ELM327 OBD adapter at this serial device, such as
                   /dev/cu.OBDII-SerialPort, in place of the cable (macOS and
                   Linux; experimental, not tried on a car yet)

## What "read-only" means

Every request passes one allowlist before it is sent. Allowed are OBD modes 01 and 09,
session control for the default and extended sessions, reading faults, reading
identification and data, and tester present. Everything else is rejected before it
reaches the network. See `crates/sonda-core/src/safety.rs`.

## Limits

- A fault code is described from Sonda's own table, in English, and only when the
  table has the code for the kind of module it was read from. The description is a
  guide: the same code can mean something else on another model.
- The programming date comes from the module's software list. Tuning tools usually do
  not update it, so it shows the last programming with BMW's own tools.
- Sonda recognises about a thousand BMW, MINI and Rolls-Royce types by VIN, mostly
  those sold in the United States, from NHTSA's public vPIC data. For other cars you
  enter the engine power yourself, and the mass always.
- A pull is the accelerator pedal at nine tenths or more of its highest reading in the
  recording for at least two seconds. That limit, and the limits for marking a
  deviation, are Sonda's own and not BMW's.
- The power figure on the analysis view is an estimate from acceleration for the
  mass you enter. It does not know the road's slope or the wind, and is not a dyno
  run.
- Composite diesel values marked `(?)` use a byte layout that was not confirmed on a
  real car. Actual boost pressure is confirmed; EGR, rail pressure, exhaust temperatures and
  DPF pressure are not yet. Raw bytes are always recorded next to the decoded values.

## Privacy

Reports, recordings and chart pictures contain your VIN unless you use `--hide-vin`, or
"Hide VIN" in the window's settings. Turning it on later does not change files that are
already saved. They stay in the output folder on your computer. Nothing is
uploaded. Hide the VIN before you share a file or a screenshot.

## Development

The checks a change must pass, the architecture and the known gaps are in
`docs/PROJECT.md`. How work on the project is done is in `docs/PROCESS.md`. Found a
problem or read a car Sonda has not seen? Open an issue, without your VIN in it.

## License

MIT. Sonda is not affiliated with or endorsed by BMW AG.
