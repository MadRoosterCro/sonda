//! Standard OBD PIDs (SAE J1979) and how to decode them.
//!
//! How reliable this is:
//! - Simple PIDs (coolant, rpm, speed, MAF, pedal...) use well-known formulas.
//! - Composite diesel PIDs (0x69, 0x6D, 0x70, 0x71, 0x73, 0x74, 0x7A...) start with a
//!   byte of "which fields are supported" bits, followed by the values. Their byte
//!   fields count as not confirmed unless checked on a real car, as the actual boost
//!   pressure (0x70) was. The
//!   recorder therefore also stores the raw bytes of every PID, so values can be
//!   recomputed later if a formula turns out to be wrong.

use crate::i18n::tr;

fn u16be(d: &[u8], i: usize) -> f64 {
    ((d[i] as u16) << 8 | d[i + 1] as u16) as f64
}
fn s16be(d: &[u8], i: usize) -> f64 {
    (((d[i] as u16) << 8 | d[i + 1] as u16) as i16) as f64
}
fn pct(b: u8) -> f64 {
    b as f64 * 100.0 / 255.0
}
fn kpa32(d: &[u8], i: usize) -> f64 {
    u16be(d, i) / 32.0
}
fn kpa100(d: &[u8], i: usize) -> f64 {
    u16be(d, i) * 0.01
}
fn kpa100s(d: &[u8], i: usize) -> f64 {
    s16be(d, i) * 0.01
}
fn bar10(d: &[u8], i: usize) -> f64 {
    u16be(d, i) * 0.1
}
fn p8(d: &[u8], i: usize) -> f64 {
    pct(d[i])
}
fn err8(d: &[u8], i: usize) -> f64 {
    (d[i] as f64 - 128.0) * 100.0 / 128.0
}
fn t8(d: &[u8], i: usize) -> f64 {
    d[i] as f64 - 40.0
}
fn t16(d: &[u8], i: usize) -> f64 {
    u16be(d, i) * 0.1 - 40.0
}
fn raw8(d: &[u8], i: usize) -> f64 {
    d[i] as f64
}
fn rpm10(d: &[u8], i: usize) -> f64 {
    u16be(d, i) * 10.0
}

/// The unit a column name ends with, and how it is written beside a value.
const UNITS: [(&str, &str); 11] = [
    ("_kpa", "kPa"),
    ("_bar", "bar"),
    ("_pct", "%"),
    ("_c", "\u{b0}C"),
    ("_gs", "g/s"),
    ("_kmh", "km/h"),
    ("_rpm", "min\u{207b}\u{b9}"),
    ("_nm", "Nm"),
    ("_v", "V"),
    ("_s", "s"),
    ("_lh", "l/h"),
];
/// Engine speed is the one column named by its unit alone.
const RPM_COLUMN: &str = "rpm";

/// The unit of a decoded column, taken from its name. A column that is a count or a
/// set of flags has none.
pub fn unit_of(column: &str) -> Option<&'static str> {
    let named = format!("_{RPM_COLUMN}");
    let column = if column == RPM_COLUMN { &named } else { column };
    let found = UNITS.iter().find(|(ending, _)| column.ends_with(ending));
    found.map(|(_, unit)| *unit)
}

/// One value inside a composite PID. `bit` is its "supported" bit in the first byte.
pub struct Field {
    pub bit: u8,
    pub offset: usize,
    pub width: usize,
    pub column: &'static str,
    pub decode: fn(&[u8], usize) -> f64,
    /// Whether this field was checked on a real car.
    pub confirmed: bool,
}

pub enum Decoder {
    Simple {
        column: &'static str,
        bytes: usize,
        decode: fn(&[u8]) -> f64,
    },
    Flags(&'static [Field]),
}

pub struct Pid {
    pub pid: u8,
    pub en: &'static str,
    pub hr: &'static str,
    pub decoder: Decoder,
    /// Slow values (temperatures...) are read less often.
    pub slow: bool,
    /// `false`: composite PID whose byte layout was not checked on a real car.
    pub verified: bool,
}

/// What a pull is judged by: manifold pressure, engine speed, road speed, air flow,
/// the pedal, demanded and actual torque, and rail and boost pressure. A dense
/// recording reads these on every row. Demanded and actual torque are two values
/// that the analysis pairs row by row, so they stay together.
const KEY_PIDS: [u8; 9] = [0x0B, 0x0C, 0x0D, 0x10, 0x49, 0x61, 0x62, 0x6D, 0x70];

impl Pid {
    /// Whether a dense recording reads this value on every row.
    pub fn key(&self) -> bool {
        KEY_PIDS.contains(&self.pid)
    }

