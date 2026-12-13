mod affected;
mod cache;
mod cli;
mod collect;
mod config;
mod coverage;
mod discover;
mod junit;
mod keyword;
mod mcp;
mod params;
mod python;
mod report;
mod run;
mod schedule;
mod summary;
mod text;
mod verify;
mod watch;
mod worker;

use std::env;
use std::fs;
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::Parser;
use serde_json::json;

use crate::cache::Cache;
use crate::cli::{Cli, ColorChoice, Format};
use crate::config::{Config, absolute};
use crate::discover::TestFile;
use crate::keyword::{Keyword, Truth};
use crate::report::Reporter;

fn main() -> ExitCode {
    // Die quietly when piped into `head` instead of panicking on EPIPE.
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    let mut args: Vec<String> = env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("mcp") => return mcp::serve(),
        Some("verify") => args[1] = "--verify".into(),
        _ => {}
    }
    let cli = Cli::parse_from(with_defaults(args));
    match real_main(cli) {
        Ok(code) => ExitCode::from(code as u8),
        Err(e) => {
            eprintln!("pyox: {e:#}");
            // pytest's "usage error"
            ExitCode::from(4)
        }
    }
}

struct Ctx {
    cli: Cli,
    cfg: Config,
    invocation: PathBuf,
    opts: run::Options,
    format: Format,
    color: bool,
    cov: coverage::Options,
}

fn real_main(cli: Cli) -> Result<i32> {
    let invocation = env::current_dir().context("no current directory")?;
    let path_args: Vec<PathBuf> = cli.paths.iter().map(|p| PathBuf::from(p.split("::").next().unwrap_or(p))).collect();
    let cfg = Config::load(&invocation, &path_args, cli.rootdir.as_deref());

    let format = cli.format.unwrap_or_else(default_format);
    let color = match cli.color {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto => io::stdout().is_terminal() && env::var_os("NO_COLOR").is_none(),
    };
    let workers = match cli.workers.as_str() {
        "auto" => None,
        n => Some(n.parse::<usize>().with_context(|| format!("invalid worker count: {n}"))?.max(1)),
    };
    let (pytest_args, env, cov) = pytest_args(&cli, &cfg, format);
    let timeout = match cli.timeout {
        Some(t) if t > 0.0 && t.is_finite() => Some(Duration::from_secs_f64(t)),
        Some(t) => bail!("invalid --timeout: {t}"),
        None => None,
    };
    let opts = run::Options {
        python: python::find(cli.python.as_deref(), &cfg.rootdir, &invocation),
        cwd: invocation.clone(),
        workers,
        pytest_args,
        env,
        color,
        maxfail: if cli.exitfirst { Some(1) } else { cli.maxfail },
        live_output: cli.no_capture,
        timeout,
        coverage: cov.active().then(|| cov.worker_spec(&cfg.rootdir)),
    };

    let ctx = Ctx { cli, cfg, invocation, opts, format, color, cov };
    if ctx.cli.watch {
        return watch_loop(&ctx);
    }

    let changed = match &ctx.cli.affected {
        Some(base) => Some(affected::git_changes(&ctx.invocation, base)?),
        None => None,
    };
    let mut cache = Cache::load(&ctx.cfg.rootdir);
    session(&ctx, &mut cache, changed)
}

