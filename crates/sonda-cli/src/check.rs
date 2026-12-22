//! `sonda check`: find the car, connect and show its VIN.

use std::process::ExitCode;
use std::time::Duration;

use sonda_core::discovery::discover;
use sonda_core::i18n::tr;
use sonda_core::net::local_interfaces;
use sonda_core::transport::ENGINE;
use sonda_core::uds::{engine_answers, read_vin};
use sonda_core::Result;

use crate::context::Ctx;

fn advice() -> &'static str {
    tr(
        "
What to check:
  1. Is the IGNITION ON? On G-series cars the engine, gearbox and stability
     modules only answer with the engine running.
  2. Is the ENET cable fully plugged into the OBD socket?
  3. Is the network adapter plugged into the computer, and are its lights on?
  4. Does the adapter have a 169.254.x.x address? After plugging the cable in,
     wait up to 60 seconds. The adapter must be set to DHCP.
  5. Turn Wi-Fi off and try again.
  6. Unplug the cable from the car, wait 10 seconds, plug it in, wait 30 seconds.
  7. If you know the car's IP address:   sonda check --ip 169.254.x.x
",
        "
Što provjeriti:
  1. Je li KONTAKT UPALJEN? Na G seriji motor, mjenjač i sustav stabilnosti
     odgovaraju tek kad motor radi.
  2. Je li ENET kabel do kraja utaknut u OBD utičnicu?
  3. Je li mrežni adapter utaknut u računalo i svijetle li mu lampice?
  4. Ima li adapter adresu 169.254.x.x? Nakon spajanja kabela pričekaj do
     60 sekundi. Adapter mora biti postavljen na DHCP.
  5. Isključi Wi-Fi i pokušaj ponovno.
  6. Izvadi kabel iz auta, pričekaj 10 sekundi, utakni ga, pričekaj 30 sekundi.
  7. Ako znaš IP adresu auta:   sonda check --ip 169.254.x.x
",
    )
}

/// Prints local interfaces and discovered cars. Returns false if no car was found.
fn look_for_car(ctx: &Ctx) -> bool {
    let interfaces = local_interfaces();
    for i in &interfaces {
        println!(
            "{} {} {} {}",
            tr("Interface", "Sučelje"),
            i.name,
            tr("has address", "ima adresu"),
            i.ip
        );
    }
    if interfaces.is_empty() {
        println!(
            "{}",
            tr(
                "WARNING: no network interface on this computer has a 169.254.x.x address.",
                "UPOZORENJE: nijedno mrežno sučelje na ovom računalu nema adresu 169.254.x.x.",
            )
        );
    }
    println!(
        "{}",
        tr(
            "Looking for the car (DoIP and BMW HSFZ)...",
            "Tražim auto (DoIP i BMW HSFZ)..."
        )
    );
    let vehicles = discover(Duration::from_secs(4), ctx.ip);
    for v in &vehicles {
        let protocols: Vec<&str> = v.protocols.iter().map(|p| p.name()).collect();
        println!(
            "{}: IP {}   VIN {}   {}",
            tr("Gateway found", "Pronađen gateway"),
            v.ip,
            ctx.vin_text(v.vin.as_deref()),
            protocols.join(", ")
        );
    }
    !vehicles.is_empty() || ctx.ip.is_some()
}

pub fn run(ctx: &Ctx) -> Result<ExitCode> {
    if !ctx.sim && !look_for_car(ctx) {
        println!("\n{}", tr("CAR NOT FOUND.", "AUTO NIJE PRONAĐEN."));
        println!("{}", advice());
        return Ok(ExitCode::FAILURE);
    }
    let mut session = match ctx.connect(Duration::from_secs(2)) {
        Ok(s) => s,
        Err(e) => {
            println!(
                "\n{}\n  {e}",
                tr(
                    "The car answers on the network, but the diagnostic connection failed:",
                    "Auto se javlja na mreži, ali dijagnostička veza nije uspjela:",
                )
            );
            println!("{}", advice());
            return Ok(ExitCode::FAILURE);
        }
    };
    println!(
        "\n{}: {}, {}",
        tr("Diagnostic connection open", "Dijagnostička veza otvorena"),
        session.car.link_name(),
        session.address
    );
    let engine_vin = read_vin(&mut session.car, ENGINE)?;
    println!(
        "{}  {}",
        tr("VIN from the gateway:      ", "VIN prema gatewayu:        "),
        ctx.vin_text(session.vin.as_deref())
    );
    println!(
        "{}  {}",
        tr("VIN from the engine module:", "VIN iz računala motora:    "),
        ctx.vin_text(engine_vin.as_deref())
    );
    if !engine_answers(&mut session.car)? {
        println!(
            "\n{}",
            tr(
                "The engine module does not answer. Start the engine and try again.",
                "Računalo motora ne odgovara. Upali motor i pokušaj ponovno.",
            )
        );
        return Ok(ExitCode::from(2));
    }
    if let (Some(a), Some(b)) = (&session.vin, &engine_vin) {
        if a != b {
            println!(
                "\n{}",
                tr(
                    "WARNING: the gateway and the engine module report different VINs.",
                    "PAŽNJA: gateway i računalo motora javljaju različit VIN.",
                )
            );
            return Ok(ExitCode::from(3));
        }
    }
    println!("\n{}", tr("OK - the connection works.", "OK - veza radi."));
    Ok(ExitCode::SUCCESS)
}
