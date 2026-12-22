//! Where reports and recordings go, shared by every front end.

use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

/// `dir/faults_20261222_130509.json`, with `SIM_` added for simulated data.
pub fn output_path(dir: &Path, kind: &str, sim: bool, extension: &str) -> PathBuf {
    let sim = if sim { "SIM_" } else { "" };
    let stamp = crate::clock::file_stamp();
    dir.join(format!("{kind}_{sim}{stamp}.{extension}"))
}

/// Writes `content`, creating the folder if needed.
pub fn save(path: &Path, content: &str) -> Result<()> {
    let fail = |e: std::io::Error| Error::Io(format!("{}: {e}", path.display()));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    std::fs::write(path, content).map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simulated_data_is_marked_in_the_file_name() {
        let dir = Path::new("out");
        let real = output_path(dir, "faults", false, "json");
        let sim = output_path(dir, "faults", true, "json");
        let name = |p: &PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name(&sim).starts_with("faults_SIM_") && name(&sim).ends_with(".json"));
        assert!(name(&real).starts_with("faults_2") && !name(&real).contains("SIM"));
        assert_eq!(real.parent(), Some(dir));
    }
}
