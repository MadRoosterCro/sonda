# Sonda

Read-only diagnostics for BMW F/G-series cars over an ENET cable.

Sonda reads fault memory, software versions, programming dates and live engine data.
It cannot clear faults, code, or program anything. It runs entirely on your computer:
no account, no server, no telemetry, and no network traffic except to the car.

Status: early. Confirmed on one car, a 2019 G20 320d, over HSFZ. DoIP is implemented
from the public protocol description and has not been confirmed on a real car.

## Build

    cargo build --release

The program is `target/release/sonda`.

## Use

Connect the ENET cable, switch the ignition on and start the engine. On G-series cars
the engine, gearbox and stability modules only answer with the engine running.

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

Try it without a car:

    sonda --sim faults

## App

There is also a window version, built with Tauri. It is early: it checks the
connection, reads faults, software versions and live values, records a drive, and
charts a recording: what the engine was asked for against what it delivered.
Reports and recordings are saved to `Documents/Sonda`.

    cargo run -p sonda-app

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
- Composite diesel values marked `(?)` use a byte layout that was not confirmed on a
  real car. Raw bytes are always recorded next to the decoded values.

## Privacy

Reports and recordings contain your VIN unless you use `--hide-vin`. They stay in the
output folder on your computer. Nothing is uploaded.

## Project documents

- `docs/PROJECT.md`: facts about the project (stack, commands, architecture).
- `docs/PROCESS.md`: how work on the project is done.

## License

MIT. Sonda is not affiliated with or endorsed by BMW AG.
