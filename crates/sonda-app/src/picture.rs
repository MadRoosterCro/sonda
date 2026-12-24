//! Saving a chart the window drew as a picture (PNG) beside the recordings. The
//! window sends the finished picture; nothing here talks to the car.

use std::path::Path;

use serde_json::{json, Value};
use sonda_core::files::output_path;
use sonda_core::i18n::{detect_lang, set_lang, tr};

use crate::recordings::{self, file_name, hold_free_name};

/// How every PNG file starts, from the PNG specification.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
/// Far above a chart of four panels, and small enough to hold in memory.
const MAX_BYTES: usize = 16 * 1024 * 1024;
/// The picture of a recording is named after it, so the two stand side by side.
const PREFIX: &str = "chart_";
/// The picture of the live chart is named after the moment it was saved.
const LIVE_KIND: &str = "chart_live";
const EXTENSION: &str = "png";
const RECORDING_SUFFIX: &str = ".csv";

/// The file name of a picture: of the chart of `recording`, or of the live chart
/// when there is none. `sim` says whether the live values were simulated; a
/// recording carries that in its own name.
/// A pull is numbered from one; a recording has far fewer than this many.
const PULL_MOST: u32 = 999;

/// The speed ranges a timed run can be of, as a picture is named after "_a"
/// (`RANGES` in the core's `timers.rs`, `RUN_NAME` in `ui/accel.js`).
const RUN_NAMES: [&str; 3] = ["0-100", "80-120", "100-200"];

/// What of a recording a picture shows: all of it, the one pull of this number,
/// or the one timed run through this range.
#[derive(Clone, Copy)]
pub enum Part<'a> {
    Whole,
    Pull(u32),
    Run(&'a str),
}

impl<'a> Part<'a> {
    /// From what the window sends: a pull's number, a run's range, or neither.
    pub fn of(pull: Option<u32>, run: Option<&'a str>) -> Result<Self, String> {
        match (pull, run) {
            (None, None) => Ok(Part::Whole),
            (Some(pull), None) => Ok(Part::Pull(pull)),
            (None, Some(run)) => Ok(Part::Run(run)),
            _ => Err(tr("not one part of a recording", "nije jedan dio snimke").into()),
        }
    }
}

fn name_of(
    folder: &Path,
    recording: Option<&str>,
    part: Part,
    sim: bool,
) -> Result<String, String> {
    let Some(recording) = recording else {
        return Ok(file_name(&output_path(folder, LIVE_KIND, sim, EXTENSION)));
    };
    if !recordings::is_name(recording) {
        return Err(tr("not a recording", "nije snimka").into());
    }
    let stamp = recording
        .trim_start_matches(recordings::PREFIX)
        .trim_end_matches(RECORDING_SUFFIX);
    match part {
        Part::Whole => Ok(format!("{PREFIX}{stamp}.{EXTENSION}")),
        Part::Pull(pull) if (1..=PULL_MOST).contains(&pull) => {
            Ok(format!("{PREFIX}{stamp}_p{pull:02}.{EXTENSION}"))
        }
        Part::Pull(_) => Err(tr("not a pull", "nije vuča").into()),
        Part::Run(run) if RUN_NAMES.contains(&run) => {
            Ok(format!("{PREFIX}{stamp}_a{run}.{EXTENSION}"))
        }
        Part::Run(_) => Err(tr("not a timed range", "nije mjereni raspon").into()),
    }
}

