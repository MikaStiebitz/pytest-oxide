use std::env;
use std::path::{Path, PathBuf};

#[cfg(windows)]
const VENV_PYTHON: &str = "Scripts/python.exe";
#[cfg(not(windows))]
const VENV_PYTHON: &str = "bin/python";

/// Picks the interpreter: explicit flag, active venv, a `.venv` near the project, then PATH.
pub fn find(explicit: Option<&Path>, rootdir: &Path, invocation: &Path) -> PathBuf {
    if let Some(p) = explicit {
        return p.to_path_buf();
    }
    if let Some(venv) = env::var_os("VIRTUAL_ENV") {
        let p = Path::new(&venv).join(VENV_PYTHON);
        if p.is_file() {
            return p;
        }
    }
    for base in [invocation, rootdir] {
        for dir in base.ancestors() {
            for name in [".venv", "venv"] {
                let p = dir.join(name).join(VENV_PYTHON);
                if p.is_file() {
                    return p;
                }
            }
        }
    }
    if cfg!(windows) { "python".into() } else { "python3".into() }
}
