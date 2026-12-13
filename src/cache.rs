//! `.veloce_cache/`: per-file durations for scheduling and the last failures for `--lf`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Cache {
    #[serde(skip)]
    dir: PathBuf,
    /// Seconds per test file, keyed by node id path.
    #[serde(default)]
    pub durations: BTreeMap<String, f64>,
    #[serde(default)]
    pub lastfailed: BTreeSet<String>,
}

impl Cache {
    pub fn load(rootdir: &Path) -> Cache {
        let dir = rootdir.join(".veloce_cache");
        let mut cache: Cache = fs::read_to_string(dir.join("v1.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        cache.dir = dir;
        cache
    }

    pub fn save(&self) {
        if fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        let _ = fs::write(self.dir.join(".gitignore"), "# created by veloce\n*\n");
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(self.dir.join("v1.json"), json);
        }
    }

    /// Blends new timings in so one noisy run doesn't throw off the schedule.
    pub fn record_duration(&mut self, file: &str, secs: f64) {
        let entry = self.durations.entry(file.to_string()).or_insert(secs);
        *entry = *entry * 0.3 + secs * 0.7;
    }
}
