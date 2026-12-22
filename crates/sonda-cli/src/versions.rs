//! `sonda versions`: software versions and last programming dates.

use std::process::ExitCode;

use serde_json::{json, Value};
use sonda_core::i18n::tr;
use sonda_core::transport::{ENGINE, GEARBOX};
use sonda_core::uds::scan_modules;
use sonda_core::versions::{compare, read_module, Verdict};
use sonda_core::Result;

use crate::context::{pretty, Ctx};

fn joined(value: &Value) -> String {
    let items: Vec<&str> = value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if items.is_empty() {
        "-".into()
    } else {
        items.join(", ")
    }
}

fn print_module(m: &Value) {
    println!(
        "\n== 0x{:02X}  {} ==",
        m["address"].as_u64().unwrap_or(0),
        m["name"].as_str().unwrap_or("")
    );
    println!(
        "   {} (CALID): {}",
        tr("calibration id", "oznaka kalibracije"),
        joined(&m["calid"])
    );
    println!(
        "   {} (CVN):   {}",
        tr("verification number", "kontrolni broj"),
        joined(&m["cvn"])
    );
    if let Some(note) = m.get("note").and_then(Value::as_str) {
        println!("   ({note})");
        return;
    }
    let unknown = tr("cannot interpret the date", "ne mogu protumačiti datum");
    println!(
        "   {}: {}",
        tr("last programmed", "zadnje programiranje"),
        m["date"].as_str().unwrap_or(unknown)
    );
    for unit in m["units"].as_array().into_iter().flatten() {
        println!(
            "   {:<20} {}  {}",
            unit["class"].as_str().unwrap_or(""),
            unit["id"].as_str().unwrap_or(""),
            unit["version"].as_str().unwrap_or("")
        );
    }
    if m["layout_confirmed"] != true {
        println!("   {}", tr(
            "WARNING: the answer does not have the expected length, the date is unreliable. Raw:",
            "UPOZORENJE: odgovor nije očekivane duljine, datum je nepouzdan. Sirovo:",
        ));
        println!("   {}", m["raw"].as_str().unwrap_or(""));
    }
}

fn print_verdict(verdict: &Verdict) {
    let head = tr("CONCLUSION", "ZAKLJUČAK");
    match verdict {
        Verdict::GearboxBeforeEngine { engine, gearbox } => {
            println!(
                "{head}: {} {gearbox}, {} ({engine}).",
                tr("the gearbox was programmed on", "mjenjač je programiran"),
                tr("BEFORE the engine", "PRIJE motora")
            );
            println!(
                "{}",
                tr(
                    "When the engine was last programmed, the gearbox was not touched.",
                    "Kad je motor zadnji put programiran, mjenjač nije diran.",
                )
            );
        }
        Verdict::SameDay(date) => println!(
            "{head}: {} ({date}).",
            tr(
                "engine and gearbox were programmed on the same day",
                "motor i mjenjač programirani su isti dan",
            )
        ),
        Verdict::GearboxAfterEngine { engine, gearbox } => {
            println!(
                "{head}: {} {gearbox}, {} ({engine}).",
                tr("the gearbox was programmed on", "mjenjač je programiran"),
                tr("AFTER the engine", "NAKON motora")
            );
        }
        Verdict::Unknown => println!(
            "{head}: {}",
            tr(
                "not possible, the engine or gearbox date is missing.",
                "nije moguć, nedostaje datum motora ili mjenjača.",
            )
        ),
    }
}

fn date_of(modules: &[Value], address: u8) -> Option<&str> {
    modules.iter().find(|m| m["address"] == address)?["date"].as_str()
}

pub fn run(ctx: &Ctx, all: bool) -> Result<ExitCode> {
    let mut session = ctx.connect_or_hint()?;
    let addresses = if all {
        scan_modules(&mut session.car, |_, _| {})?
    } else {
        vec![ENGINE, GEARBOX]
    };
    let mut modules = Vec::new();
    for address in addresses {
        modules.push(read_module(&mut session.car, address)?);
    }
    modules.iter().for_each(print_module);
    println!();
    print_verdict(&compare(
        date_of(&modules, ENGINE),
        date_of(&modules, GEARBOX),
    ));
    println!(
        "{}",
        tr(
            "Tuning tools usually do not update this date. It shows the last programming with \
         BMW's own tools.\nGive CALID and CVN to a dealer or tuner: a CVN that is not the \
         factory one for that CALID means the software was changed. A matching CVN is not \
         full proof that it was not.",
            "Alati za tuning ovaj datum obično ne mijenjaju. Pokazuje zadnje programiranje \
         BMW-ovim alatom.\nCALID i CVN daj ovlaštenom servisu ili tuneru: ako CVN nije \
         tvornički za tu CALID, softver je mijenjan. Isti CVN nije potpun dokaz da nije.",
        )
    );
    let result = json!({
        "time": sonda_core::clock::iso_seconds(),
        "vin": ctx.vin(session.vin.as_deref()),
        "simulation": ctx.sim,
        "modules": modules,
    });
    let path = ctx.file_path("versions", "json");
    ctx.save(&path, &pretty(&result))?;
    println!("{}: {}", tr("Saved", "Spremljeno"), path.display());
    Ok(ExitCode::SUCCESS)
}