/// One discover-select-run cycle. Returns pytest's exit code.
fn session(ctx: &Ctx, cache: &mut Cache, changed: Option<Vec<PathBuf>>) -> Result<i32> {
    let started = Instant::now();
    let ignore: Vec<PathBuf> = ctx.cli.ignore.iter().map(|p| absolute(&ctx.invocation, p)).collect();
    let files = discover::discover(&ctx.cfg, &ctx.invocation, &ctx.cli.paths, &ignore);
    let Selection { files, mut note, deselected } = select(ctx, files, cache, changed)?;
    if ctx.cli.verbose > 0
        && let Some(ini) = &ctx.cfg.inifile
    {
        let ini = format!("config {}", discover::rel_path(&ctx.cfg.rootdir, ini));
        note = Some(note.map_or(ini.clone(), |n| format!("{n} · {ini}")));
    }

    if ctx.cli.collect_only {
        return Ok(print_collection(&files, ctx.format, started));
    }
    if ctx.cli.verify {
        return verify::verify(&files, &ctx.cli.paths, &ctx.opts, cache, ctx.format);
    }

    if ctx.cov.active() {
        coverage::Options::prepare(&ctx.cfg.rootdir)?;
    }
    let mut reporter = Reporter::new(ctx.format, ctx.color, ctx.cli.verbose, ctx.cli.durations);
    let mut summary = run::run(&files, &ctx.opts, cache, &mut reporter, note.as_deref());
    if deselected > 0 {
        *summary.counts.entry("deselected".into()).or_default() += deselected;
    }
    rerun_failures(ctx, &files, cache, &mut reporter, &mut summary);
    if ctx.cov.active() {
        match ctx.cov.finish(&ctx.opts.python, &ctx.invocation, &ctx.cfg.rootdir, summary.is_failure()) {
            Ok((report, warnings)) => {
                summary.warnings.extend(warnings.lines().filter(|l| !l.trim().is_empty()).map(String::from));
                summary.coverage = Some(report);
            }
            Err(e) => summary.warnings.push(format!("coverage: {e:#}")),
        }
    }
    reporter.finish(&summary);
    cache.save();
    if let Some(path) = &ctx.cli.junitxml {
        junit::write(&absolute(&ctx.invocation, path), &summary).context("writing junit xml")?;
    }
    Ok(summary.exit_code())
}

/// `--reruns`: runs failed tests again in fresh workers; a pass makes them flaky.
fn rerun_failures(
    ctx: &Ctx,
    files: &[TestFile],
    cache: &mut Cache,
    reporter: &mut Reporter,
    summary: &mut summary::Summary,
) {
    for round in 1..=ctx.cli.reruns {
        let failed = summary.failed_ids();
        if failed.is_empty() {
            return;
        }
        reporter.note(&format!(
            "rerunning {} (round {round} of {})",
            text::plural(failed.len(), "failed test"),
            ctx.cli.reruns
        ));
        let retry = only(files.to_vec(), &failed);
        let again = run::run(&retry, &ctx.opts, cache, &mut Reporter::quiet(), None);
        for report in again.reports {
            if !matches!(report::main_outcome(&report.outcomes).map(|o| o.cat.as_str()), Some("failed" | "error")) {
                summary.mark_flaky(report, round);
            }
        }
    }
}

/// Narrows files down to the given node ids. A bare file id keeps the whole file.
fn only(mut files: Vec<TestFile>, ids: &[String]) -> Vec<TestFile> {
    files.retain_mut(|f| {
        let mine: Vec<&String> = ids.iter().filter(|id| run::file_of(id) == f.rel).collect();
        if mine.is_empty() {
            return false;
        }
        if !mine.iter().any(|id| **id == f.rel) {
            f.selectors = Some(mine.iter().filter_map(|id| id.split_once("::").map(|(_, s)| s.to_string())).collect());
        }
        true
    });
    files
}

struct Selection {
    files: Vec<TestFile>,
    /// Shown in the header, e.g. "3 files changed → 2 of 40 test files affected".
    note: Option<String>,
    /// Items the -k pre-filter already ruled out.
    deselected: usize,
}

/// Narrows the files down by --lf, --affected and -k.
fn select(ctx: &Ctx, mut files: Vec<TestFile>, cache: &Cache, changed: Option<Vec<PathBuf>>) -> Result<Selection> {
    let mut notes = Vec::new();

    if ctx.cli.last_failed {
        if cache.lastfailed.is_empty() {
            notes.push("no previous failures, running everything".to_string());
        } else {
            // A collection error is recorded as the bare file, which reruns all of it.
            let ids: Vec<String> = cache.lastfailed.iter().cloned().collect();
            files = only(files, &ids);
            notes.push(format!("rerunning {} from last run", text::plural(cache.lastfailed.len(), "failure")));
        }
    }

    if let Some(changed) = changed {
        let total = files.len();
        let graph = affected::Graph::build(&ctx.cfg);
        let sel = graph.select(&ctx.cfg, &changed, &files);
        if sel.everything {
            notes.push("project config changed, running everything".to_string());
        } else {
            files.retain(|f| sel.tests.contains(&f.path));
            notes.push(format!(
                "{} changed → {} of {} test files affected",
                text::plural(sel.changed, "file"),
                text::thousands(files.len()),
                text::thousands(total)
            ));
        }
    }

    let mut deselected = 0;
    if let Some(kw) = ctx.cli.keyword.as_deref().and_then(Keyword::parse) {
        deselected = prefilter(&mut files, &kw, &ctx.cfg.rootdir);
    }

    Ok(Selection { files, note: (!notes.is_empty()).then(|| notes.join(" · ")), deselected })
}

