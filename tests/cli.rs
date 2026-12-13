//! End-to-end tests against `tests/fixtures/demo`. They need a Python with pytest and
//! pytest-xdist: `./.venv` or `VELOCE_TEST_PYTHON`. Without one they are skipped.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn python() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("VELOCE_TEST_PYTHON") {
        return Some(p.into());
    }
    let venv = Path::new(env!("CARGO_MANIFEST_DIR")).join(".venv/bin/python");
    venv.is_file().then_some(venv)
}

/// Copies the demo project so runs don't share a cache.
fn demo() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    copy_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/demo"), tmp.path());
    tmp
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let name = entry.file_name();
        if name == ".veloce_cache" || name == ".pytest_cache" || name == "__pycache__" {
            continue;
        }
        let target = to.join(&name);
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn veloce(dir: &Path, args: &[&str]) -> Option<Output> {
    let python = python()?;
    Some(
        Command::new(env!("CARGO_BIN_EXE_veloce"))
            .args(args)
            .current_dir(dir)
            .env("VELOCE_PYTHON", python)
            .env_remove("CLAUDECODE")
            .env_remove("VELOCE_FORMAT")
            .output()
            .unwrap(),
    )
}

fn summary(out: &Output) -> Value {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let last = stdout.lines().last().expect("no output");
    serde_json::from_str(last).unwrap()
}

#[test]
fn full_run_matches_pytest_semantics() {
    let dir = demo();
    let Some(out) = veloce(dir.path(), &["--format", "json", "-n", "2"]) else { return };
    let s = summary(&out);
    assert_eq!(s["counts"]["passed"], 26, "{s}");
    assert_eq!(s["counts"]["failed"], 1);
    assert_eq!(s["counts"]["error"], 1);
    assert_eq!(s["counts"]["skipped"], 1);
    assert_eq!(s["counts"]["xfailed"], 1);
    assert_eq!(s["collection_errors"].as_array().unwrap().len(), 1);
    // Collection errors make it an interrupted run, like pytest.
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn static_collection_ids() {
    let dir = demo();
    let Some(out) = veloce(dir.path(), &["--collect-only", "--format", "pretty"]) else { return };
    let stdout = String::from_utf8_lossy(&out.stdout);
    for id in [
        "tests/test_cart.py::test_totals[items0-3]",
        "tests/test_cart.py::test_ids[apple-2.5]",
        "tests/test_cart.py::test_ids[pear-\\xff]",
        "tests/test_cart.py::TestCart::test_param[one]",
        "tests/unit/test_prices.py::test_pear",
    ] {
        assert!(stdout.lines().any(|l| l == id), "missing {id} in\n{stdout}");
    }
    assert!(!stdout.contains("TestBroken"));
}

#[test]
fn last_failed_reruns_only_failures() {
    let dir = demo();
    let Some(_) = veloce(dir.path(), &["--format", "json"]) else { return };
    let out = veloce(dir.path(), &["--lf", "--format", "json"]).unwrap();
    let s = summary(&out);
    assert_eq!(s["counts"].get("passed"), None, "{s}");
    assert_eq!(s["counts"]["failed"], 1);
    assert_eq!(s["counts"]["error"], 1);
}

#[test]
fn keyword_prefilter() {
    let dir = demo();
    let Some(out) = veloce(dir.path(), &["-k", "pear and not cart", "--format", "json"]) else { return };
    let s = summary(&out);
    assert_eq!(s["counts"]["passed"], 1, "{s}");
    assert_eq!(s["workers"], 1);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn llm_format_is_compact() {
    let dir = demo();
    let Some(out) = veloce(dir.path(), &["--format", "llm", "tests/test_cart.py"]) else { return };
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("FAILED tests/test_cart.py::test_wrong_total"));
    assert!(stdout.contains("E   AssertionError: assert 3 == 4"));
    assert!(!stdout.contains("\x1b["), "no colors for agents");
    assert!(!stdout.contains("PASSED"));
}