    pub fn label(&self) -> &'static str {
        tr(self.en, self.hr)
    }

    /// Every column this value can decode to.
    pub fn columns(&self) -> Vec<&'static str> {
        match &self.decoder {
            Decoder::Simple { column, .. } => vec![*column],
            Decoder::Flags(fields) => fields.iter().map(|field| field.column).collect(),
        }
    }

    /// Whether everything this reply decodes to was checked on a real car. For a
    /// composite PID that depends on which fields the car put into the reply.
    pub fn verified_for(&self, d: &[u8]) -> bool {
        let Decoder::Flags(fields) = &self.decoder else {
            return self.verified;
        };
        let flags = d.first().copied().unwrap_or(0);
        let mut given = fields
            .iter()
            .filter(|f| flags & (1 << f.bit) != 0)
            .peekable();
        given.peek().is_some() && given.all(|f| f.confirmed)
    }

    /// Decoded `(column, value)` pairs. Empty if the data is too short.
    pub fn decode(&self, d: &[u8]) -> Vec<(&'static str, f64)> {
        match &self.decoder {
            Decoder::Simple {
                column,
                bytes,
                decode,
            } => {
                if d.len() >= *bytes {
                    vec![(*column, decode(d))]
                } else {
                    Vec::new()
                }
            }
            Decoder::Flags(fields) => {
                let Some(&flags) = d.first() else {
                    return Vec::new();
                };
                fields
                    .iter()
                    .filter(|f| flags & (1 << f.bit) != 0 && d.len() >= f.offset + f.width)
                    .map(|f| (f.column, (f.decode)(d, f.offset)))
                    .collect()
            }
        }
    }
}

const fn simple(
    pid: u8,
    en: &'static str,
    hr: &'static str,
    column: &'static str,
    bytes: usize,
    decode: fn(&[u8]) -> f64,
    slow: bool,
) -> Pid {
    Pid {
        pid,
        en,
        hr,
        decoder: Decoder::Simple {
            column,
            bytes,
            decode,
        },
        slow,
        verified: true,
    }
}

const fn flags(
    pid: u8,
    en: &'static str,
    hr: &'static str,
    fields: &'static [Field],
    slow: bool,
) -> Pid {
    Pid {
        pid,
        en,
        hr,
        decoder: Decoder::Flags(fields),
        slow,
        verified: false,
    }
}

/// Marks a field of a composite PID whose place and scale were checked on a real car.
const fn confirmed(field: Field) -> Field {
    Field {
        confirmed: true,
        ..field
    }
}

const fn f(
    bit: u8,
    offset: usize,
    width: usize,
    column: &'static str,
    decode: fn(&[u8], usize) -> f64,
) -> Field {
    Field {
        bit,
        offset,
        width,
        column,
        decode,
        confirmed: false,
    }
}