/// Drops tests that can't possibly match `-k`; pytest applies the real filter. Returns how many.
fn prefilter(files: &mut Vec<TestFile>, kw: &Keyword, rootdir: &Path) -> usize {
    let before: usize = files.iter().map(|f| f.items.len()).sum();
    for f in files.iter_mut() {
        let mut source = fs::read_to_string(&f.path).unwrap_or_default();
        for dir in f.path.ancestors().skip(1).take_while(|d| d.starts_with(rootdir)) {
            if let Ok(conftest) = fs::read_to_string(dir.join("conftest.py")) {
                source.push_str(&conftest);
            }
        }
        let source = source.to_lowercase();
        let mut dirs: Vec<&str> = f.rel.split('/').collect();
        if let Some(root) = rootdir.file_name().and_then(|n| n.to_str()) {
            dirs.insert(0, root);
        }
        f.items.retain(|item| {
            let mut names = dirs.clone();
            names.extend(item.name.split("::"));
            kw.eval(&names, &source) != Truth::No
        });
    }
    // pytest applies the real filter to tests we couldn't see.
    files.retain(|f| !f.items.is_empty() || f.dynamic);
    before - files.iter().map(|f| f.items.len()).sum::<usize>()
}

fn print_collection(files: &[TestFile], format: Format, started: Instant) -> i32 {
    let mut count = 0;
    let mut inexact = 0;
    for f in files {
        for item in f.selected_items() {
            count += 1;
            inexact += usize::from(!item.exact);
            let id = format!("{}::{}", f.rel, item.name);
            match format {
                Format::Json => println!("{}", json!({"nodeid": id, "line": item.line, "exact": item.exact})),
                _ => println!("{id}"),
            }
        }
    }
    if format != Format::Json {
        let mut line = format!(
            "\n{} in {} collected in {:.3}s",
            text::plural(count, "test"),
            text::plural(files.len(), "file"),
            started.elapsed().as_secs_f64()
        );
        if inexact > 0 {
            line.push_str(&format!(" ({inexact} with runtime-computed ids)"));
        }
        let dynamic: Vec<&str> = files.iter().filter(|f| f.dynamic).map(|f| f.rel.as_str()).collect();
        if !dynamic.is_empty() {
            line.push_str(&format!(
                "\nmay add more tests when pytest imports them (e.g. pytest-bdd scenarios): {}",
                dynamic.join(", ")
            ));
        }
        println!("{line}");
    }
    if count == 0 { 5 } else { 0 }
}

fn watch_loop(ctx: &Ctx) -> Result<i32> {
    let mut cache = Cache::load(&ctx.cfg.rootdir);
    session(ctx, &mut cache, None)?;
    println!("\nwatching for changes…");
    watch::watch(&ctx.cfg.rootdir, |changed| {
        if ctx.format == Format::Pretty {
            print!("\x1b[2J\x1b[H");
        }
        if let Err(e) = session(ctx, &mut cache, Some(changed)) {
            eprintln!("pyox: {e:#}");
        }
        println!("\nwatching for changes…");
    })?;
    bail!("file watcher stopped")
}

/// Puts `[tool.pyox] addopts` and `PYOX_ADDOPTS` in front of the command line's own
/// arguments; anything after their `--` goes to pytest.
fn with_defaults(args: Vec<String>) -> Vec<String> {
    let mut defaults = env::current_dir().map(|d| config::pyox_addopts(&d)).unwrap_or_default();
    if let Ok(extra) = env::var("PYOX_ADDOPTS") {
        defaults.extend(text::shlex_split(&extra));
    }
    if defaults.is_empty() {
        return args;
    }
    let split = |v: &[String]| match v.iter().position(|a| a == "--") {
        Some(i) => (v[..i].to_vec(), v[i + 1..].to_vec()),
        None => (v.to_vec(), Vec::new()),
    };
    let (own, own_pytest) = split(&defaults);
    let (cli, cli_pytest) = split(&args[1..]);
    let mut out = vec![args[0].clone()];
    out.extend(own);
    out.extend(cli);
    if !own_pytest.is_empty() || !cli_pytest.is_empty() {
        out.push("--".into());
        out.extend(own_pytest);
        out.extend(cli_pytest);
    }
    out
}

