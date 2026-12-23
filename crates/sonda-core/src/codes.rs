//! What a fault code means, from Sonda's own table of descriptions.
//!
//! The table is `data/fault_codes.csv.gz`, built into the program. It is large, so
//! it is read through from start to end for the codes that are asked about and
//! never kept in memory. A code can have several rows, one for each kind of module
//! that uses it. A fault is described only by a row about the kind of module it was
//! read from; other rows are offered as possible, never chosen. The words are the
//! table's own, in English, and are not translated.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};

use flate2::read::GzDecoder;

use crate::error::{Error, Result};
use crate::transport::{ENGINE, GEARBOX};

const TABLE: &[u8] = include_bytes!("../data/fault_codes.csv.gz");
/// The columns of the table that are read, counted from 0.
const RELEVANCE: usize = 0;
const CODE: usize = 1;
const MODULE: usize = 3;
const TEXT: usize = 4;
/// How the table marks a row whose source names the model, and one that fits it by
/// its platform or engine. Rows with neither mark belong to other models.
const NAMED: &str = "G20 named";
const LIKELY: &str = "likely";
/// How the table marks words it has only in German. Such a row is left out: Sonda
/// shows English descriptions only.
const GERMAN: &str = "[German original";
/// The engine module is a diesel or a petrol one, and the table names them apart.
const DIESEL: &[&str] = &["DDE", "SCR"];
const PETROL: &[&str] = &["DME", "Petrol engine", "ME 9", "MS4", "BMS4"];

/// The words by which the table names the kind of module at an address, in families
/// that cannot both be at it: one family for most addresses, two for the engine.
/// Empty for an address the table has no kind for.
fn families(address: u8) -> &'static [&'static [&'static str]] {
    match address {
        0x01 => &[&["Airbag", "ACSM"]],
        0x10 => &[&[
            "Gateway",
            "Network",
            "ZGW",
            "Body controller",
            "Body Modules",
            "BDC",
        ]],
        ENGINE => &[DIESEL, PETROL],
        GEARBOX => &[&["Transmission", "EGS"]],
        0x19 => &[&["transfer case", "VTG"]],
        0x29 => &[&["Brakes", "DSC", "ABS", "Tyre pressure"]],
        0x30 => &[&["Steering", "EPS"]],
        0x40 => &[&["Body controller", "Body Modules", "BDC", "FEM", "Lights"]],
        0x56 => &[&["roof", "FZD"]],
        0x5D => &[&["Driver assistance", "KAFAS"]],
        0x60 => &[&["Instrument cluster", "KOMBI"]],
        0x61 => &[&["telematics", "TCB"]],
        0x63 => &[&["Head unit"]],
        0x72 => &[&["Seats"]],
        0x78 => &[&["Climate", "IHKA"]],
        _ => &[],
    }
}

/// One row of the table for a code.
#[derive(Debug, Clone, PartialEq)]
pub struct Meaning {
    /// The kind of module the row is about, as the table words it.
    pub module: String,
    pub text: String,
    /// How well the row fits the model: 2 named, 1 likely, 0 neither.
    fit: u8,
}

/// The fields of one line of the table. A field in quotes may hold commas, and a
/// quote inside it is written twice.
fn fields(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        let field = out.last_mut().expect("there is always a field");
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            ('"', _) => quoted = !quoted,
            (',', false) => out.push(String::new()),
            _ => field.push(c),
        }
    }
    out
}

/// The code of a line, without parsing the rest of it: the second field, which
/// like the first is never in quotes.
fn code_of(line: &str) -> Option<&str> {
    line.split(',').nth(CODE)
}

fn meaning(line: &str) -> Option<Meaning> {
    let row = fields(line);
    let text = row.get(TEXT)?;
    if text.is_empty() || text.starts_with(GERMAN) {
        return None;
    }
    let relevance = row.get(RELEVANCE)?;
    let fit = match relevance {
        r if r.starts_with(NAMED) => 2,
        r if r.starts_with(LIKELY) => 1,
        _ => 0,
    };
    Some(Meaning {
        module: row.get(MODULE)?.clone(),
        text: text.clone(),
        fit,
    })
}

/// Every row of `table` for each of `codes`, which are written as the car gives
/// them: six hexadecimal digits in capitals.
fn rows_for(table: impl BufRead, codes: &[String]) -> Result<HashMap<String, Vec<Meaning>>> {
    let mut found: HashMap<String, Vec<Meaning>> = HashMap::new();
    for line in table.lines() {
        let line = line.map_err(|e| Error::Io(format!("the table of fault codes: {e}")))?;
        let Some(code) = code_of(&line).map(str::to_ascii_uppercase) else {
            continue;
        };
        if !codes.contains(&code) {
            continue;
        }
        if let Some(row) = meaning(&line) {
            found.entry(code).or_default().push(row);
        }
    }
    Ok(found)
}

/// Every row of the table for each of `codes`. A code the table does not have is
/// not in the answer.
pub fn meanings(codes: &[String]) -> Result<HashMap<String, Vec<Meaning>>> {
    if codes.is_empty() {
        return Ok(HashMap::new());
    }
    rows_for(BufReader::new(GzDecoder::new(TABLE)), codes)
}

