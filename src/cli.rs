use std::path::PathBuf;

use clap::{Parser, ValueEnum};

/// A fast, pytest-compatible test runner.
///
/// pyox finds your tests statically, spreads them over a pool of real pytest
/// workers and only reruns what your changes can affect.
#[derive(Debug, Parser)]
#[command(name = "pyox", version, about, after_help = AFTER_HELP, args_override_self = true)]
pub struct Cli {
    /// Files, directories or node ids (`path::Class::test`) to run.
    pub paths: Vec<String>,

    /// Number of worker processes, or `auto` for one per CPU.
    #[arg(short = 'n', long = "workers", default_value = "auto", value_name = "N")]
    pub workers: String,

    /// Only run tests matching the keyword expression (passed to pytest).
    #[arg(short = 'k', value_name = "EXPR")]
    pub keyword: Option<String>,

    /// Only run tests matching the mark expression (passed to pytest).
    #[arg(short = 'm', value_name = "MARKEXPR")]
    pub markexpr: Option<String>,

    /// Stop after the first failure.
    #[arg(short = 'x', long)]
    pub exitfirst: bool,

    /// Stop after N failures.
    #[arg(long, value_name = "N")]
    pub maxfail: Option<usize>,

    /// Print every test as it finishes. Repeat for more detail.
    #[arg(short = 'v', long = "verbose", action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// Don't capture output (pytest -s).
    #[arg(short = 's')]
    pub no_capture: bool,

    /// Traceback style: auto, long, short, line, native, no.
    #[arg(long, value_name = "STYLE")]
    pub tb: Option<String>,

    /// Stop a test that runs longer than SECS and report it as failed, with its stack.
    #[arg(long, value_name = "SECS")]
    pub timeout: Option<f64>,

    /// Rerun failing tests up to N times. Tests that pass on a rerun count as flaky.
    #[arg(long, value_name = "N", default_value_t = 0)]
    pub reruns: usize,

    /// Rerun only the tests that failed last time.
    #[arg(long = "lf", visible_alias = "last-failed")]
    pub last_failed: bool,

    /// Only run tests affected by changes since REF (git), default HEAD.
    #[arg(long, value_name = "REF", num_args = 0..=1, default_missing_value = "HEAD")]
    pub affected: Option<String>,

    /// Watch for changes and rerun affected tests.
    #[arg(short = 'w', long)]
    pub watch: bool,

    /// List tests found by static analysis without running them.
    #[arg(long = "collect-only", visible_alias = "co")]
    pub collect_only: bool,

    /// Output format. `llm` is compact and made for coding agents.
    #[arg(long, value_enum, env = "PYOX_FORMAT")]
    pub format: Option<Format>,

    /// Write a JUnit XML report.
    #[arg(long, value_name = "PATH")]
    pub junitxml: Option<PathBuf>,

    /// Show the N slowest tests.
    #[arg(long, value_name = "N")]
    pub durations: Option<usize>,

    /// Python interpreter to use (default: active venv, ./.venv, python3).
    #[arg(long, env = "PYOX_PYTHON", value_name = "PATH")]
    pub python: Option<PathBuf>,

    /// Override the rootdir pytest would pick.
    #[arg(long, value_name = "DIR")]
    pub rootdir: Option<PathBuf>,

    /// Ignore a path during collection (repeatable).
    #[arg(long, value_name = "PATH")]
    pub ignore: Vec<PathBuf>,

    /// When to use colors.
    #[arg(long, value_enum, default_value_t = ColorChoice::Auto)]
    pub color: ColorChoice,

    /// Measure coverage of SOURCE (repeatable; none means everything), like pytest-cov.
    #[arg(long, value_name = "SOURCE", num_args = 0..=1, default_missing_value = "", help_heading = "Coverage")]
    pub cov: Vec<String>,

    /// Report type: term, term-missing, html, xml, json, lcov, optionally `:DEST`.
    #[arg(long = "cov-report", value_name = "TYPE", help_heading = "Coverage")]
    pub cov_report: Vec<String>,

    /// Measure branch coverage too.
    #[arg(long = "cov-branch", help_heading = "Coverage")]
    pub cov_branch: bool,

    /// Fail if total coverage is below MIN percent.
    #[arg(long = "cov-fail-under", value_name = "MIN", help_heading = "Coverage")]
    pub cov_fail_under: Option<f64>,

    /// Coverage config file (default: .coveragerc, setup.cfg, tox.ini, pyproject.toml).
    #[arg(long = "cov-config", value_name = "PATH", help_heading = "Coverage")]
    pub cov_config: Option<String>,

    /// Add to existing coverage data instead of starting fresh.
    #[arg(long = "cov-append", help_heading = "Coverage")]
    pub cov_append: bool,

    /// Turn coverage off, also when addopts turns it on.
    #[arg(long = "no-cov", help_heading = "Coverage")]
    pub no_cov: bool,

    /// Set by `pyox verify`.
    #[arg(long, hide = true)]
    pub verify: bool,

    /// Extra arguments passed to pytest as-is, after `--`.
    #[arg(last = true, value_name = "PYTEST_ARGS")]
    pub pytest_args: Vec<String>,
}

impl Cli {
    /// The coverage flags spelled the way pytest-cov takes them.
    pub fn cov_args(&self) -> Vec<String> {
        let mut args: Vec<String> =
            self.cov.iter().map(|s| if s.is_empty() { "--cov".into() } else { format!("--cov={s}") }).collect();
        args.extend(self.cov_report.iter().map(|r| format!("--cov-report={r}")));
        if self.cov_branch {
            args.push("--cov-branch".into());
        }
        if let Some(min) = self.cov_fail_under {
            args.push(format!("--cov-fail-under={min}"));
        }
        if let Some(c) = &self.cov_config {
            args.push(format!("--cov-config={c}"));
        }
        if self.cov_append {
            args.push("--cov-append".into());
        }
        if self.no_cov {
            args.push("--no-cov".into());
        }
        args
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    Pretty,
    Llm,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ColorChoice {
    Auto,
    Always,
    Never,
}

const AFTER_HELP: &str = "\
Examples:
  pyox                        run the whole suite
  pyox tests/api -k login     run a subset, like pytest
  pyox --affected             only tests touched by uncommitted changes
  pyox --affected main        only tests touched since branching off main
  pyox --lf                   rerun last failures
  pyox -w                     watch mode
  pyox --cov=src              coverage, like pytest-cov
  pyox --timeout 30 --reruns 2
  pyox verify                 check that pyox and pytest agree on your suite
  pyox mcp                    serve pyox to coding agents over MCP
  pyox -- -p no:randomly      pass anything else straight to pytest

Defaults go in pyproject.toml:
  [tool.pyox]
  addopts = [\"--timeout\", \"60\", \"--reruns\", \"1\"]";
