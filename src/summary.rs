//! Aggregated results of a run, counted the way pytest's terminal summary does.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::coverage;
use crate::text::{plural, thousands};
use crate::worker::{Outcome, TestReport};

/// pytest's order in the final summary line.
const KNOWN: &[&str] =
    &["failed", "passed", "skipped", "deselected", "xfailed", "xpassed", "flaky", "warnings", "error"];

#[derive(Debug, Clone)]
pub struct Problem {
    pub nodeid: String,
    pub outcome: Outcome,
}

#[derive(Debug, Default)]
pub struct Summary {
    pub counts: BTreeMap<String, usize>,
    pub problems: Vec<Problem>,
    pub collect_errors: Vec<(String, String)>,
    pub skipped: Vec<(String, String)>,
    pub warnings: Vec<String>,
    pub reports: Vec<TestReport>,
    /// Errors from workers themselves: usage errors, crashes, missing pytest.
    pub internal: Vec<String>,
    pub elapsed: Duration,
    pub workers: usize,
    pub versions: Option<(String, String)>,
    /// Tests that failed and then passed on a rerun, with the rerun that passed.
    pub flaky: Vec<(String, usize)>,
    pub coverage: Option<coverage::Report>,
}

impl Summary {
    pub fn add(&mut self, report: TestReport) {
        for o in &report.outcomes {
            *self.counts.entry(o.cat.clone()).or_default() += 1;
            match o.cat.as_str() {
                "failed" | "error" => self.problems.push(Problem { nodeid: report.nodeid.clone(), outcome: o.clone() }),
                "skipped" => self.skipped.push((report.nodeid.clone(), o.reason.clone().unwrap_or_default())),
                _ => {}
            }
        }
        self.reports.push(report);
    }

    /// Node ids of tests that failed or errored.
    pub fn failed_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for p in &self.problems {
            if !ids.contains(&p.nodeid) {
                ids.push(p.nodeid.clone());
            }
        }
        ids
    }

    /// Takes a rerun that passed in place of the original failure.
    pub fn mark_flaky(&mut self, report: TestReport, round: usize) {
        if let Some(i) = self.reports.iter().position(|r| r.nodeid == report.nodeid) {
            let old = self.reports.remove(i);
            for o in &old.outcomes {
                if let Some(n) = self.counts.get_mut(&o.cat) {
                    *n = n.saturating_sub(1);
                }
            }
        }
        self.problems.retain(|p| p.nodeid != report.nodeid);
        self.flaky.push((report.nodeid.clone(), round));
        *self.counts.entry("flaky".into()).or_default() += 1;
        self.add(report);
    }

    pub fn count(&self, key: &str) -> usize {
        self.counts.get(key).copied().unwrap_or(0)
    }

    pub fn is_failure(&self) -> bool {
        self.count("failed") > 0 || self.count("error") > 0 || !self.collect_errors.is_empty()
    }

    /// Same exit codes as pytest.
    pub fn exit_code(&self) -> i32 {
        if !self.internal.is_empty() {
            3
        } else if !self.collect_errors.is_empty() {
            // pytest reports collection errors as an interrupted session.
            2
        } else if self.is_failure() || self.coverage.as_ref().is_some_and(coverage::Report::below_minimum) {
            1
        } else if self.reports.is_empty() {
            5
        } else {
            0
        }
    }

    /// Parts of the final line, e.g. `[("2 failed", "red"), ("10 passed", "green")]`.
    pub fn line_parts(&self) -> Vec<(String, &'static str)> {
        let mut counts = self.counts.clone();
        counts.insert("deselected".into(), self.count("deselected"));
        counts.insert("warnings".into(), self.warnings.len());
        let errors = self.count("error") + self.collect_errors.len();
        counts.insert("error".into(), errors);

        let mut keys: Vec<String> = KNOWN.iter().map(|s| s.to_string()).collect();
        keys.extend(counts.keys().filter(|k| !KNOWN.contains(&k.as_str())).cloned());

        keys.into_iter()
            .filter_map(|key| {
                let n = counts.get(&key).copied().unwrap_or(0);
                if n == 0 {
                    return None;
                }
                let text = match key.as_str() {
                    "error" => plural(n, "error"),
                    "warnings" => plural(n, "warning"),
                    _ => format!("{} {key}", thousands(n)),
                };
                let color = match key.as_str() {
                    "failed" | "error" => "red",
                    "passed" => "green",
                    _ => "yellow",
                };
                Some((text, color))
            })
            .collect()
    }

    pub fn status_line(&self) -> String {
        let parts: Vec<String> = self.line_parts().into_iter().map(|(t, _)| t).collect();
        let body = if parts.is_empty() { "no tests ran".to_string() } else { parts.join(", ") };
        format!("{body} in {:.2}s", self.elapsed.as_secs_f64())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(id: &str, cats: &[&str]) -> TestReport {
        TestReport {
            nodeid: id.into(),
            dur: 0.0,
            outcomes: cats
                .iter()
                .map(|c| Outcome {
                    when: "call".into(),
                    cat: c.to_string(),
                    longrepr: None,
                    msg: None,
                    sections: vec![],
                    reason: None,
                })
                .collect(),
        }
    }

    #[test]
    fn pytest_style_line() {
        let mut s = Summary::default();
        s.add(report("a", &["passed"]));
        s.add(report("b", &["failed", "error"]));
        s.add(report("c", &["skipped"]));
        s.add(report("d", &["passed"]));
        assert_eq!(s.status_line(), "1 failed, 2 passed, 1 skipped, 1 error in 0.00s");
        assert_eq!(s.exit_code(), 1);
    }

    #[test]
    fn exit_codes() {
        assert_eq!(Summary::default().exit_code(), 5);
        let mut s = Summary::default();
        s.add(report("a", &["passed"]));
        assert_eq!(s.exit_code(), 0);
        s.collect_errors.push(("x".into(), "boom".into()));
        assert_eq!(s.exit_code(), 2);
    }
}
