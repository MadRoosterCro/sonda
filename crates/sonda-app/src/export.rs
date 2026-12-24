//! Tables of a read as CSV, for a spreadsheet. Column names are English in every
//! language. What stands between cells and inside a number follows the language,
//! so the file opens in columns in a spreadsheet set up for that language.

use serde_json::Value;
use sonda_core::i18n::{lang, Lang};

use crate::history::LIST_GAP;

/// How a table is written: what parts the cells and what marks a number's decimals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Comma between cells, decimal point. What English spreadsheets expect.
    Point,
    /// Semicolon between cells, decimal comma. What Croatian spreadsheets expect.
    Comma,
}

impl Style {
    /// The style of the language in use.
    pub fn of_language() -> Style {
        Style::of(lang())
    }

    fn of(language: Lang) -> Style {
        match language {
            Lang::En => Style::Point,
            Lang::Hr => Style::Comma,
        }
    }

    fn gap(self) -> char {
        match self {
            Style::Point => ',',
            Style::Comma => ';',
        }
    }

    // A number the way this style writes it; anything else as `shown` gives it.
    fn number(self, value: &Value) -> String {
        let text = shown(value);
        if self == Style::Comma && value.is_number() {
            text.replace('.', ",")
        } else {
            text
        }
    }

    fn is_number(self, text: &str) -> bool {
        let text = text.trim();
        match self {
            Style::Point => text.parse::<f64>().is_ok(),
            Style::Comma => !text.contains('.') && text.replace(',', ".").parse::<f64>().is_ok(),
        }
    }
}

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
const MODULES_MISSING: &str =
    "INCOMPLETE: some modules did not answer, so this read does not cover the whole car";
/// Put before such a cell, so it is shown as the text it is.
const TEXT_MARK: char = '\'';

