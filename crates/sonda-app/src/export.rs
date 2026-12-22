//! Tables of a read as CSV, for a spreadsheet. Column names are English in every
//! language, so a file reads the same wherever it was made.

use serde_json::Value;

/// A cell that begins with one of these is taken for a formula by spreadsheets,
/// also after blanks. A tab or a carriage return in front does the same.
const FORMULA_STARTS: [char; 4] = ['=', '+', '-', '@'];
const CONTROL_STARTS: [char; 2] = ['\t', '\r'];
/// Tells a spreadsheet the file is UTF-8, so letters outside ASCII read right.
const BYTE_ORDER_MARK: char = '\u{FEFF}';
/// Put before a hex code, so a spreadsheet keeps `08` or `123E45` as text.
const HEX_MARK: &str = "0x";
/// Between the parts of one cell that holds several.
const PART_GAP: &str = "; ";
const INCOMPLETE: &str =
    "INCOMPLETE: the engine module did not answer, so this read does not cover the whole car";
/// Put before such a cell, so it is shown as the text it is.
const TEXT_MARK: char = '\'';

const FAULT_COLUMNS: [&str; 10] = [
    "time",
    "vin",
    "module_address",
    "module",
    "code",
    "status",
    "kind",
    "status_text",
    "stored_km",
    "note",
];
const VERSION_COLUMNS: [&str; 11] = [
    "time",
    "vin",
    "module_address",
    "module",
    "programmed",
    "class",
    "id",
    "version",
    "calibration_ids",
    "check_numbers",
    "note",
];
const VALUE_COLUMNS: [&str; 8] = [
    "time", "pid", "label", "method", "column", "value", "verified", "raw",
];

