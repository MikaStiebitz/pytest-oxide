//! `--watch`: rerun only the tests a saved file can affect.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use anyhow::Result;
use notify::{RecursiveMode, Watcher};

/// Calls `on_change` with each debounced batch of changed paths. Never returns on success.
pub fn watch(root: &Path, mut on_change: impl FnMut(Vec<PathBuf>)) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(tx)?;
    watcher.watch(root, RecursiveMode::Recursive)?;

    loop {
        let Ok(first) = rx.recv() else { return Ok(()) };
        let mut batch: BTreeSet<PathBuf> = BTreeSet::new();
        let mut add = |event: notify::Result<notify::Event>| {
            if let Ok(event) = event
                && !event.kind.is_access()
            {
                batch.extend(event.paths.into_iter().filter(|p| relevant(root, p)));
            }
        };
        add(first);
        // Editors write in bursts; wait for things to settle.
        while let Ok(event) = rx.recv_timeout(Duration::from_millis(150)) {
            add(event);
        }
        if !batch.is_empty() {
            on_change(batch.into_iter().collect());
        }
    }
}

fn relevant(root: &Path, path: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(root) else { return false };
    let hidden = rel.components().any(|c| {
        let s = c.as_os_str().to_string_lossy();
        s.starts_with('.') || s == "__pycache__" || s == "node_modules" || s == "venv"
    });
    let temp = path.file_name().map(|n| n.to_string_lossy()).is_some_and(|n| n.ends_with('~') || n.ends_with(".swp"));
    !hidden && !temp
}