const FAULT_COLUMNS: [&str; 11] = [
    "time",
    "vin",
    "module_address",
    "module",
    "code",
    "description",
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
/// The compared field that holds a module's check numbers, as `history` names it.
const CVN_FIELD: &str = "cvn";
const CHANGE_COLUMNS: [&str; 11] = [
    "time",
    "vin",
    "earlier_time",
    "module_address",
    "module",
    "state",
    "field",
    "unit",
    "unit_change",
    "before",
    "now",
];
const VALUE_COLUMNS: [&str; 8] = [
    "time", "pid", "label", "method", "column", "value", "verified", "raw",
];

// One cell: quoted when it holds the style's gap, a quote or a line break, and marked
// as text when a spreadsheet would run it as a formula. A number stays a number.
fn cell(style: Style, text: &str) -> String {
    let risky = text.trim_start().starts_with(FORMULA_STARTS) || text.starts_with(CONTROL_STARTS);
    let formula = risky && !style.is_number(text);
    let text = if formula {
        format!("{TEXT_MARK}{text}")
    } else {
        text.to_string()
    };
    if text.contains([style.gap(), '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

fn line<S: AsRef<str>>(style: Style, cells: &[S]) -> String {
    let cells: Vec<String> = cells.iter().map(|c| cell(style, c.as_ref())).collect();
    cells.join(&style.gap().to_string()) + "\n"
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

fn heading(style: Style, columns: &[&str]) -> String {
    format!("{BYTE_ORDER_MARK}{}", line(style, columns))
}

// A last row that says the read is not the whole car: the engine was silent, or the
// report notes that modules are missing.
fn incomplete_row(style: Style, report: &Value, head: &[String], columns: usize) -> String {
    let said = match (
        report["engine_silent"] == true,
        report["incomplete"].is_null(),
    ) {
        (true, _) => INCOMPLETE,
        (false, false) => MODULES_MISSING,
        (false, true) => return String::new(),
    };
    let mut cells = head.to_vec();
    cells.resize(columns - 1, String::new());
    cells.push(said.to_string());
    line(style, &cells)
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
pub fn faults(style: Style, report: &Value) -> String {
    let mut out = heading(style, &FAULT_COLUMNS);
    let head = [shown(&report["time"]), shown(&report["vin"])];
    for module in modules(report) {
        let place = [address(module), shown(&module["name"])];
        let note = shown(&module["note"]);
        let faults = list(module, "faults");
        if faults.is_empty() {
            let empty = [const { String::new() }; 6];
            out += &line(style, &[&head[..], &place, &empty, &[note]].concat());
            continue;
        }
        for fault in faults {
            let cells = [
                hex_code(&fault["code"]),
                shown(&fault["meaning"]["text"]),
                hex_code(&fault["status"]),
                shown(&fault["kind"]),
                joined(&fault["status_text"], shown),
                style.number(&fault["freeze_frame"]["km"]),
                note.clone(),
            ];
            out += &line(style, &[&head[..], &place, &cells].concat());
        }
    }
    out + &incomplete_row(style, report, &head, FAULT_COLUMNS.len())
}

/// The software of each module, one row per unit. A module without a list of units
/// has one row with what else was read.
pub fn versions(style: Style, report: &Value) -> String {
    let mut out = heading(style, &VERSION_COLUMNS);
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
            out += &line(style, &[&head[..], &start, &empty, &end].concat());
        }
        for unit in units {
            let cells = [
                shown(&unit["class"]),
                hex_code(&unit["id"]),
                shown(&unit["version"]),
            ];
            out += &line(style, &[&head[..], &start, &cells, &end].concat());
        }
    }
    out + &incomplete_row(style, report, &head, VERSION_COLUMNS.len())
}

/// What differs between a software read and the one before it, as `compared` holds
/// it: one row per field that differs, and one row for a module with none, so every
/// module the two reads share is there with its state.
pub fn changes(style: Style, report: &Value, compared: &Value) -> String {
    let mut out = heading(style, &CHANGE_COLUMNS);
    let head = [
        shown(&report["time"]),
        shown(&report["vin"]),
        shown(&compared["time"]),
    ];
    for module in modules(compared) {
        let start = [
            address(module),
            shown(&module["name"]),
            shown(&module["state"]),
        ];
        let fields = list(module, "fields");
        if fields.is_empty() {
            let empty = [const { String::new() }; 5];
            out += &line(style, &[&head[..], &start, &empty].concat());
        }
        for field in fields {
            let named = ["kind", "label", "unit"].map(|key| shown(&field[key]));
            let sides = ["before", "now"].map(|key| changed_side(field, key));
            out += &line(style, &[&head[..], &start, &named, &sides].concat());
        }
    }
    out + &incomplete_row(style, report, &head, CHANGE_COLUMNS.len())
}

// One side of a compared field as a cell. Check numbers are hex codes and stay
// text, each of them, as in the table of the read itself.
fn changed_side(field: &Value, side: &str) -> String {
    let text = shown(&field[side]);
    if field["kind"] != CVN_FIELD || text.is_empty() {
        return text;
    }
    let codes = text.split(LIST_GAP).map(|code| format!("{HEX_MARK}{code}"));
    codes.collect::<Vec<String>>().join(PART_GAP)
}

/// The live values of one read, one row per value, then the values the car did not
/// give, with nothing but their name. `time` is when they were read.
pub fn values(style: Style, time: &str, reply: &Value) -> String {
    let mut out = heading(style, &VALUE_COLUMNS);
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
            out += &line(style, &[&name[..], &cells, &end].concat());
        }
        for value in values {
            let cells = [
                shown(&signal["method"]),
                shown(&value["column"]),
                style.number(&value["value"]),
            ];
            out += &line(style, &[&name[..], &cells, &end].concat());
        }
    }
    for absent in list(reply, "missing") {
        let name = [
            time.to_string(),
            hex_code(&absent["pid"]),
            shown(&absent["label"]),
        ];
        let empty = [const { String::new() }; 5];
        out += &line(style, &[&name[..], &empty].concat());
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
        assert_eq!(cell(Style::Point, "plain text"), "plain text");
        assert_eq!(cell(Style::Point, "a,b"), "\"a,b\"");
        assert_eq!(cell(Style::Point, "say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(cell(Style::Point, "two\nlines"), "\"two\nlines\"");
        // a spreadsheet must not run what the car or a file name says
        assert_eq!(cell(Style::Point, "=SUM(A1)"), "'=SUM(A1)");
        assert_eq!(cell(Style::Point, "@cmd"), "'@cmd");
        assert_eq!(cell(Style::Point, "+1+1"), "'+1+1");
        assert_eq!(cell(Style::Point, "=1,2"), "\"'=1,2\"");
        assert_eq!(cell(Style::Point, "  =A1"), "'  =A1");
        assert_eq!(cell(Style::Point, "\t=A1"), "'\t=A1");
        assert_eq!(cell(Style::Point, "\rtext"), "\"'\rtext\"");
        // a negative number is a number
        assert_eq!(cell(Style::Point, "-12.5"), "-12.5");
        assert_eq!(cell(Style::Point, ""), "");
    }

    #[test]
    fn faults_are_one_row_each_and_a_clean_module_is_still_listed() {
        let report = json!({
            "time": "2026-12-22T18:00:00", "vin": "VIN, hidden",
            "modules": [
                { "address": 0x12, "name": "DDE", "faults": [
                    { "code": "123E45", "status": "08", "kind": "active",
                      "meaning": { "text": "=EGR, stuck", "module": "DDE" },
                      "status_text": ["active", "stored"], "freeze_frame": { "km": 123_456 } },
                    { "code": "D01A00", "status": "2F", "kind": "stored",
                      "status_text": ["stored"], "freeze_frame": { "km": null } },
                ]},
                { "address": 0x18, "name": "EGS", "faults": [] },
                { "address": 0x29, "name": "DSC", "faults": [], "note": "refused: busy" },
            ],
        });
        let csv = faults(Style::Point, &report);
        let rows = rows(&csv);
        assert_eq!(rows[0], FAULT_COLUMNS.join(","));
        // codes carry a mark, so a spreadsheet does not read them as numbers
        // what the code means is text even when it starts like a formula
        let first = "2026-12-22T18:00:00,\"VIN, hidden\",0x12,DDE,0x123E45,\"'=EGR, stuck\"";
        assert_eq!(
            rows[1],
            format!("{first},0x08,active,active; stored,123456,")
        );
        assert!(rows[2].ends_with("0x12,DDE,0xD01A00,,0x2F,stored,stored,,"));
        assert!(rows[3].ends_with("0x18,EGS,,,,,,,"));
        assert!(rows[4].ends_with("0x29,DSC,,,,,,,refused: busy"));
        assert_eq!(rows.len(), 5);
        // every row has as many cells as the heading; the quoted comma does not count
        let plain = csv
            .replace("\"VIN, hidden\"", "v")
            .replace("\"'=EGR, stuck\"", "d");
        assert!(plain
            .lines()
            .all(|row| row.split(',').count() == FAULT_COLUMNS.len()));
        assert_eq!(
            faults(Style::Point, &json!({})),
            heading(Style::Point, &FAULT_COLUMNS)
        );
    }

    #[test]
    fn a_read_the_engine_did_not_answer_says_so_in_its_last_row() {
        let silent = json!({
            "time": "t", "vin": "v", "engine_silent": true,
            "modules": [{ "address": 0x40, "name": "BDC", "faults": [] }],
        });
        for (csv, columns) in [
            (faults(Style::Point, &silent), FAULT_COLUMNS.len()),
            (versions(Style::Point, &silent), VERSION_COLUMNS.len()),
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
        assert_eq!(rows(&faults(Style::Point, &whole)).len(), 1);
        // a read noted as missing modules says it in the same way
        let mut partial = whole.clone();
        partial["incomplete"] = json!({ "dropped": true });
        let table = faults(Style::Point, &partial);
        assert!(rows(&table).last().unwrap().contains(MODULES_MISSING));
        // the engine's silence is the stronger thing to say
        partial["engine_silent"] = json!(true);
        let table = faults(Style::Point, &partial);
        assert!(rows(&table).last().unwrap().contains(INCOMPLETE));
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
        let csv = versions(Style::Point, &report);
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
    fn the_croatian_style_parts_cells_by_semicolon_and_writes_a_decimal_comma() {
        let reply = json!({
            "signals": [{ "pid": "0B", "label": "a;b, c", "method": "obd", "verified": true,
                "raw": "41", "values": [
                    { "column": "x", "value": -2.5 },
                    { "column": "1.5", "value": 7 },
                    { "column": "y", "value": "v1.5" },
                ]}],
        });
        assert_eq!(Style::of(Lang::Hr), Style::Comma);
        assert_eq!(Style::of(Lang::En), Style::Point);
        let csv = values(Style::Comma, "t", &reply);
        let rows = rows(&csv);
        assert_eq!(rows[0], VALUE_COLUMNS.join(";"));
        // a negative number stays a number, and only the gap of this style is quoted
        assert_eq!(rows[1], "t;0x0B;\"a;b, c\";obd;x;-2,5;true;0x41");
        // text is left as it is: only a number gets the comma
        assert_eq!(rows[2], "t;0x0B;\"a;b, c\";obd;1.5;7;true;0x41");
        assert!(rows[3].ends_with(";y;v1.5;true;0x41"));
        // what would run as a formula is still marked
        assert_eq!(cell(Style::Comma, "-1.5"), "'-1.5");
        assert_eq!(cell(Style::Comma, "=1;2"), "\"'=1;2\"");
        assert_eq!(cell(Style::Point, "-1,5"), "\"'-1,5\"");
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
        let csv = values(Style::Point, "2026-12-22T18:00:00", &reply);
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

    #[test]
    fn what_differs_between_two_software_reads_is_a_row_per_field() {
        let field = json!({
            "kind": "unit", "label": "SWFL A1", "unit": null, "before": "1.0", "now": "1.1",
        });
        let added = json!({
            "kind": "unit", "label": "SWFL A2", "unit": "new", "before": null, "now": "0.4",
        });
        let compared = json!({ "time": "2026-12-21T10:00:00", "modules": [
            { "address": 18, "name": "EGS", "state": "changed", "fields": [field, added] },
            { "address": 24, "name": "DSC", "state": "same", "fields": [] },
        ]});
        let mut report = json!({ "time": "2026-12-24T09:00:00", "vin": "TESTCAR0000000001" });
        let csv = changes(Style::Point, &report, &compared);
        // check numbers stay text, each of them, and a cut read says so in a last row
        let sums = json!({ "kind": "cvn", "before": "00123456, 0012E456", "now": null });
        let checked = json!({ "modules": [{ "address": 18, "fields": [sums] }] });
        report["engine_silent"] = json!(true);
        let cut = changes(Style::Point, &report, &checked);
        assert!(rows(&cut)[1].ends_with(",cvn,,,0x00123456; 0x0012E456,"));
        assert!(rows(&cut)[2].contains(INCOMPLETE));
        assert_eq!(rows(&cut).len(), 3);
        let head = "2026-12-24T09:00:00,TESTCAR0000000001,2026-12-21T10:00:00";
        assert_eq!(
            rows(&csv),
            [
                CHANGE_COLUMNS.join(","),
                format!("{head},0x12,EGS,changed,unit,SWFL A1,,1.0,1.1"),
                format!("{head},0x12,EGS,changed,unit,SWFL A2,new,,0.4"),
                format!("{head},0x18,DSC,same,,,,,"),
            ]
        );
    }
}