// One cell: quoted when it holds a comma, a quote or a line break, and marked as
// text when a spreadsheet would run it as a formula. A number stays a number.
fn cell(text: &str) -> String {
    let risky = text.trim_start().starts_with(FORMULA_STARTS) || text.starts_with(CONTROL_STARTS);
    let formula = risky && text.trim().parse::<f64>().is_err();
    let text = if formula {
        format!("{TEXT_MARK}{text}")
    } else {
        text.to_string()
    };
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

fn line<S: AsRef<str>>(cells: &[S]) -> String {
    let cells: Vec<String> = cells.iter().map(|c| cell(c.as_ref())).collect();
    cells.join(",") + "\n"
}

// A value as a cell: text as it is, a number or yes/no written out, nothing as empty.
fn shown(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

// A hex code as a cell that stays text. Nothing stays nothing.
fn hex_code(value: &Value) -> String {
    let code = shown(value);
    if code.is_empty() {
        code
    } else {
        format!("{HEX_MARK}{code}")
    }
}

// The items of a list in one cell. A value that is not a list is shown as it is.
fn joined(value: &Value, item: fn(&Value) -> String) -> String {
    let Some(items) = value.as_array() else {
        return shown(value);
    };
    let items: Vec<String> = items.iter().map(item).collect();
    items.join(PART_GAP)
}

fn heading(columns: &[&str]) -> String {
    format!("{BYTE_ORDER_MARK}{}", line(columns))
}

// A last row that says the read is not the whole car, when the engine was silent.
fn incomplete_row(report: &Value, head: &[String], columns: usize) -> String {
    if report["engine_silent"] != true {
        return String::new();
    }
    let mut cells = head.to_vec();
    cells.resize(columns - 1, String::new());
    cells.push(INCOMPLETE.to_string());
    line(&cells)
}

// The programming date and the note of a module. A date from a software list that
// was not understood is not given as a fact: it goes into the note.
fn dated(module: &Value) -> (String, String) {
    let (date, note) = (shown(&module["date"]), shown(&module["note"]));
    if module["layout_confirmed"] == true || date.is_empty() {
        return (date, note);
    }
    let doubt = format!("software list not understood, date {date} is not confirmed");
    let parts: Vec<String> = [note, doubt]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect();
    (String::new(), parts.join(PART_GAP))
}

fn address(module: &Value) -> String {
    let address = module["address"].as_u64();
    address.map_or_else(String::new, |a| format!("0x{a:02X}"))
}

fn modules(report: &Value) -> &[Value] {
    report["modules"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

/// The faults of a report, one row each. A module without faults has one row, so
/// the file says it was read.
pub fn faults(report: &Value) -> String {
    let mut out = heading(&FAULT_COLUMNS);
    let head = [shown(&report["time"]), shown(&report["vin"])];
    for module in modules(report) {
        let place = [address(module), shown(&module["name"])];
        let note = shown(&module["note"]);
        let faults = list(module, "faults");
        if faults.is_empty() {
            let empty = [const { String::new() }; 5];
            out += &line(&[&head[..], &place, &empty, &[note]].concat());
            continue;
        }
        for fault in faults {
            let cells = [
                hex_code(&fault["code"]),
                hex_code(&fault["status"]),
                shown(&fault["kind"]),
                joined(&fault["status_text"], shown),
                shown(&fault["freeze_frame"]["km"]),
                note.clone(),
            ];
            out += &line(&[&head[..], &place, &cells].concat());
        }
    }
    out + &incomplete_row(report, &head, FAULT_COLUMNS.len())
}

/// The software of each module, one row per unit. A module without a list of units
/// has one row with what else was read.
pub fn versions(report: &Value) -> String {
    let mut out = heading(&VERSION_COLUMNS);
    let head = [shown(&report["time"]), shown(&report["vin"])];
    for module in modules(report) {
        let (date, note) = dated(module);
        let start = [address(module), shown(&module["name"]), date];
        let end = [
            joined(&module["calid"], shown),
            joined(&module["cvn"], hex_code),
            note,
        ];
        let units = list(module, "units");
        if units.is_empty() {
            let empty = [const { String::new() }; 3];
            out += &line(&[&head[..], &start, &empty, &end].concat());
        }
        for unit in units {
            let cells = [
                shown(&unit["class"]),
                hex_code(&unit["id"]),
                shown(&unit["version"]),
            ];
            out += &line(&[&head[..], &start, &cells, &end].concat());
        }
    }
    out + &incomplete_row(report, &head, VERSION_COLUMNS.len())
}

/// The live values of one read, one row per value, then the values the car did not
/// give, with nothing but their name. `time` is when they were read.
pub fn values(time: &str, reply: &Value) -> String {
    let mut out = heading(&VALUE_COLUMNS);
    for signal in list(reply, "signals") {
        let name = [
            time.to_string(),
            hex_code(&signal["pid"]),
            shown(&signal["label"]),
        ];
        let end = [shown(&signal["verified"]), hex_code(&signal["raw"])];
        let values = list(signal, "values");
        if values.is_empty() {
            // answered but not understood: the raw answer is still worth a row
            let cells = [shown(&signal["method"]), String::new(), String::new()];
            out += &line(&[&name[..], &cells, &end].concat());
        }
        for value in values {
            let cells = [
                shown(&signal["method"]),
                shown(&value["column"]),
                shown(&value["value"]),
            ];
            out += &line(&[&name[..], &cells, &end].concat());
        }
    }
    for absent in list(reply, "missing") {
        let name = [
            time.to_string(),
            hex_code(&absent["pid"]),
            shown(&absent["label"]),
        ];
        let empty = [const { String::new() }; 5];
        out += &line(&[&name[..], &empty].concat());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // The rows of a table, without the mark the file begins with.
    fn rows(csv: &str) -> Vec<&str> {
        assert!(csv.starts_with(BYTE_ORDER_MARK), "{csv}");
        csv.trim_start_matches(BYTE_ORDER_MARK).lines().collect()
    }

    #[test]
    fn a_cell_is_quoted_or_marked_only_when_it_has_to_be() {
        assert_eq!(cell("plain text"), "plain text");
        assert_eq!(cell("a,b"), "\"a,b\"");
        assert_eq!(cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(cell("two\nlines"), "\"two\nlines\"");
        // a spreadsheet must not run what the car or a file name says
        assert_eq!(cell("=SUM(A1)"), "'=SUM(A1)");
        assert_eq!(cell("@cmd"), "'@cmd");
        assert_eq!(cell("+1+1"), "'+1+1");
        assert_eq!(cell("=1,2"), "\"'=1,2\"");
        assert_eq!(cell("  =A1"), "'  =A1");
        assert_eq!(cell("\t=A1"), "'\t=A1");
        assert_eq!(cell("\rtext"), "\"'\rtext\"");
        // a negative number is a number
        assert_eq!(cell("-12.5"), "-12.5");
        assert_eq!(cell(""), "");
    }

    #[test]
    fn faults_are_one_row_each_and_a_clean_module_is_still_listed() {
        let report = json!({
            "time": "2026-12-22T18:00:00", "vin": "VIN, hidden",
            "modules": [
                { "address": 0x12, "name": "DDE", "faults": [
                    { "code": "123E45", "status": "08", "kind": "active",
                      "status_text": ["active", "stored"], "freeze_frame": { "km": 123_456 } },
                    { "code": "D01A00", "status": "2F", "kind": "stored",
                      "status_text": ["stored"], "freeze_frame": { "km": null } },
                ]},
                { "address": 0x18, "name": "EGS", "faults": [] },
                { "address": 0x29, "name": "DSC", "faults": [], "note": "refused: busy" },
            ],
        });
        let csv = faults(&report);
        let rows = rows(&csv);
        assert_eq!(rows[0], FAULT_COLUMNS.join(","));
        // codes carry a mark, so a spreadsheet does not read them as numbers
        let first = "2026-12-22T18:00:00,\"VIN, hidden\",0x12,DDE,0x123E45,0x08,active";
        assert_eq!(rows[1], format!("{first},active; stored,123456,"));
        assert!(rows[2].ends_with("0x12,DDE,0xD01A00,0x2F,stored,stored,,"));
        assert!(rows[3].ends_with("0x18,EGS,,,,,,"));
        assert!(rows[4].ends_with("0x29,DSC,,,,,,refused: busy"));
        assert_eq!(rows.len(), 5);
        // every row has as many cells as the heading; the quoted comma does not count
        let plain = csv.replace("\"VIN, hidden\"", "v");
        assert!(plain
            .lines()
            .all(|row| row.split(',').count() == FAULT_COLUMNS.len()));
        assert_eq!(faults(&json!({})), heading(&FAULT_COLUMNS));
    }

    #[test]
    fn a_read_the_engine_did_not_answer_says_so_in_its_last_row() {
        let silent = json!({
            "time": "t", "vin": "v", "engine_silent": true,
            "modules": [{ "address": 0x40, "name": "BDC", "faults": [] }],
        });
        for (csv, columns) in [
            (faults(&silent), FAULT_COLUMNS.len()),
            (versions(&silent), VERSION_COLUMNS.len()),
        ] {
            let rows = rows(&csv);
            let last = rows.last().unwrap();
            assert!(
                last.starts_with("t,v,,") && last.contains("INCOMPLETE"),
                "{last}"
            );
            assert_eq!(rows.len(), 3);
            // the note holds a comma, so it is one quoted cell at the end
            let cells = last.split(",\"").next().unwrap().split(',').count() + 1;
            assert_eq!(cells, columns);
        }
        let whole = json!({ "time": "t", "vin": "v", "engine_silent": false, "modules": [] });
        assert_eq!(rows(&faults(&whole)).len(), 1);
    }

    #[test]
    fn software_is_one_row_per_unit_with_the_module_beside_it() {
        let report = json!({
            "time": "t", "vin": "v",
            "modules": [
                { "address": 0x18, "name": "EGS", "date": "2023-04-24", "layout_confirmed": true,
                  "calid": ["A1", "B2"], "cvn": ["0F", "12345678"],
                  "units": [
                      { "class": "SWFL", "id": "00001234", "version": "001.002.003" },
                      { "class": "BTLD", "id": "00003C4D", "version": "004.005.006" },
                  ]},
                { "address": 0x0B, "name": "unknown", "note": "refused: x" },
                { "address": 0x29, "name": "DSC", "date": "2022-11-05",
                  "layout_confirmed": false, "units": [] },
            ],
        });
        let csv = versions(&report);
        let rows = rows(&csv);
        assert_eq!(rows[0], VERSION_COLUMNS.join(","));
        let egs = "t,v,0x18,EGS,2023-04-24";
        let end = "A1; B2,0x0F; 0x12345678,";
        assert_eq!(rows[1], format!("{egs},SWFL,0x00001234,001.002.003,{end}"));
        assert_eq!(rows[2], format!("{egs},BTLD,0x00003C4D,004.005.006,{end}"));
        assert_eq!(rows[3], "t,v,0x0B,unknown,,,,,,,refused: x");
        // a date from a list that was not understood is not given as the date
        let doubt = "\"software list not understood, date 2022-11-05 is not confirmed\"";
        assert_eq!(rows[4], format!("t,v,0x29,DSC,,,,,,,{doubt}"));
        assert_eq!(rows.len(), 5);
    }

    #[test]
    fn live_values_are_one_row_per_value_and_missing_ones_are_named() {
        let reply = json!({
            "signals": [
                { "pid": "0B", "label": "Boost", "method": "obd", "verified": true,
                  "raw": "410b64", "values": [
                      { "column": "boost_kpa", "value": 100.0 },
                      { "column": "x", "value": -2.5 },
                  ]},
                { "pid": "05", "label": "Flags", "method": "obd", "verified": false,
                  "raw": "00", "values": [] },
            ],
            "missing": [{ "pid": "70", "label": "Boost control" }],
        });
        let csv = values("2026-12-22T18:00:00", &reply);
        let rows = rows(&csv);
        let at = "2026-12-22T18:00:00";
        assert_eq!(rows[0], VALUE_COLUMNS.join(","));
        assert_eq!(
            rows[1],
            format!("{at},0x0B,Boost,obd,boost_kpa,100.0,true,0x410b64")
        );
        assert_eq!(rows[2], format!("{at},0x0B,Boost,obd,x,-2.5,true,0x410b64"));
        // answered but not understood: still a row, with the raw answer
        assert_eq!(rows[3], format!("{at},0x05,Flags,obd,,,false,0x00"));
        assert_eq!(rows[4], format!("{at},0x70,Boost control,,,,,"));
        assert_eq!(rows.len(), 5);
        assert!(rows
            .iter()
            .all(|row| row.split(',').count() == VALUE_COLUMNS.len()));
    }
}