/// Writes the picture into `folder` under a name no file there has, so nothing is
/// replaced. Answers the saved file and the time, as the other saves do.
pub fn save(
    lang: &str,
    folder: &Path,
    (recording, part): (Option<&str>, Part),
    sim: bool,
    bytes: &[u8],
) -> Result<Value, String> {
    set_lang(detect_lang(Some(lang)));
    if !bytes.starts_with(&PNG_SIGNATURE) || bytes.len() > MAX_BYTES {
        return Err(tr(
            "not a picture Sonda drew",
            "nije slika koju je Sonda nacrtala",
        )
        .into());
    }
    let name = name_of(folder, recording, part, sim)?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let held = hold_free_name(folder, &name, "")?;
    if let Err(e) = std::fs::write(&held, bytes) {
        // the empty file that held the name must not stay as a false picture
        let _ = std::fs::remove_file(&held);
        return Err(e.to_string());
    }
    Ok(json!({
        "saved": [held.to_string_lossy()],
        "savedAt": sonda_core::clock::iso_seconds(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Out;

    fn picture() -> Vec<u8> {
        [PNG_SIGNATURE.as_slice(), b"drawn"].concat()
    }

    fn saved(reply: &Value) -> String {
        file_name(Path::new(reply["saved"][0].as_str().unwrap()))
    }

    #[test]
    fn a_picture_of_a_timed_run_is_named_after_its_range() {
        let folder = Path::new("x");
        let of = |part| name_of(folder, Some("drive_20261222_182426.csv"), part, false);
        // and one timed run by its range, which must be one the core times
        assert_eq!(
            of(Part::Run("80-120")).unwrap(),
            "chart_20261222_182426_a80-120.png"
        );
        assert!(of(Part::Run("80-121")).is_err() && of(Part::Run("../x")).is_err());
        assert!(Part::of(Some(1), Some("0-100")).is_err());
        assert!(matches!(
            Part::of(None, Some("0-100")),
            Ok(Part::Run("0-100"))
        ));
        assert!(matches!(Part::of(Some(3), None), Ok(Part::Pull(3))));
        assert!(matches!(Part::of(None, None), Ok(Part::Whole)));
    }

    #[test]
    fn a_picture_is_named_after_its_recording() {
        let folder = Path::new("x");
        let name = |recording| name_of(folder, Some(recording), Part::Whole, false);
        assert_eq!(
            name("drive_20261222_182426.csv").unwrap(),
            "chart_20261222_182426.png"
        );
        // the recording's own name says it was simulated, whatever the setting is now
        let simulated = name("drive_SIM_20261222_205240.csv").unwrap();
        assert_eq!(simulated, "chart_SIM_20261222_205240.png");
        assert!(name("../drive_a.csv").is_err());
        assert!(name("faults_20261222_182303.json").is_err());
        // one pull of a recording is told apart by its number
        let of = |part| name_of(folder, Some("drive_20261222_182426.csv"), part, false);
        let pull = |pull| of(Part::Pull(pull));
        assert_eq!(pull(7).unwrap(), "chart_20261222_182426_p07.png");
        assert_eq!(pull(113).unwrap(), "chart_20261222_182426_p113.png");
        assert!(pull(0).is_err() && pull(1000).is_err());
        let live = name_of(folder, None, Part::Whole, false).unwrap();
        assert!(live.starts_with("chart_live_2") && live.ends_with(".png"));
        assert!(name_of(folder, None, Part::Whole, true)
            .unwrap()
            .starts_with("chart_live_SIM_"));
    }

    #[test]
    fn a_second_picture_of_one_recording_gets_its_own_name() {
        let out = Out::new("picture-twice");
        let recording = Some("drive_20200101_000000.csv");
        let first = save("en", &out.0, (recording, Part::Whole), false, &picture()).unwrap();
        let second = save("en", &out.0, (recording, Part::Whole), false, &picture()).unwrap();
        assert_eq!(saved(&first), "chart_20200101_000000.png");
        assert_eq!(saved(&second), "chart_20200101_000000-2.png");
        assert_eq!(std::fs::read(out.0.join(saved(&first))).unwrap(), picture());
        assert!(first["savedAt"].is_string());
    }

    #[test]
    fn only_a_png_of_a_fair_size_is_written() {
        let out = Out::new("picture-refused");
        let refused = |bytes: &[u8]| save("en", &out.0, (None, Part::Whole), false, bytes).is_err();
        assert!(refused(b"not a picture"));
        assert!(refused(&[]));
        let mut large = picture();
        large.resize(MAX_BYTES + 1, 0);
        assert!(refused(&large));
        // a refusal leaves nothing behind, not even the folder
        assert!(!out.0.exists());
        large.truncate(MAX_BYTES);
        assert!(!refused(&large));
    }
}