pub static PIDS: &[Pid] = &[
    simple(
        0x04,
        "calculated engine load",
        "izračunato opterećenje motora",
        "load_pct",
        1,
        |d| pct(d[0]),
        false,
    ),
    simple(
        0x05,
        "coolant temperature",
        "temperatura rashladne tekućine",
        "coolant_c",
        1,
        |d| d[0] as f64 - 40.0,
        true,
    ),
    simple(
        0x0B,
        "intake manifold pressure (MAP)",
        "tlak u usisnoj grani (MAP)",
        "map_kpa",
        1,
        |d| d[0] as f64,
        false,
    ),
    simple(
        0x0C,
        "engine speed",
        "okretaji motora",
        "rpm",
        2,
        |d| u16be(d, 0) / 4.0,
        false,
    ),
    simple(
        0x0D,
        "vehicle speed",
        "brzina vozila",
        "speed_kmh",
        1,
        |d| d[0] as f64,
        false,
    ),
    simple(
        0x0F,
        "intake air temperature",
        "temperatura usisnog zraka",
        "intake_c",
        1,
        |d| d[0] as f64 - 40.0,
        true,
    ),
    simple(
        0x10,
        "air flow (MAF)",
        "protok zraka (MAF)",
        "maf_gs",
        2,
        |d| u16be(d, 0) / 100.0,
        false,
    ),
    simple(
        0x11,
        "throttle position (on a diesel NOT the pedal)",
        "položaj zaklopke (kod dizela NIJE papučica)",
        "throttle_pct",
        1,
        |d| pct(d[0]),
        false,
    ),
    simple(
        0x1F,
        "time since engine start",
        "vrijeme od paljenja motora",
        "runtime_s",
        2,
        |d| u16be(d, 0),
        true,
    ),
    simple(
        0x22,
        "fuel pressure, relative (mostly petrol)",
        "tlak goriva relativno (uglavnom benzinci)",
        "rail_rel_bar",
        2,
        |d| u16be(d, 0) * 0.00079,
        false,
    ),
    simple(
        0x23,
        "fuel rail pressure",
        "tlak goriva u railu",
        "rail_bar",
        2,
        |d| bar10(d, 0),
        false,
    ),
    simple(
        0x2C,
        "EGR commanded",
        "EGR zadani",
        "egr_cmd_pct",
        1,
        |d| pct(d[0]),
        false,
    ),
    simple(
        0x2D,
        "EGR error",
        "EGR odstupanje",
        "egr_err_pct",
        1,
        |d| err8(d, 0),
        false,
    ),
    simple(
        0x33,
        "barometric pressure",
        "atmosferski tlak",
        "baro_kpa",
        1,
        |d| d[0] as f64,
        true,
    ),
    simple(
        0x42,
        "control module voltage",
        "napon upravljačke jedinice",
        "voltage_v",
        2,
        |d| u16be(d, 0) / 1000.0,
        true,
    ),
    simple(
        0x46,
        "ambient temperature",
        "vanjska temperatura",
        "ambient_c",
        1,
        |d| d[0] as f64 - 40.0,
        true,
    ),
    simple(
        0x49,
        "accelerator pedal D",
        "papučica gasa D",
        "pedal_d_pct",
        1,
        |d| pct(d[0]),
        false,
    ),
    simple(
        0x4A,
        "accelerator pedal E",
        "papučica gasa E",
        "pedal_e_pct",
        1,
        |d| pct(d[0]),
        false,
    ),
    simple(
        0x5A,
        "accelerator pedal, relative",
        "papučica gasa, relativno",
        "pedal_rel_pct",
        1,
        |d| pct(d[0]),
        false,
    ),
    simple(
        0x5C,
        "oil temperature",
        "temperatura ulja",
        "oil_c",
        1,
        |d| d[0] as f64 - 40.0,
        true,
    ),
    simple(
        0x5E,
        "fuel rate",
        "potrošnja goriva",
        "fuel_lh",
        2,
        |d| u16be(d, 0) / 20.0,
        false,
    ),
    simple(
        0x61,
        "driver demanded torque",
        "moment koji traži vozač",
        "torque_demand_pct",
        1,
        |d| d[0] as f64 - 125.0,
        false,
    ),
    simple(
        0x62,
        "actual engine torque",
        "stvarni moment motora",
        "torque_actual_pct",
        1,
        |d| d[0] as f64 - 125.0,
        false,
    ),
    simple(
        0x63,
        "engine reference torque",
        "referentni moment motora",
        "torque_ref_nm",
        2,
        |d| u16be(d, 0),
        true,
    ),
    flags(
        0x69,
        "EGR commanded/actual/error",
        "EGR zadani/stvarni/odstupanje",
        &[
            f(0, 1, 1, "egr_a_cmd_pct", p8),
            f(1, 2, 1, "egr_a_actual_pct", p8),
            f(2, 3, 1, "egr_a_err_pct", err8),
            f(3, 4, 1, "egr_b_cmd_pct", p8),
            f(4, 5, 1, "egr_b_actual_pct", p8),
            f(5, 6, 1, "egr_b_err_pct", err8),
        ],
        false,
    ),
    flags(
        0x6D,
        "fuel pressure control (rail commanded/actual)",
        "regulacija tlaka goriva (rail zadani/stvarni)",
        &[
            f(0, 1, 2, "rail_cmd_bar", bar10),
            f(1, 3, 2, "rail_actual_bar", bar10),
            f(2, 5, 1, "fuel_c", t8),
        ],
        false,
    ),
    flags(
        0x70,
        "boost pressure control (commanded/actual)",
        "regulacija tlaka punjenja (zadani/stvarni)",
        &[
            f(0, 1, 2, "boost_a_cmd_kpa", kpa32),
            // On a 2019 G20 320d at idle this read 99.6 to 103.5 kPa while the car's own
            // barometer (PID 0x33) read 99 kPa. The other fields were not in its reply.
            confirmed(f(1, 3, 2, "boost_a_actual_kpa", kpa32)),
            f(3, 5, 2, "boost_b_cmd_kpa", kpa32),
            f(4, 7, 2, "boost_b_actual_kpa", kpa32),
            f(2, 9, 1, "boost_status", raw8),
        ],
        false,
    ),
    flags(
        0x71,
        "VGT control (commanded/actual position)",
        "regulacija VGT (zadani/stvarni položaj)",
        &[
            f(0, 1, 1, "vgt_a_cmd_pct", p8),
            f(1, 2, 1, "vgt_a_actual_pct", p8),
            f(3, 3, 1, "vgt_b_cmd_pct", p8),
            f(4, 4, 1, "vgt_b_actual_pct", p8),
            f(2, 5, 1, "vgt_status", raw8),
        ],
        false,
    ),
    flags(
        0x73,
        "exhaust pressure",
        "tlak ispuha",
        &[f(0, 1, 2, "exhaust_kpa", kpa100)],
        false,
    ),
    flags(
        0x74,
        "turbocharger speed",
        "okretaji turba",
        &[
            f(0, 1, 2, "turbo_a_rpm", rpm10),
            f(1, 3, 2, "turbo_b_rpm", rpm10),
        ],
        false,
    ),
    flags(
        0x77,
        "charge air cooler temperature",
        "temperatura zraka iza interkulera",
        &[
            f(0, 1, 1, "intercooler_1_c", t8),
            f(1, 2, 1, "intercooler_2_c", t8),
        ],
        true,
    ),
    flags(
        0x78,
        "exhaust gas temperature",
        "temperatura ispušnih plinova",
        &[
            f(0, 1, 2, "egt_1_c", t16),
            f(1, 3, 2, "egt_2_c", t16),
            f(2, 5, 2, "egt_3_c", t16),
            f(3, 7, 2, "egt_4_c", t16),
        ],
        true,
    ),
    flags(
        0x7A,
        "DPF differential pressure",
        "DPF diferencijalni tlak",
        &[
            f(0, 1, 2, "dpf_delta_kpa", kpa100s),
            f(1, 3, 2, "dpf_inlet_kpa", kpa100),
            f(2, 5, 2, "dpf_outlet_kpa", kpa100),
        ],
        false,
    ),
    flags(
        0x7B,
        "DPF differential pressure, bank 2",
        "DPF diferencijalni tlak, bank 2",
        &[
            f(0, 1, 2, "dpf2_delta_kpa", kpa100s),
            f(1, 3, 2, "dpf2_inlet_kpa", kpa100),
            f(2, 5, 2, "dpf2_outlet_kpa", kpa100),
        ],
        false,
    ),
    flags(
        0x87,
        "intake manifold pressure (extended)",
        "tlak u usisnoj grani (prošireni)",
        &[
            f(0, 1, 2, "map_a_kpa", kpa32),
            f(1, 3, 2, "map_b_kpa", kpa32),
        ],
        false,
    ),
];