/// The kind of module a row is about: the first part of what the table says of it.
fn kind_of(row: &Meaning) -> &str {
    row.module.split(" | ").next().unwrap_or("")
}

/// What the table says of a code for the module it was read from.
#[derive(Debug, PartialEq)]
pub enum Choice<'a> {
    /// The row that describes it.
    Row(&'a Meaning),
    /// Rows about a diesel engine and about a petrol one say different things, and
    /// the table cannot tell which the car has.
    Engine,
    /// No row is about that kind of module.
    Unknown,
}

/// Which of the families of `address` a row is about, by their places.
fn families_of(row: &Meaning, address: u8) -> Vec<usize> {
    let all = families(address);
    let named = |words: &[&str]| words.iter().any(|word| kind_of(row).contains(word));
    (0..all.len()).filter(|index| named(all[*index])).collect()
}

/// The row that describes a fault read from the module at `address`: one about that
/// kind of module, and among those the one that fits the model best. Another
/// module's words are never taken for it, and neither is one engine's for the other.
pub fn best(rows: &[Meaning], address: u8) -> Choice<'_> {
    let kinds: Vec<(&Meaning, Vec<usize>)> = rows
        .iter()
        .map(|row| (row, families_of(row, address)))
        .collect();
    let alone: Vec<_> = kinds.iter().filter(|(_, of)| of.len() == 1).collect();
    // the same words for both engines need no choosing
    let apart = |(row, of): &&(&Meaning, Vec<usize>)| {
        let differs =
            |(other, family): &&(&Meaning, Vec<usize>)| family != of && other.text != row.text;
        alone.iter().any(differs)
    };
    if alone.iter().any(apart) {
        return Choice::Engine;
    }
    let fitting = kinds.iter().filter(|(_, of)| !of.is_empty());
    // the first of equals: the table's own order
    let best = fitting.rev().max_by_key(|(row, _)| row.fit);
    best.map_or(Choice::Unknown, |(row, _)| Choice::Row(row))
}

/// The rows that are about the kind of module at `address`.
pub fn about(rows: &[Meaning], address: u8) -> Vec<&Meaning> {
    let of_kind = |row: &&Meaning| !families_of(row, address).is_empty();
    rows.iter().filter(of_kind).collect()
}

/// The engine a row is about when it is about one alone: "diesel" or "petrol".
pub fn fuel(row: &Meaning) -> Option<&'static str> {
    match families_of(row, ENGINE)[..] {
        [0] => Some("diesel"),
        [1] => Some("petrol"),
        _ => None,
    }
}

