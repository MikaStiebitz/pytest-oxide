//! Drives a run: schedule files, start workers, merge their event streams.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::cache::Cache;
use crate::discover::TestFile;
use crate::report::{Reporter, main_outcome};
use crate::schedule::{self, Job};
use crate::summary::Summary;
use crate::worker::{Event, Msg, Outcome, Spec, TestReport, Worker};

/// A worker that keeps crashing is given up on after this many restarts.
const MAX_RESTARTS: usize = 3;

pub struct Options {
    pub python: PathBuf,
    pub cwd: PathBuf,
    pub workers: Option<usize>,
    pub pytest_args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub color: bool,
    pub maxfail: Option<usize>,
    pub live_output: bool,
}

struct Slot {
    jobs: Vec<Job>,
    worker: Option<Worker>,
    /// Node ids reported by this worker, used to resume after a crash.
    finished: Vec<String>,
    current: Option<String>,
    exit: Option<i32>,
    restarts: usize,
    collected: Option<usize>,
    planned: usize,
    /// `--deselect` args we added on restart; not user deselections.
    own_deselects: usize,
}

pub fn run(files: &[TestFile], opts: &Options, cache: &mut Cache, reporter: &mut Reporter, note: Option<&str>) -> Summary {
    let start = Instant::now();
    let mut summary = Summary::default();

    let jobs = schedule::jobs(files, cache);
    let planned: HashMap<&str, usize> = files.iter().map(|f| (f.rel.as_str(), f.selected_items().count())).collect();
    let count = schedule::worker_count(opts.workers, &jobs);
    let bins = schedule::partition(jobs, count);
    let total: usize = planned.values().sum();
    reporter.header(total, files.len(), bins.len(), note);
    summary.workers = bins.len();

    if bins.is_empty() {
        summary.elapsed = start.elapsed();
        return summary;
    }

    let run_uid = format!("{:x}", SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    let (tx, rx) = mpsc::channel::<Msg>();
    let mut slots: Vec<Slot> = bins
        .into_iter()
        .map(|jobs| Slot {
            planned: jobs.iter().map(|j| planned.get(j.rel.as_str()).copied().unwrap_or(0)).sum(),
            jobs,
            worker: None,
            finished: Vec::new(),
            current: None,
            exit: None,
            restarts: 0,
            collected: None,
            own_deselects: 0,
        })
        .collect();

    let worker_count = slots.len();
    let spawn = |id: usize, jobs: &[Job], extra: &[String], tx: &mpsc::Sender<Msg>| {
        let mut args = opts.pytest_args.clone();
        args.extend_from_slice(extra);
        args.extend(jobs.iter().flat_map(|j| j.args.iter().cloned()));
        let spec = Spec {
            id,
            count: worker_count,
            run_uid: &run_uid,
            python: &opts.python,
            cwd: &opts.cwd,
            args,
            color: opts.color,
            env: &opts.env,
            live_output: opts.live_output,
        };
        Worker::spawn(spec, tx.clone())
    };

    let mut alive = 0;
    for (id, slot) in slots.iter_mut().enumerate() {
        match spawn(id, &slot.jobs, &[], &tx) {
            Ok(w) => {
                slot.worker = Some(w);
                alive += 1;
            }
            Err(e) => {
                summary.internal.push(format!("could not start {}: {e}", opts.python.display()));
                break;
            }
        }
    }

    let mut module_time: HashMap<String, f64> = HashMap::new();
    let mut failures = 0;
    let mut stopping = false;

    while alive > 0 {
        let msg = match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(msg) => msg,
            Err(RecvTimeoutError::Timeout) => {
                reporter.tick();
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };

        match msg {
            Msg::Event(id, event) => {
                let slot = &mut slots[id];
                match event {
                    Event::Hello { python, pytest } => {
                        summary.versions.get_or_insert((python, pytest));
                    }
                    Event::Collected { n } => {
                        slot.collected = Some(n + slot.finished.len());
                        let total = slots.iter().map(|s| s.collected.unwrap_or(s.planned)).sum();
                        reporter.set_total(total);
                    }
                    Event::Deselected { n } => {
                        let own = slot.own_deselects.min(n);
                        slot.own_deselects -= own;
                        *summary.counts.entry("deselected".into()).or_default() += n - own;
                    }
                    Event::CollectError { nodeid, longrepr } => {
                        reporter.collect_error(&nodeid);
                        summary.collect_errors.push((nodeid, longrepr));
                    }
                    Event::Module { nodeid, dur } => {
                        *module_time.entry(nodeid).or_default() += dur;
                    }
                    Event::Start { nodeid } => slot.current = Some(nodeid),
                    Event::Test(report) => {
                        slot.current = None;
                        slot.finished.push(report.nodeid.clone());
                        let bad = matches!(main_outcome(&report.outcomes).map(|o| o.cat.as_str()), Some("failed" | "error"));
                        reporter.test(&report);
                        summary.add(report);
                        if bad {
                            failures += 1;
                            if opts.maxfail.is_some_and(|m| failures >= m) && !stopping {
                                stopping = true;
                                summary.interrupted = true;
                                slots.iter().filter_map(|s| s.worker.as_ref()).for_each(Worker::kill);
                            }
                        }
                    }
                    Event::Warning { nodeid, text } => {
                        summary.warnings.push(if nodeid.is_empty() { text } else { format!("{nodeid}: {text}") });
                    }
                    Event::Fatal { text } => summary.internal.push(text),
                    Event::Done { exit } => slot.exit = Some(exit),
                }
            }
            Msg::Exit { worker: id, stderr } => {
                alive -= 1;
                let slot = &mut slots[id];
                slot.worker = None;
                match slot.exit {
                    Some(code @ (3 | 4)) => {
                        summary.internal.push(format!("pytest exited with code {code} in worker gw{id}:\n{}", tail(&stderr, 30)));
                    }
                    Some(_) => {}
                    None if stopping => {}
                    None => {
                        if let Some(nodeid) = crashed(slot, &stderr, &mut summary) {
                            reporter.test(summary.reports.last().unwrap());
                            reporter.note(&format!("worker gw{id} crashed while running {nodeid}"));
                        }
                        if slot.restarts < MAX_RESTARTS && let Some(extra) = resume(slot) {
                            slot.restarts += 1;
                            slot.own_deselects = slot.finished.len();
                            if let Ok(w) = spawn(id, &slot.jobs, &extra, &tx) {
                                slot.worker = Some(w);
                                alive += 1;
                            }
                        } else if slot.restarts >= MAX_RESTARTS {
                            summary.internal.push(format!("worker gw{id} kept crashing:\n{}", tail(&stderr, 30)));
                        }
                    }
                }
            }
        }
    }

    summary.elapsed = start.elapsed();
    update_cache(cache, files, &summary, &module_time);
    summary
}

/// Records the test that was running when a worker died as failed.
fn crashed(slot: &mut Slot, stderr: &str, summary: &mut Summary) -> Option<String> {
    let nodeid = slot.current.take()?;
    slot.finished.push(nodeid.clone());
    summary.add(TestReport {
        nodeid: nodeid.clone(),
        dur: 0.0,
        outcomes: vec![Outcome {
            when: "call".into(),
            cat: "failed".into(),
            longrepr: Some(format!("worker crashed while running this test\n\n{}", tail(stderr, 30))),
            msg: Some("worker crashed".into()),
            sections: Vec::new(),
            reason: None,
        }],
    });
    Some(nodeid)
}

/// `--deselect` args for everything that already ran, or None when nothing is left.
fn resume(slot: &Slot) -> Option<Vec<String>> {
    if slot.collected.is_some_and(|n| slot.finished.len() >= n) {
        return None;
    }
    Some(slot.finished.iter().flat_map(|id| ["--deselect".to_string(), id.clone()]).collect())
}

fn update_cache(cache: &mut Cache, files: &[TestFile], summary: &Summary, module_time: &HashMap<String, f64>) {
    let mut per_file: HashMap<&str, f64> = HashMap::new();
    for r in &summary.reports {
        *per_file.entry(file_of(&r.nodeid)).or_default() += r.dur;
    }
    for f in files.iter().filter(|f| f.selectors.is_none()) {
        if let Some(d) = per_file.get(f.rel.as_str()) {
            cache.record_duration(&f.rel, d + module_time.get(&f.rel).copied().unwrap_or(0.0));
        }
    }

    for r in &summary.reports {
        let bad = matches!(main_outcome(&r.outcomes).map(|o| o.cat.as_str()), Some("failed" | "error"));
        if bad {
            cache.lastfailed.insert(r.nodeid.clone());
        } else {
            cache.lastfailed.remove(&r.nodeid);
        }
    }
    for (nodeid, _) in &summary.collect_errors {
        cache.lastfailed.insert(nodeid.clone());
    }
    // A file that collected cleanly this time is no longer a collection failure.
    for f in files {
        if !summary.collect_errors.iter().any(|(id, _)| *id == f.rel) {
            cache.lastfailed.remove(&f.rel);
        }
    }
}

pub fn file_of(nodeid: &str) -> &str {
    nodeid.split("::").next().unwrap_or(nodeid)
}

fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.trim_end().lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}
