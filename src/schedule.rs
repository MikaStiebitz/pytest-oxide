//! Splits test files across workers: longest-processing-time-first on known durations.

use crate::cache::Cache;
use crate::discover::TestFile;

/// Rough cost when a file has never been timed.
const PER_FILE: f64 = 0.004;
const PER_TEST: f64 = 0.0015;

#[derive(Debug, Clone)]
pub struct Job {
    pub rel: String,
    /// Arguments handed to pytest: the file, or its selected node ids.
    pub args: Vec<String>,
    pub weight: f64,
}

pub fn jobs(files: &[TestFile], cache: &Cache) -> Vec<Job> {
    files
        .iter()
        .map(|f| {
            let path = f.path.to_string_lossy();
            let args = match &f.selectors {
                None => vec![path.to_string()],
                Some(sels) => sels.iter().map(|s| format!("{path}::{s}")).collect(),
            };
            let count = f.selected_items().count();
            let estimate = PER_FILE + PER_TEST * count as f64;
            let weight = match (&f.selectors, cache.durations.get(&f.rel)) {
                (None, Some(&d)) => d,
                _ => estimate,
            };
            Job { rel: f.rel.clone(), args, weight }
        })
        .collect()
}

/// How many workers are worth starting. Each one pays for a Python + pytest startup.
pub fn worker_count(requested: Option<usize>, jobs: &[Job]) -> usize {
    let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let want = match requested {
        Some(n) => n,
        None => {
            // Workers start in parallel, so extras cost CPU rather than wall time.
            // Only runs that are over in a blink are better off on fewer interpreters.
            let total: f64 = jobs.iter().map(|j| j.weight).sum();
            if total < 0.5 { ((total / 0.1).ceil() as usize).clamp(1, cpus) } else { cpus }
        }
    };
    want.clamp(1, jobs.len().max(1))
}

pub fn partition(mut jobs: Vec<Job>, workers: usize) -> Vec<Vec<Job>> {
    jobs.sort_by(|a, b| b.weight.total_cmp(&a.weight).then_with(|| a.rel.cmp(&b.rel)));
    let mut bins: Vec<(f64, Vec<Job>)> = (0..workers.max(1)).map(|_| (0.0, Vec::new())).collect();
    for job in jobs {
        let bin = bins.iter_mut().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        bin.0 += job.weight;
        bin.1.push(job);
    }
    bins.into_iter()
        .map(|(_, mut jobs)| {
            // Keep pytest's usual file order inside one worker.
            jobs.sort_by(|a, b| a.rel.cmp(&b.rel));
            jobs
        })
        .filter(|jobs| !jobs.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(rel: &str, weight: f64) -> Job {
        Job { rel: rel.into(), args: vec![rel.into()], weight }
    }

    #[test]
    fn balances_by_weight() {
        let jobs = vec![job("a", 5.0), job("b", 3.0), job("c", 3.0), job("d", 2.0), job("e", 1.0)];
        let bins = partition(jobs, 2);
        let loads: Vec<f64> = bins.iter().map(|b| b.iter().map(|j| j.weight).sum()).collect();
        assert_eq!(loads.iter().sum::<f64>(), 14.0);
        assert!((loads[0] - loads[1]).abs() <= 2.0, "{loads:?}");
    }

    #[test]
    fn never_more_workers_than_jobs() {
        let jobs = vec![job("a", 100.0), job("b", 100.0)];
        assert_eq!(worker_count(Some(16), &jobs), 2);
        assert_eq!(partition(jobs, 8).len(), 2);
    }

    #[test]
    fn tiny_suites_use_one_worker() {
        assert_eq!(worker_count(None, &[job("a", 0.01), job("b", 0.01)]), 1);
    }
}
