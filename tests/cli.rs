//! End-to-end tests against `tests/fixtures/demo`. They need a Python with pytest and
//! pytest-xdist: `./.venv` or `PYOX_TEST_PYTHON`. Without one they are skipped.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn python() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PYOX_TEST_PYTHON") {
        return Some(p.into());
    }
    let venv = Path::new(env!("CARGO_MANIFEST_DIR")).join(".venv/bin/python");
    venv.is_file().then_some(venv)
}

/// Copies a fixture project so runs don't share a cache.
fn fixture(name: &str) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    copy_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name), tmp.path());
    tmp
}

fn demo() -> tempfile::TempDir {
    fixture("demo")
}

/// `tests/fixtures/extras`: coverage, a hanging test and a flaky one.
fn extras() -> tempfile::TempDir {
    fixture("extras")
}

fn has_module(module: &str) -> bool {
    python().is_some_and(|py| Command::new(py).args(["-c", &format!("import {module}")]).status().unwrap().success())
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let name = entry.file_name();
        if [".pyox_cache", ".pytest_cache", "__pycache__", ".coverage", ".flaky-ran", "test.sqlite3"]
            .iter()
            .any(|n| name == *n)
        {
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

fn pyox(dir: &Path, args: &[&str]) -> Option<Output> {
    let python = python()?;
    Some(
        Command::new(env!("CARGO_BIN_EXE_pyox"))
            .args(args)
            .current_dir(dir)
            .env("PYOX_PYTHON", python)
            .env_remove("CLAUDECODE")
            .env_remove("PYOX_FORMAT")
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
    let Some(out) = pyox(dir.path(), &["--format", "json", "-n", "2"]) else { return };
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
    let Some(out) = pyox(dir.path(), &["--collect-only", "--format", "pretty"]) else { return };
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
    let Some(_) = pyox(dir.path(), &["--format", "json"]) else { return };
    let out = pyox(dir.path(), &["--lf", "--format", "json"]).unwrap();
    let s = summary(&out);
    assert_eq!(s["counts"].get("passed"), None, "{s}");
    assert_eq!(s["counts"]["failed"], 1);
    assert_eq!(s["counts"]["error"], 1);
}

#[test]
fn keyword_prefilter() {
    let dir = demo();
    let Some(out) = pyox(dir.path(), &["-k", "pear and not cart", "--format", "json"]) else { return };
    let s = summary(&out);
    assert_eq!(s["counts"]["passed"], 1, "{s}");
    assert_eq!(s["workers"], 1);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn llm_format_is_compact() {
    let dir = demo();
    let Some(out) = pyox(dir.path(), &["--format", "llm", "tests/test_cart.py"]) else { return };
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("FAILED tests/test_cart.py::test_wrong_total"));
    assert!(stdout.contains("E   AssertionError: assert 3 == 4"));
    assert!(!stdout.contains("\x1b["), "no colors for agents");
    assert!(!stdout.contains("PASSED"));
}

#[test]
fn timeout_reports_where_the_test_hangs() {
    let dir = extras();
    let Some(out) = pyox(dir.path(), &["--format", "llm", "--timeout", "1", "tests/test_hang.py"]) else { return };
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("FAILED tests/test_hang.py::test_hangs"), "{stdout}");
    assert!(stdout.contains("ran longer than 1s"));
    if cfg!(unix) {
        assert!(stdout.contains("File \"tests/test_hang.py\", line 6 in wait_forever"), "{stdout}");
    }
    // The worker is replaced and the rest of the file still runs.
    assert!(stdout.contains("1 failed, 1 passed"), "{stdout}");
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn reruns_turn_failures_into_flaky() {
    let dir = extras();
    let Some(out) = pyox(dir.path(), &["--format", "json", "--reruns", "1", "tests/test_flaky.py"]) else { return };
    let s = summary(&out);
    assert_eq!(s["flaky"], serde_json::json!(["tests/test_flaky.py::test_passes_second_time"]), "{s}");
    assert_eq!(s["counts"]["passed"], 1);
    assert_eq!(s["counts"].get("failed").and_then(Value::as_u64).unwrap_or(0), 0);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn coverage_is_combined_across_workers() {
    if !has_module("coverage") {
        return;
    }
    let dir = extras();
    let args = [
        "--format",
        "json",
        "-n",
        "2",
        "--cov=calc",
        "--cov-fail-under=70",
        "tests/test_calc.py",
        "tests/test_flaky.py",
    ];
    let Some(out) = pyox(dir.path(), &args) else { return };
    let s = summary(&out);
    // add and div's happy path: 6 of 8 statements.
    assert_eq!(s["coverage"]["total"], 75.0, "{s}");
    // The flaky test fails (no reruns), so exit 1 comes from it, not from coverage.
    assert_eq!(out.status.code(), Some(1));
    assert!(dir.path().join(".coverage").is_file());

    let out =
        pyox(dir.path(), &["--format", "json", "--cov=calc", "--cov-fail-under=90", "tests/test_calc.py"]).unwrap();
    assert_eq!(out.status.code(), Some(1), "below --cov-fail-under fails the run");
    let out = pyox(dir.path(), &["--format", "json", "--cov=calc", "--no-cov", "tests/test_calc.py"]).unwrap();
    assert_eq!(summary(&out)["coverage"], Value::Null);
}

#[test]
fn coverage_flags_in_addopts_are_handled_by_pyox() {
    if !has_module("coverage") {
        return;
    }
    let dir = extras();
    fs::write(
        dir.path().join("pyproject.toml"),
        "[tool.pytest.ini_options]\ntestpaths = [\"tests\"]\npythonpath = [\"src\"]\naddopts = \"--cov=calc --cov-report=xml:cov.xml\"\n",
    )
    .unwrap();
    let Some(out) = pyox(dir.path(), &["--format", "json", "tests/test_calc.py"]) else { return };
    assert_eq!(summary(&out)["coverage"]["total"], 75.0);
    assert!(dir.path().join("cov.xml").is_file());
}

#[test]
fn popular_plugins_work_across_workers() {
    if !["django", "pytest_django", "pytest_asyncio", "pytest_mock", "pytest_bdd"].iter().all(|m| has_module(m)) {
        return;
    }
    // Django with a file test database, async tests, mocker and bdd scenarios.
    let dir = fixture("plugins");
    let Some(out) = pyox(dir.path(), &["--format", "json", "-n", "4"]) else { return };
    let s = summary(&out);
    assert_eq!(s["counts"]["passed"], 8, "{s}");
    assert_eq!(out.status.code(), Some(0));

    // Scenarios only exist at runtime, so -k must leave their file to pytest.
    let out = pyox(dir.path(), &["--format", "json", "-k", "nothing or create"]).unwrap();
    assert_eq!(summary(&out)["counts"]["passed"], 2);

    let out = pyox(dir.path(), &["--collect-only"]).unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("pytest-bdd scenarios): tests/test_checkout.py"));
}

#[test]
fn pyproject_defaults_apply() {
    let dir = extras();
    let mut pyproject = fs::read_to_string(dir.path().join("pyproject.toml")).unwrap();
    pyproject.push_str("\n[tool.pyox]\naddopts = [\"--reruns\", \"1\", \"--format\", \"json\"]\n");
    fs::write(dir.path().join("pyproject.toml"), pyproject).unwrap();
    let Some(out) = pyox(dir.path(), &["tests/test_flaky.py"]) else { return };
    assert_eq!(summary(&out)["flaky"].as_array().unwrap().len(), 1);
}

#[test]
fn verify_agrees_with_pytest() {
    let dir = demo();
    let Some(out) = pyox(dir.path(), &["verify", "--format", "json"]) else { return };
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["agree"], true, "{v}");
    assert_eq!(v["tests"], 31);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn mcp_server_runs_tests() {
    let dir = demo();
    let Some(python) = python() else { return };
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"run_tests","arguments":{"paths":["tests/test_cart.py"],"keyword":"total"}}}"#,
    ]
    .join("\n");
    let mut child = Command::new(env!("CARGO_BIN_EXE_pyox"))
        .arg("mcp")
        .current_dir(dir.path())
        .env("PYOX_PYTHON", python)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), format!("{input}\n").as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    let replies: Vec<Value> =
        String::from_utf8_lossy(&out.stdout).lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(replies.len(), 2, "notifications get no reply");
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "pyox");
    let result = &replies[1]["result"];
    assert_eq!(result["isError"], false);
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("FAILED tests/test_cart.py::test_wrong_total"), "{text}");
    assert!(text.contains("1 failed, 4 passed"), "{text}");
}
