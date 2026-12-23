//! Cars Sonda knows by their VIN: the maker's three characters and the four of the
//! type code after them. The car itself gives no engine power or mass, so they come
//! from `data/cars.csv`, which is built into the program and grows row by row from
//! checked sources. A car that is not in it is simply not known.

use serde_json::{json, Value};

use crate::uds::vin_shown;

const TABLE: &str = include_str!("../data/cars.csv");

/// One row of the table. A figure that is not confirmed yet is left empty.
#[derive(Debug, PartialEq)]
pub struct Known {
    pub name: String,
    pub rated_kw: Option<f64>,
    pub mass_kg: Option<f64>,
}

impl Known {
    pub fn json(&self) -> Value {
        json!({ "name": self.name, "ratedKw": self.rated_kw, "massKg": self.mass_kg })
    }
}

fn row(line: &str) -> Option<(&str, &str, Known)> {
    let mut cells = line.split(',');
    let (wmi, code, name) = (cells.next()?, cells.next()?, cells.next()?);
    let mut figure = || cells.next().map(|cell| cell.parse::<f64>().ok());
    let (rated_kw, mass_kg) = (figure()?, figure()?);
    let known = Known {
        name: name.to_string(),
        rated_kw,
        mass_kg,
    };
    Some((wmi, code, known))
}

/// A VIN has 17 characters: the maker in the first three, the type in the next four.
const VIN_LENGTH: usize = 17;
const TYPE_START: usize = 3;
const TYPE_END: usize = 7;

fn find_in(table: &str, vin: &str) -> Option<Known> {
    // a hidden VIN still has all its characters, and the type is in the part shown
    let shown = vin_shown(vin);
    if vin.chars().count() != VIN_LENGTH || !shown.is_ascii() || shown.len() < TYPE_END {
        return None;
    }
    let rows = table.lines().skip(1).filter_map(row);
    let ours = |found: &(&str, &str, Known)| {
        found.0 == &vin[..TYPE_START] && found.1 == &vin[TYPE_START..TYPE_END]
    };
    rows.into_iter().find(ours).map(|found| found.2)
}

/// The car with this VIN, if the table has its type.
pub fn find(vin: &str) -> Option<Known> {
    find_in(TABLE, vin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wheel::{MASS_KG, RATED_KW};

    const TABLE: &str = "wmi,type_code,name,rated_kw,mass_kg,source\n\
        AAA,1B2C,Some car,100,1500,made up\n\
        AAA,9Z9Z,Other car,,1300,made up\n";

    #[test]
    fn a_car_is_known_by_its_maker_and_type_code_together() {
        let some = find_in(TABLE, "AAA1B2C0000000000").unwrap();
        assert_eq!(some.name, "Some car");
        assert_eq!((some.rated_kw, some.mass_kg), (Some(100.0), Some(1500.0)));
        let other = find_in(TABLE, "AAA9Z9Z0000000000").unwrap();
        assert_eq!((other.rated_kw, other.mass_kg), (None, Some(1300.0)));
        // the same type code from another maker is another car
        assert_eq!(find_in(TABLE, "BBB1B2C0000000000"), None);
        assert_eq!(find_in(TABLE, "AAA1B2D0000000000"), None);
    }

    #[test]
    fn the_built_in_table_is_the_one_that_is_asked() {
        let known = find("WBA5V510000000000").unwrap();
        assert_eq!(known.name, "BMW 320d (G20)");
        assert_eq!(known.rated_kw, Some(140.0));
        assert_eq!(known.json()["ratedKw"], 140.0);
        assert!(known.json()["massKg"].is_null());
        assert_eq!(find("AAA1B2C0000000000"), None);
    }

    #[test]
    fn anything_that_is_not_a_whole_vin_is_not_known() {
        assert_eq!(find_in(TABLE, ""), None);
        assert_eq!(find_in(TABLE, "AAA1B2C"), None);
        assert_eq!(find_in(TABLE, "AAA1B2C00000000000"), None);
        assert_eq!(find_in(TABLE, "AAA1B2C000000000\u{e9}"), None);
        // a hidden VIN keeps its start, and is still 17 characters
        assert!(find_in(TABLE, "AAA1B2C000•••••••").is_some());
        assert!(find_in(TABLE, "AAA1B2C000*******").is_some());
        assert_eq!(find_in(TABLE, "AAA1B2C000••••••"), None);
    }

    #[test]
    fn every_row_of_the_built_in_table_is_sound() {
        let mut keys = Vec::new();
        for line in super::TABLE.lines().skip(1) {
            assert_eq!(line.split(',').count(), 6, "{line}");
            let (wmi, code, known) = row(line).unwrap();
            assert!(
                wmi.len() == 3 && code.len() == 4 && !known.name.is_empty(),
                "{line}"
            );
            let within = |value: Option<f64>, limits: (f64, f64)| {
                value.is_none_or(|v| (limits.0..=limits.1).contains(&v))
            };
            assert!(
                within(known.rated_kw, RATED_KW) && within(known.mass_kg, MASS_KG),
                "{line}"
            );
            assert!(
                !line.split(',').nth(5).unwrap().is_empty(),
                "no source: {line}"
            );
            keys.push((wmi, code));
        }
        let count = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), count);
        assert!(super::TABLE.starts_with("wmi,type_code,name,rated_kw,mass_kg,source\n"));
    }
}