pub fn by_pid(pid: u8) -> Option<&'static Pid> {
    PIDS.iter().find(|p| p.pid == pid)
}

/// Rounds for output: two decimals are more than any of these sensors resolve.
/// The names of the known values that a recording with these columns holds, and of
/// those it does not: what the car gives and what it does not.
pub fn named(columns: &[&str]) -> (Vec<&'static str>, Vec<&'static str>) {
    let held = |pid: &&Pid| pid.columns().iter().any(|own| columns.contains(own));
    let (given, absent): (Vec<&Pid>, Vec<&Pid>) = PIDS.iter().partition(held);
    let names = |pids: Vec<&'static Pid>| pids.iter().map(|pid| pid.label()).collect();
    (names(given), names(absent))
}

pub fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_says_its_unit_by_how_its_name_ends() {
        assert_eq!(unit_of("boost_a_actual_kpa"), Some("kPa"));
        assert_eq!(unit_of("rpm"), Some("min\u{207b}\u{b9}"));
        assert_eq!(unit_of("turbo_a_rpm"), Some("min\u{207b}\u{b9}"));
        assert_eq!(unit_of("coolant_c"), Some("\u{b0}C"));
        assert_eq!(unit_of("runtime_s"), Some("s"));
        assert_eq!(unit_of("boost_status"), None);
        // every column a PID decodes to has a unit or is a status
        for pid in PIDS {
            for (column, _) in pid.decode(&[0xFF; 32]) {
                assert!(
                    unit_of(column).is_some() || column.ends_with("_status"),
                    "{column}"
                );
            }
        }
    }

    #[test]
    fn decodes_simple_pids() {
        assert_eq!(
            by_pid(0x0C).unwrap().decode(&[0x1A, 0xF8]),
            vec![("rpm", 1726.0)]
        );
        assert_eq!(
            by_pid(0x05).unwrap().decode(&[0x7B]),
            vec![("coolant_c", 83.0)]
        );
        assert!(by_pid(0x0C).unwrap().decode(&[0x1A]).is_empty());
    }

    #[test]
    fn composite_pid_only_gives_supported_fields() {
        // boost control: only "actual A" supported (bit 1), value 0x2000 / 32 = 256 kPa
        let d = [0b0000_0010, 0, 0, 0x20, 0x00, 0, 0, 0, 0, 0];
        assert_eq!(
            by_pid(0x70).unwrap().decode(&d),
            vec![("boost_a_actual_kpa", 256.0)]
        );
    }

    #[test]
    fn a_composite_reply_is_confirmed_only_when_every_field_in_it_is() {
        // an idle reply of that car: only "actual A", 0x0C5C / 32 = 98.875 kPa
        let d = [0x02, 0, 0, 0x0C, 0x5C, 0, 0, 0, 0, 0];
        let boost = by_pid(0x70).unwrap();
        assert_eq!(boost.decode(&d), vec![("boost_a_actual_kpa", 98.875)]);
        assert!(boost.verified_for(&d));
        // commanded A was never seen from a car, so a reply with it is not confirmed
        assert!(!boost.verified_for(&[0x03, 0, 0, 0x0C, 0x5C, 0, 0, 0, 0, 0]));
        assert!(!boost.verified_for(&[0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(!boost.verified_for(&[]));
        // rail pressure gave a plausible figure there, with nothing to check it against
        assert!(!by_pid(0x6D)
            .unwrap()
            .verified_for(&[0x02, 0, 0, 0x0E, 0x10, 0, 0, 0]));
        assert!(by_pid(0x0C).unwrap().verified_for(&[0x0E, 0x04]));
    }

    #[test]
    fn a_recording_names_what_it_holds_and_what_the_car_did_not_give() {
        let (given, absent) = named(&["rpm", "egr_a_actual_pct", "time", "raw_0C"]);
        assert_eq!(given, ["engine speed", "EGR commanded/actual/error"]);
        assert_eq!(given.len() + absent.len(), PIDS.len());
        assert!(absent.contains(&"vehicle speed"));
        assert!(!absent.contains(&"engine speed"));
        let (none, all) = named(&[]);
        assert!(none.is_empty());
        assert_eq!(all.len(), PIDS.len());
    }

    #[test]
    fn pid_numbers_and_columns_are_unique() {
        let mut pids: Vec<u8> = PIDS.iter().map(|p| p.pid).collect();
        pids.dedup();
        assert_eq!(pids.len(), PIDS.len());
        let mut columns = Vec::new();
        for p in PIDS {
            columns.extend(p.columns());
        }
        let total = columns.len();
        columns.sort();
        columns.dedup();
        assert_eq!(columns.len(), total);
    }
}