/// Rows as what a code may mean, each wording once for each kind of module.
pub fn possible<'a>(rows: impl IntoIterator<Item = &'a Meaning>) -> Vec<&'a Meaning> {
    let mut out: Vec<&Meaning> = Vec::new();
    for row in rows {
        let same = |kept: &&Meaning| kind_of(kept) == kind_of(row) && kept.text == row.text;
        if !out.iter().any(same) {
            out.push(row);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_split_at_its_commas_but_not_inside_quotes() {
        assert_eq!(fields("a,,c"), ["a", "", "c"]);
        assert_eq!(fields(r#"a,"b, c",d"#), ["a", "b, c", "d"]);
        assert_eq!(
            fields(r#"a,"say ""x"", then",d"#),
            ["a", r#"say "x", then"#, "d"]
        );
        assert_eq!(fields(""), [""]);
    }

    const SAMPLE: &str = "\
relevance,code_hex,p_code,module,definition,definition_german,causes,severity,chassis
,480763,,Seats | SM_DSC_01,A seat fault,x,,,
,480763,,Seats | SM_02,A seat fault,x,,,
,480763,,Brakes / stability control | OLD,EPBi older,x,,,
likely (shared),480763,,Brakes / stability control | IB_G2X,\"EPBi right, likely\",x,,,
likely (shared),480763,,Brakes / stability control | IB_G3X,EPBi later likely,x,,,
G20 named in source,480763,,Brakes / stability control | DSC_G20,EPBi right - short,x,,,
G20 named in source,480763,,Climate | IHKA,A climate fault,x,,,
,cd0420,,Gateway / network | ZGW,FLEXRAY controller error,x,,,
,123456,,Gateway / network | ZGW,,Nur auf Deutsch,,,
,123456,,Gateway / network | ZGW,[German original, not translated] Nur so,x,,,
likely (shared),021203,,DDE (D83BX7C0),Diesel words,x,,,
,021203,,DME/DDE,Either engine,x,,,
,021203,,Petrol engine | DME_G20,Petrol words,x,,,
,,P0100,general,No code here,x,,,
";

    fn sample(codes: &[&str]) -> HashMap<String, Vec<Meaning>> {
        let codes: Vec<String> = codes.iter().map(|code| code.to_string()).collect();
        rows_for(SAMPLE.as_bytes(), &codes).unwrap()
    }

    #[test]
    fn only_the_rows_of_the_codes_asked_about_are_kept() {
        let found = sample(&["480763", "CD0420", "123456", "FFFFFF"]);
        assert_eq!(found["480763"].len(), 7);
        assert_eq!(found["480763"][3].text, "EPBi right, likely");
        // the table's code may be in small letters; a row without English words, or
        // with German ones in their place, says nothing
        assert_eq!(found["CD0420"][0].text, "FLEXRAY controller error");
        assert!(!found.contains_key("123456"));
        assert!(!found.contains_key("FFFFFF"));
        assert_eq!(found.len(), 2);
    }

    fn text_of(choice: Choice<'_>) -> &str {
        match choice {
            Choice::Row(row) => &row.text,
            other => panic!("no row: {other:?}"),
        }
    }

    /// The address of the brakes module, as `families` has it.
    const BRAKES: u8 = 0x29;

    #[test]
    fn a_fault_is_described_only_by_a_row_about_its_own_kind_of_module() {
        let found = sample(&["480763"]);
        let rows = &found["480763"];
        assert_eq!(text_of(best(rows, BRAKES)), "EPBi right - short");
        // without the row that names the model, the one that is likely for it
        assert_eq!(text_of(best(&rows[..5], BRAKES)), "EPBi right, likely");
        // with no row marked for the model, the first of that kind
        assert_eq!(text_of(best(&rows[..3], BRAKES)), "EPBi older");
        // the words of another kind of module are never taken, nor any for a module
        // Sonda has no name for
        assert_eq!(best(&rows[..2], BRAKES), Choice::Unknown);
        assert_eq!(best(rows, ENGINE), Choice::Unknown);
        assert_eq!(best(rows, 0xEE), Choice::Unknown);
        assert_eq!(best(&[], BRAKES), Choice::Unknown);
        // "Seats" names the kind, wherever else the word stands in the row
        let seats = &found["480763"][..1];
        assert_eq!(text_of(best(seats, 0x72)), "A seat fault");
    }

    #[test]
    fn an_engine_fault_is_not_described_when_diesel_and_petrol_words_differ() {
        let found = sample(&["021203"]);
        let rows = &found["021203"];
        assert_eq!(rows.len(), 3);
        // the table cannot say which engine the car has
        assert_eq!(best(rows, ENGINE), Choice::Engine);
        // the same words for a diesel and a petrol engine are simply the words
        let same: Vec<Meaning> = ["DDE (D83BX7C0)", "Petrol engine (DME)"]
            .iter()
            .map(|module| Meaning {
                module: module.to_string(),
                text: "Boost".into(),
                fit: 0,
            })
            .collect();
        assert_eq!(text_of(best(&same, ENGINE)), "Boost");
        assert_eq!(fuel(&rows[0]), Some("diesel"));
        assert_eq!(fuel(&rows[1]), None);
        assert_eq!(fuel(&rows[2]), Some("petrol"));
        assert_eq!(about(rows, ENGINE).len(), 3);
        assert!(about(rows, 0x72).is_empty());
        // a row said of both engines sides with either
        assert_eq!(text_of(best(&rows[..2], ENGINE)), "Diesel words");
        assert_eq!(text_of(best(&rows[1..], ENGINE)), "Either engine");
        assert_eq!(text_of(best(&rows[2..], ENGINE)), "Petrol words");
    }

    #[test]
    fn every_address_with_a_name_and_a_kind_in_the_table_has_its_words() {
        for address in [
            0x01, 0x10, ENGINE, GEARBOX, 0x29, 0x30, 0x40, 0x60, 0x63, 0x72, 0x78,
        ] {
            assert!(!families(address).is_empty(), "{address:#04x}");
        }
        assert!(families(0xEE).is_empty());
        let row = |module: &str| Meaning {
            module: module.into(),
            text: "x".into(),
            fit: 0,
        };
        assert!(matches!(best(&[row("IHKA")], 0x78), Choice::Row(_)));
        assert!(matches!(best(&[row("ACSM")], 0x01), Choice::Row(_)));
        assert!(matches!(best(&[row("Network")], 0x10), Choice::Row(_)));
    }

    #[test]
    fn what_a_code_may_mean_is_listed_once_for_each_kind_of_module() {
        let found = sample(&["480763"]);
        let texts: Vec<&str> = possible(&found["480763"])
            .iter()
            .map(|row| row.text.as_str())
            .collect();
        assert_eq!(
            texts,
            [
                "A seat fault",
                "EPBi older",
                "EPBi right, likely",
                "EPBi later likely",
                "EPBi right - short",
                "A climate fault"
            ]
        );
    }

    #[test]
    fn the_built_in_table_reads_to_its_end_and_knows_a_code() {
        let codes = vec!["480763".to_string(), "000000FF".to_string()];
        let found = meanings(&codes).unwrap();
        let rows = &found["480763"];
        assert!(rows.len() >= 2);
        assert_eq!(
            text_of(best(rows, 0x29)),
            "EPBi right - Electrical short circuit"
        );
        assert_eq!(found.len(), 1);
        assert!(meanings(&[]).unwrap().is_empty());
    }
}
