//! Coverage with pytest-cov's flags. Every worker records its own data file; at the end
//! they are combined and the reports are written once, as if one process had run it all.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};

const SCRIPT: &str = include_str!("coverage.py");

#[derive(Debug, Default, Clone)]
pub struct Options {
    enabled: bool,
    disabled: bool,
    sources: Vec<String>,
    /// None means pytest-cov's default, a terminal report.
    reports: Option<Vec<String>>,
    branch: bool,
    fail_under: Option<f64>,
    config: Option<String>,
    append: bool,
    no_report_on_fail: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Report {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub written: Vec<String>,
    pub total: f64,
    #[serde(default)]
    pub precision: usize,
    pub fail_under: Option<f64>,
}

impl Report {
    /// Compared at the report's precision, like coverage.py does.
    pub fn below_minimum(&self) -> bool {
        let scale = 10f64.powi(self.precision as i32);
        self.fail_under.is_some_and(|min| (self.total * scale).round() / scale < min)
    }

    pub fn total_text(&self) -> String {
        format!("{:.*}%", self.precision, self.total)
    }
}

impl Options {
    pub fn active(&self) -> bool {
        self.enabled && !self.disabled
    }

    /// Takes pytest-cov's flags out of `args` and records them. Returns everything else.
    pub fn extract(&mut self, args: &[String]) -> Vec<String> {
        let mut rest = Vec::new();
        let mut i = 0;
        while i < args.len() {
            let arg = &args[i];
            i += 1;
            let (flag, inline) = match arg.split_once('=') {
                Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
                _ => (arg.as_str(), None),
            };
            // Like argparse, a separate value is anything that doesn't look like an option.
            let mut value = |optional: bool| -> Option<String> {
                if inline.is_some() {
                    return inline.clone();
                }
                match args.get(i) {
                    Some(next) if !(next.starts_with('-') && next.len() > 1) => {
                        i += 1;
                        Some(next.clone())
                    }
                    _ if optional => None,
                    _ => Some(String::new()),
                }
            };
            match flag {
                "--cov" => {
                    self.enabled = true;
                    if let Some(src) = value(true).filter(|s| !s.is_empty()) {
                        self.sources.push(src);
                    }
                }
                "--cov-report" => {
                    let report = value(false).unwrap_or_default();
                    let reports = self.reports.get_or_insert_with(Vec::new);
                    if !report.is_empty() {
                        reports.push(report);
                    }
                }
                "--cov-config" => self.config = value(false),
                "--cov-fail-under" => self.fail_under = value(false).and_then(|v| v.parse().ok()),
                "--cov-context" => {
                    value(false);
                }
                "--cov-branch" => self.branch = true,
                "--cov-append" => self.append = true,
                "--no-cov" => self.disabled = true,
                "--no-cov-on-fail" => self.no_report_on_fail = true,
                "--cov-reset" => {
                    self.enabled = false;
                    self.sources.clear();
                }
                _ => rest.push(arg.clone()),
            }
        }
        rest
    }

    /// Where workers put their data files until they are combined.
    pub fn data_dir(rootdir: &Path) -> PathBuf {
        rootdir.join(".pyox_cache").join("coverage")
    }

    /// Starts a run with an empty data directory.
    pub fn prepare(rootdir: &Path) -> Result<()> {
        let dir = Self::data_dir(rootdir);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))
    }

    /// What each worker's harness needs to start measuring.
    pub fn worker_spec(&self, rootdir: &Path) -> Value {
        json!({
            "data_file": Self::data_dir(rootdir).join(".coverage"),
            "source": self.sources,
            "branch": self.branch,
            "config": self.config.as_ref().map_or(json!(true), |c| json!(c)),
        })
    }

    /// Combines the workers' data and writes the requested reports. Returns the report and
    /// anything coverage.py printed as a warning.
    pub fn finish(&self, python: &Path, cwd: &Path, rootdir: &Path, tests_failed: bool) -> Result<(Report, String)> {
        let reports = if tests_failed && self.no_report_on_fail {
            Vec::new()
        } else {
            self.reports.clone().unwrap_or_else(|| vec!["term".into()])
        };
        let request = json!({
            "data_dir": Self::data_dir(rootdir),
            "source": self.sources,
            "branch": self.branch,
            "config": self.config.as_ref().map_or(json!(true), |c| json!(c)),
            "append": self.append,
            "reports": reports,
            "fail_under": self.fail_under,
        });

        let mut child = Command::new(python)
            .arg("-c")
            .arg(SCRIPT)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("starting {}", python.display()))?;
        child.stdin.take().expect("piped stdin").write_all(request.to_string().as_bytes())?;
        let out = child.wait_with_output()?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let Some(line) = stdout.lines().last() else {
            bail!("combining coverage failed:\n{stderr}");
        };
        let answer: Value = serde_json::from_str(line).context("reading coverage result")?;
        if let Some(err) = answer.get("error").and_then(Value::as_str) {
            bail!("{err}");
        }
        Ok((serde_json::from_value(answer)?, stderr))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn takes_pytest_cov_flags() {
        let mut cov = Options::default();
        let rest = cov.extract(&strings(&[
            "-ra",
            "--cov=src",
            "--cov",
            "pkg",
            "--cov-report",
            "term-missing",
            "--cov-report=xml:out.xml",
            "--cov-fail-under=90",
            "--cov-branch",
            "-q",
        ]));
        assert_eq!(rest, strings(&["-ra", "-q"]));
        assert!(cov.active());
        assert_eq!(cov.sources, strings(&["src", "pkg"]));
        assert_eq!(cov.reports, Some(strings(&["term-missing", "xml:out.xml"])));
        assert_eq!(cov.fail_under, Some(90.0));
        assert!(cov.branch);
    }

    #[test]
    fn bare_cov_measures_everything() {
        let mut cov = Options::default();
        assert_eq!(cov.extract(&strings(&["--cov", "-x"])), strings(&["-x"]));
        assert!(cov.active() && cov.sources.is_empty());
    }

    #[test]
    fn no_cov_and_reset() {
        let mut cov = Options::default();
        cov.extract(&strings(&["--cov=a", "--no-cov"]));
        assert!(!cov.active());
        let mut cov = Options::default();
        cov.extract(&strings(&["--cov=a", "--cov-reset"]));
        assert!(!cov.active());
    }

    #[test]
    fn empty_report_means_none() {
        let mut cov = Options::default();
        cov.extract(&strings(&["--cov", "--cov-report="]));
        assert_eq!(cov.reports, Some(vec![]));
    }

    #[test]
    fn fail_under_uses_precision() {
        let report = |total, precision| Report {
            text: String::new(),
            written: vec![],
            total,
            precision,
            fail_under: Some(80.0),
        };
        assert!(report(79.4, 0).below_minimum());
        assert!(!report(79.6, 0).below_minimum());
        assert!(report(79.96, 1).total_text() == "80.0%" && !report(79.96, 1).below_minimum());
    }
}
