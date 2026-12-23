//! Cars Sonda knows by their VIN: the maker's three characters and the four of the
//! type code after them. The car itself gives no engine power or mass, so they come
//! from `data/cars.csv`, which is built into the program and grows row by row from
//! checked sources. A car that is not in it is simply not known.
//!
//! A row without a maker stands for its type code under any maker: the source of
//! such a row names the type and not the VIN. A row with the maker goes first, and
//! a maker the table names nowhere gets no such row.

use serde_json::{json, Value};

use crate::uds::vin_shown;

const TABLE: &str = include_str!("../data/cars.csv");

/// One row of the table. A figure that is not confirmed yet is left empty.
#[derive(Debug, PartialEq)]
pub struct Known {
    /// The type code, which tells two cars of one name apart.
    pub code: String,
    pub name: String,
    pub rated_kw: Option<f64>,
    pub mass_kg: Option<f64>,
}

impl Known {
    pub fn json(&self) -> Value {
        json!({
            "code": self.code, "name": self.name,
            "ratedKw": self.rated_kw, "massKg": self.mass_kg,
        })
    }
}

fn row(line: &str) -> Option<(&str, &str, Known)> {
    let mut cells = line.split(',');
    let (wmi, code, name) = (cells.next()?, cells.next()?, cells.next()?);
    let mut figure = || cells.next().map(|cell| cell.parse::<f64>().ok());
    let (rated_kw, mass_kg) = (figure()?, figure()?);
    let known = Known {
        code: code.to_string(),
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
    let (maker, code) = (&vin[..TYPE_START], &vin[TYPE_START..TYPE_END]);
    let all: Vec<_> = table.lines().skip(1).filter_map(row).collect();
    // a type without a maker is not given to a maker the table does not name
    let named = all.iter().any(|found| found.0 == maker);
    let mut rows: Vec<_> = all.into_iter().filter(|found| found.1 == code).collect();
    let ours = rows.iter().position(|found| found.0 == maker);
    let any = rows.iter().position(|found| named && found.0.is_empty());
    ours.or(any).map(|at| rows.swap_remove(at).2)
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
        AAA,9Z9Z,Other car,,1300,made up\n\
        BBB,2D2D,Second maker's car,,1300,made up\n\
        ,1B2C,Any maker's car,90,1400,made up\n\
        ,7X7X,Type only,80,,made up\n";

    #[test]
    fn a_car_is_known_by_its_maker_and_type_code_together() {
        let some = find_in(TABLE, "AAA1B2C0000000000").unwrap();
        assert_eq!(some.name, "Some car");
        assert_eq!((some.rated_kw, some.mass_kg), (Some(100.0), Some(1500.0)));
        let other = find_in(TABLE, "AAA9Z9Z0000000000").unwrap();
        assert_eq!((other.rated_kw, other.mass_kg), (None, Some(1300.0)));
        // the same type code from another maker is another car
        assert_eq!(find_in(TABLE, "BBB9Z9Z0000000000"), None);
        assert_eq!(find_in(TABLE, "AAA1B2D0000000000"), None);
    }

    #[test]
    fn a_row_without_a_maker_is_its_type_under_any_maker_but_the_named_one() {
        let only = find_in(TABLE, "BBB7X7X0000000000").unwrap();
        assert_eq!(
            (only.name.as_str(), only.rated_kw),
            ("Type only", Some(80.0))
        );
        assert_eq!(
            find_in(TABLE, "BBB1B2C0000000000").unwrap().name,
            "Any maker's car"
        );
        assert_eq!(only.code, "7X7X");
        assert_eq!(find_in(TABLE, "CCC7X7X0000000000"), None);
        // the row that names the maker goes first, wherever it stands
        assert_eq!(
            find_in(TABLE, "AAA1B2C0000000000").unwrap().name,
            "Some car"
        );
        let turned = "h\n,1B2C,Any,90,1400,made up\nAAA,1B2C,Named,100,1500,made up\n";
        assert_eq!(find_in(turned, "AAA1B2C0000000000").unwrap().name, "Named");
    }

    #[test]
    fn the_built_in_table_is_the_one_that_is_asked() {
        let known = find("WBA5V510000000000").unwrap();
        assert_eq!(known.name, "BMW 320d (G20)");
        assert_eq!(known.rated_kw, Some(140.0));
        assert_eq!(known.json()["ratedKw"], 140.0);
        assert_eq!(known.json()["massKg"], 1548.0);
        assert_eq!(known.json()["code"], "5V51");
        // a type the table has without a maker
        let european = find("WBA5F710000000000").unwrap();
        assert_eq!(
            (european.name.as_str(), european.rated_kw),
            ("BMW 320i", Some(135.0))
        );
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
                [0, 3].contains(&wmi.len()) && code.len() == 4 && !known.name.is_empty(),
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
