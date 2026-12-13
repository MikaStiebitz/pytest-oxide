use std::path::PathBuf;

use clap::{Parser, ValueEnum};

/// A fast, pytest-compatible test runner.
///
/// veloce finds your tests statically, spreads them over a pool of real pytest
/// workers and only reruns what your changes can affect.
#[derive(Debug, Parser)]
#[command(name = "veloce", version, about, after_help = AFTER_HELP)]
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
    #[arg(long, value_enum, env = "VELOCE_FORMAT")]
    pub format: Option<Format>,

    /// Write a JUnit XML report.
    #[arg(long, value_name = "PATH")]
    pub junitxml: Option<PathBuf>,

    /// Show the N slowest tests.
    #[arg(long, value_name = "N")]
    pub durations: Option<usize>,

    /// Python interpreter to use (default: active venv, ./.venv, python3).
    #[arg(long, env = "VELOCE_PYTHON", value_name = "PATH")]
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

    /// Extra arguments passed to pytest as-is, after `--`.
    #[arg(last = true, value_name = "PYTEST_ARGS")]
    pub pytest_args: Vec<String>,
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
  veloce                      run the whole suite
  veloce tests/api -k login   run a subset, like pytest
  veloce --affected           only tests touched by uncommitted changes
  veloce --affected main      only tests touched since branching off main
  veloce --lf                 rerun last failures
  veloce -w                   watch mode
  veloce -- -p no:randomly    pass anything else straight to pytest";
