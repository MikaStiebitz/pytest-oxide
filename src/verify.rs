//! `pyox verify`: runs the suite once with plain pytest in one process and once with pyox,
//! then compares every test's outcome. The way to trust pyox with a suite before switching.

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use serde_json::json;

use crate::cache::Cache;
use crate::cli::Format;
use crate::discover::TestFile;
use crate::report::{Reporter, main_outcome};
use crate::run;
use crate::text::{plural, thousands};
use crate::worker::{Event, Msg, Spec, Worker};

/// Outcome per node id; collection errors are recorded as "collection error".
type Outcomes = BTreeMap<String, String>;

pub struct Diff {
    pub nodeid: String,
    pub pytest: Option<String>,
    pub pyox: Option<String>,
}

pub fn verify(
    files: &[TestFile],
    paths: &[String],
    opts: &run::Options,
    cache: &mut Cache,
    format: Format,
) -> Result<i32> {
    if format != Format::Json {
        println!("pyox verify · running the suite with plain pytest, then with pyox…");
    }
    let started = Instant::now();
    let reference = plain_pytest(paths, opts)?;
    let pytest_time = started.elapsed();

    let started = Instant::now();
    let summary = run::run(files, opts, cache, &mut Reporter::quiet(), None);
    let pyox_time = started.elapsed();
    if !summary.internal.is_empty() {
        bail!("pyox run failed:\n{}", summary.internal.join("\n"));
    }
    let mut ours = Outcomes::new();
    for r in &summary.reports {
        let cat = main_outcome(&r.outcomes).map_or("passed", |o| o.cat.as_str());
        ours.insert(r.nodeid.clone(), cat.to_string());
    }
    for (nodeid, _) in &summary.collect_errors {
        ours.insert(nodeid.clone(), "collection error".into());
    }

    let diffs = compare(&reference, &ours);
    print(format, &reference, &diffs, pytest_time, pyox_time, summary.workers);
    Ok(if diffs.is_empty() { 0 } else { 1 })
}

/// One pytest process, collecting the way pytest does instead of from our file list.
fn plain_pytest(paths: &[String], opts: &run::Options) -> Result<Outcomes> {
    let (tx, rx) = mpsc::channel();
    let mut args = opts.pytest_args.clone();
    args.extend(paths.iter().cloned());
    let spec = Spec {
        id: 0,
        count: 1,
        run_uid: "verify",
        python: &opts.python,
        cwd: &opts.cwd,
        args,
        color: false,
        env: &opts.env,
        live_output: false,
        coverage: None,
    };
    let _worker = Worker::spawn(spec, tx)?;
    let mut out = Outcomes::new();
    let mut exit = None;
    loop {
        match rx.recv_timeout(Duration::from_secs(3600)) {
            Ok(Msg::Event(_, Event::Test(r))) => {
                let cat = main_outcome(&r.outcomes).map_or("passed", |o| o.cat.as_str());
                out.insert(r.nodeid, cat.to_string());
            }
            Ok(Msg::Event(_, Event::CollectError { nodeid, .. })) => {
                out.insert(nodeid, "collection error".into());
            }
            Ok(Msg::Event(_, Event::Fatal { text })) => bail!("{text}"),
            Ok(Msg::Event(_, Event::Done { exit: code })) => exit = Some(code),
            Ok(Msg::Event(..)) => {}
            Ok(Msg::Exit { stderr, .. }) => {
                if exit.is_none_or(|c| c == 3 || c == 4) {
                    bail!("plain pytest run failed:\n{}", stderr.trim_end());
                }
                return Ok(out);
            }
            Err(_) => bail!("plain pytest run did not finish"),
        }
    }
}

pub fn compare(reference: &Outcomes, ours: &Outcomes) -> Vec<Diff> {
    let mut ids: Vec<&String> = reference.keys().chain(ours.keys()).collect();
    ids.sort();
    ids.dedup();
    ids.into_iter()
        .filter(|id| reference.get(*id) != ours.get(*id))
        .map(|id| Diff { nodeid: id.clone(), pytest: reference.get(id).cloned(), pyox: ours.get(id).cloned() })
        .collect()
}

fn print(format: Format, reference: &Outcomes, diffs: &[Diff], pytest: Duration, pyox: Duration, workers: usize) {
    let speedup = pytest.as_secs_f64() / pyox.as_secs_f64().max(0.001);
    if format == Format::Json {
        let diffs: Vec<_> =
            diffs.iter().map(|d| json!({"nodeid": d.nodeid, "pytest": d.pytest, "pyox": d.pyox})).collect();
        println!(
            "{}",
            json!({
                "tests": reference.len(),
                "agree": diffs.is_empty(),
                "differences": diffs,
                "pytest_seconds": pytest.as_secs_f64(),
                "pyox_seconds": pyox.as_secs_f64(),
                "workers": workers,
            })
        );
        return;
    }

    println!("pytest  {:>8.2}s  one process", pytest.as_secs_f64());
    println!("pyox    {:>8.2}s  {} · {speedup:.1}× faster", pyox.as_secs_f64(), plural(workers, "worker"));
    println!();
    if diffs.is_empty() {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for cat in reference.values() {
            *counts.entry(cat.as_str()).or_default() += 1;
        }
        let breakdown: Vec<String> = counts.iter().map(|(cat, n)| format!("{} {cat}", thousands(*n))).collect();
        println!("✓ same outcome for all {} ({})", plural(reference.len(), "test"), breakdown.join(", "));
        return;
    }
    println!("✗ {} between pytest and pyox:", plural(diffs.len(), "difference"));
    let width = diffs.iter().map(|d| d.nodeid.len()).max().unwrap_or(0).min(70);
    for d in diffs {
        let side = |o: &Option<String>| o.clone().unwrap_or_else(|| "not collected".into());
        println!("  {:<width$}  pytest: {:<16} pyox: {}", d.nodeid, side(&d.pytest), side(&d.pyox));
    }
    println!("\nTests that differ often depend on running order or on state other tests leave behind.");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_outcome_and_collection_differences() {
        let a: Outcomes = [("t::a", "passed"), ("t::b", "failed"), ("t::c", "passed")]
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .into();
        let b: Outcomes = [("t::a", "passed"), ("t::b", "passed"), ("t::d", "passed")]
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .into();
        let diffs = compare(&a, &b);
        let ids: Vec<&str> = diffs.iter().map(|d| d.nodeid.as_str()).collect();
        assert_eq!(ids, ["t::b", "t::c", "t::d"]);
        assert_eq!(diffs[1].pyox, None);
    }
}
