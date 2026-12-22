//! Sonda command line.

mod check;
mod context;
mod faults;
mod pids;
mod record;
mod versions;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use sonda_core::discovery::ProtocolChoice;
use sonda_core::i18n::{detect_lang, set_lang, tr};
use sonda_core::session::Options;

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
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{}: {e}", tr("Error", "Greška"));
            ExitCode::FAILURE
        }
    }
}
