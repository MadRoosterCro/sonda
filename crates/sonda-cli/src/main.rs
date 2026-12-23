//! Sonda command line.

mod check;
mod compare;
mod context;
mod faults;
mod pids;
mod record;
mod sweep;
mod versions;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use sonda_core::discovery::ProtocolChoice;
use sonda_core::i18n::{detect_lang, set_lang, tr};
use sonda_core::session::Options;
use sonda_core::transport::{FUNCTIONAL, TESTER};

use context::Ctx;

/// Read-only diagnostics for BMW F/G-series cars over an ENET cable.
///
/// Sonda only reads. It cannot clear faults, code, or program anything, and it
/// talks to nothing but the car.
#[derive(Parser)]
#[command(name = "sonda", version)]
struct Cli {
    /// Use a simulated car instead of a real one (made-up data)
    #[arg(long, global = true)]
    sim: bool,
    /// IP address of the car, if automatic discovery fails
    #[arg(long, global = true)]
    ip: Option<Ipv4Addr>,
    /// Serial device of an ELM327 OBD adapter to use in place of the ENET cable,
    /// for example /dev/cu.OBDII-SerialPort (macOS and Linux; not tried on a car yet)
    #[arg(long, global = true, conflicts_with = "ip")]
    adapter: Option<String>,
    /// Protocol to use
    #[arg(long, global = true, value_enum, default_value = "auto")]
    protocol: Protocol,
    /// Language: en or hr (default: SONDA_LANG, otherwise en)
    #[arg(long, global = true)]
    lang: Option<String>,
    /// Folder for saved reports and recordings
    #[arg(long, global = true, default_value = "sonda-data")]
    out: PathBuf,
    /// Hide the serial part of the VIN on screen and in saved files
    #[arg(long, global = true)]
    hide_vin: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum Protocol {
    Auto,
    Hsfz,
    Doip,
}

#[derive(Subcommand)]
enum Command {
    /// Find the car, connect and show its VIN
    Check,
    /// Read the fault memory of all modules (nothing is cleared)
    Faults,
    /// Read software versions and last programming dates
    Versions {
        /// All modules, not only engine and gearbox
        #[arg(long)]
        all: bool,
    },
    /// Show which live values the engine module provides
    Pids,
    /// Record live engine data to CSV until Ctrl+C
    Record {
        /// Maximum rows per second
        #[arg(long, default_value_t = 5.0)]
        hz: f64,
        /// Stop by itself after this many seconds
        #[arg(long)]
        duration: Option<f64>,
    },
    /// List which data identifiers a module answers (read only, no names)
    Sweep {
        /// Module address in hex, for example 12 for the engine
        #[arg(long, value_parser = module_address)]
        module: u8,
        /// First identifier in hex
        #[arg(long, value_parser = hex_u16)]
        from: u16,
        /// Last identifier in hex
        #[arg(long, value_parser = hex_u16)]
        to: u16,
    },
    /// Show what differs between two saved sweeps (no car needed)
    Compare {
        /// The earlier `sweep_*.csv`
        before: PathBuf,
        /// The later `sweep_*.csv`
        after: PathBuf,
    },
}

/// One module only: not the address that reaches every module at once, and not
/// the tester's own.
fn module_address(text: &str) -> Result<u8, String> {
    let address =
        u8::from_str_radix(text.trim_start_matches("0x"), 16).map_err(|e| e.to_string())?;
    if [FUNCTIONAL, TESTER].contains(&address) {
        return Err("not the address of one module".into());
    }
    Ok(address)
}

fn hex_u16(text: &str) -> Result<u16, std::num::ParseIntError> {
    u16::from_str_radix(text.trim_start_matches("0x"), 16)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    set_lang(detect_lang(cli.lang.as_deref()));
    let protocol = match cli.protocol {
        Protocol::Auto => ProtocolChoice::Auto,
        Protocol::Hsfz => ProtocolChoice::Hsfz,
        Protocol::Doip => ProtocolChoice::Doip,
    };
    let options = Options {
        sim: cli.sim,
        ip: cli.ip,
        protocol,
        hide_vin: cli.hide_vin,
        adapter: cli.adapter,
    };
    let ctx = Ctx {
        options,
        out: cli.out,
    };
    if ctx.options.sim {
        println!(
            "{}",
            tr(
                "*** SIMULATION - no real car ***",
                "*** SIMULACIJA - nema stvarnog auta ***"
            )
        );
    }
    let result = match cli.command {
        Command::Check => check::run(&ctx),
        Command::Faults => faults::run(&ctx),
        Command::Versions { all } => versions::run(&ctx, all),
        Command::Pids => pids::run(&ctx),
        Command::Record { hz, duration } => record::run(&ctx, hz, duration),
        Command::Sweep { module, from, to } => sweep::run(&ctx, module, from..=to),
        Command::Compare { before, after } => compare::run(&ctx, &before, &after),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{}: {e}", tr("Error", "Greška"));
            ExitCode::FAILURE
        }
    }
}