fn default_format() -> Format {
    // Coding agents read our output; skip the progress bar and keep it short.
    if env::var_os("CLAUDECODE").is_some() { Format::Llm } else { Format::Pretty }
}

/// Arguments every worker's pytest gets, extra environment, and the coverage settings
/// taken out of them.
fn pytest_args(cli: &Cli, cfg: &Config, format: Format) -> (Vec<String>, Vec<(String, String)>, coverage::Options) {
    let mut args = vec!["--rootdir".to_string(), cfg.rootdir.to_string_lossy().into_owned()];
    let mut cov = coverage::Options::default();

    // xdist flags would turn every worker into its own xdist controller, and pytest-cov
    // would measure each worker on its own. We do both ourselves. Same order as pytest:
    // ini addopts, PYTEST_ADDOPTS, then the command line.
    let addopts = cov.extract(&strip_xdist(&cfg.addopts));
    if addopts.len() != cfg.addopts.len() {
        args.push("-o".into());
        args.push(format!("addopts={}", addopts.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")));
    }
    let mut env = Vec::new();
    if let Ok(extra) = env::var("PYTEST_ADDOPTS") {
        let parts = text::shlex_split(&extra);
        let kept = cov.extract(&strip_xdist(&parts));
        if kept.len() != parts.len() {
            env.push(("PYTEST_ADDOPTS".to_string(), kept.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")));
        }
    }

    // Each worker reports collection errors and keeps going; we stop the run as a whole.
    // Its own terminal output only ends up in crash logs, so keep it short.
    args.extend(["--continue-on-collection-errors", "--no-header", "--no-summary"].map(String::from));
    if let Some(k) = &cli.keyword {
        args.extend(["-k".into(), k.clone()]);
    }
    if let Some(m) = &cli.markexpr {
        args.extend(["-m".into(), m.clone()]);
    }
    if cli.exitfirst {
        args.push("-x".into());
    } else if let Some(n) = cli.maxfail {
        args.push(format!("--maxfail={n}"));
    }
    for _ in 0..cli.verbose {
        args.push("-v".into());
    }
    if cli.no_capture {
        args.push("-s".into());
    }
    match (&cli.tb, format) {
        (Some(tb), _) => args.push(format!("--tb={tb}")),
        (None, Format::Llm) => args.push("--tb=short".into()),
        _ => {}
    }
    cov.extract(&cli.cov_args());
    args.extend(cov.extract(&cli.pytest_args));
    (args, env, cov)
}

fn strip_xdist(args: &[String]) -> Vec<String> {
    const WITH_VALUE: &[&str] = &["-n", "--numprocesses", "--dist", "--maxprocesses", "--tx", "--rsyncdir"];
    let mut out = Vec::new();
    let mut skip_next = false;
    for a in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if WITH_VALUE.contains(&a.as_str()) {
            skip_next = true;
        } else if WITH_VALUE.iter().any(|f| a.starts_with(&format!("{f}="))) || is_short_n(a) || a == "-d" {
            // dropped
        } else {
            out.push(a.clone());
        }
    }
    out
}

/// `-n4`, `-nauto`, `-nlogical`.
fn is_short_n(a: &str) -> bool {
    a.strip_prefix("-n").is_some_and(|rest| !rest.is_empty() && !rest.starts_with('-'))
}

fn quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || "-_=./:,+@%".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\"'\"'"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn strips_xdist_flags() {
        let args = strings(&["-ra", "-n", "auto", "--dist=loadfile", "-n4", "-q", "--tx", "popen", "-p", "no:cov"]);
        assert_eq!(strip_xdist(&args), strings(&["-ra", "-q", "-p", "no:cov"]));
    }

    #[test]
    fn quotes_for_shlex() {
        assert_eq!(quote("-ra"), "-ra");
        assert_eq!(quote("a b"), "'a b'");
        assert_eq!(text::shlex_split(&quote("it's")), vec!["it's"]);
    }
}
