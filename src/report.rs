//! Terminal, agent (`llm`) and JSON output.

use std::io::{self, IsTerminal, Write};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::cli::Format;
use crate::summary::Summary;
use crate::text::{plural, thousands};
use crate::worker::{Outcome, TestReport};

/// Lines of traceback kept per failure in `llm` output.
const LLM_MAX_LINES: usize = 60;

#[derive(Clone, Copy)]
pub struct Style {
    pub on: bool,
}

impl Style {
    fn paint(&self, s: &str, code: &str) -> String {
        if self.on { format!("\x1b[{code}m{s}\x1b[0m") } else { s.to_string() }
    }
    fn red(&self, s: &str) -> String {
        self.paint(s, "31")
    }
    fn green(&self, s: &str) -> String {
        self.paint(s, "32")
    }
    fn yellow(&self, s: &str) -> String {
        self.paint(s, "33")
    }
    fn bold(&self, s: &str) -> String {
        self.paint(s, "1")
    }
    fn dim(&self, s: &str) -> String {
        self.paint(s, "2")
    }
    fn named(&self, s: &str, color: &str) -> String {
        match color {
            "red" => self.red(s),
            "green" => self.green(s),
            _ => self.yellow(s),
        }
    }
}

pub struct Reporter {
    format: Format,
    style: Style,
    live: bool,
    verbose: u8,
    durations: Option<usize>,
    total: usize,
    done: usize,
    failed: usize,
    started: Instant,
    last_draw: Option<Instant>,
    drawn: bool,
    /// Prints nothing, for reruns whose results are merged into the first run.
    quiet: bool,
}

impl Reporter {
    pub fn new(format: Format, color: bool, verbose: u8, durations: Option<usize>) -> Reporter {
        let tty = io::stdout().is_terminal();
        Reporter {
            format,
            style: Style { on: color && format == Format::Pretty },
            live: tty && format == Format::Pretty,
            verbose,
            durations,
            total: 0,
            done: 0,
            failed: 0,
            started: Instant::now(),
            last_draw: None,
            drawn: false,
            quiet: false,
        }
    }

    pub fn quiet() -> Reporter {
        let mut r = Reporter::new(Format::Json, false, 0, None);
        r.quiet = true;
        r
    }

    pub fn header(&mut self, tests: usize, files: usize, workers: usize, note: Option<&str>) {
        self.total = tests;
        self.started = Instant::now();
        if self.format != Format::Pretty || self.quiet {
            return;
        }
        let s = self.style;
        let mut line = format!(
            "{} {} {} {} in {}",
            s.bold("pyox"),
            s.dim(&format!("v{}", env!("CARGO_PKG_VERSION"))),
            s.dim("·"),
            plural(tests, "test"),
            plural(files, "file"),
        );
        if workers > 0 {
            line.push_str(&format!(" {} {}", s.dim("·"), plural(workers, "worker")));
        }
        if let Some(note) = note {
            line.push_str(&format!(" {} {}", s.dim("·"), note));
        }
        println!("{line}");
    }

    pub fn note(&mut self, msg: &str) {
        if self.quiet {
            return;
        }
        match self.format {
            Format::Pretty => {
                self.clear();
                println!("{}", self.style.dim(msg));
            }
            Format::Llm => println!("{msg}"),
            Format::Json => {}
        }
    }

    pub fn set_total(&mut self, n: usize) {
        self.total = n.max(self.done);
    }

    pub fn test(&mut self, r: &TestReport) {
        self.done += 1;
        let main = main_outcome(&r.outcomes);
        let bad = matches!(main.map(|o| o.cat.as_str()), Some("failed" | "error"));
        if bad {
            self.failed += 1;
        }
        if self.quiet {
            return;
        }

        match self.format {
            Format::Json => {
                let o = main.cloned();
                let line = json!({
                    "event": "test",
                    "nodeid": r.nodeid,
                    "outcome": o.as_ref().map(|o| o.cat.as_str()).unwrap_or("passed"),
                    "duration": round(r.dur),
                    "message": o.as_ref().and_then(|o| o.msg.clone()),
                    "longrepr": o.as_ref().filter(|_| bad).and_then(|o| o.longrepr.clone()),
                });
                println!("{line}");
            }
            Format::Llm => {}
            Format::Pretty => {
                let cat = main.map(|o| o.cat.as_str()).unwrap_or("passed");
                if bad || self.verbose > 0 {
                    self.clear();
                    println!("{} {} {}", self.badge(cat), r.nodeid, self.style.dim(&format!("{:.2}s", r.dur)));
                }
                self.draw(false);
            }
        }
    }

    pub fn collect_error(&mut self, nodeid: &str) {
        if self.format == Format::Pretty && !self.quiet {
            self.clear();
            println!("{} {}", self.badge("error"), nodeid);
        }
    }

    pub fn tick(&mut self) {
        self.draw(false);
    }

    fn badge(&self, cat: &str) -> String {
        let s = self.style;
        let label = format!("{:<7}", cat.to_uppercase());
        match cat {
            "failed" | "error" => s.red(&label),
            "passed" => s.green(&label),
            _ => s.yellow(&label),
        }
    }

    fn draw(&mut self, force: bool) {
        if !self.live || self.quiet {
            return;
        }
        let now = Instant::now();
        if !force && self.last_draw.is_some_and(|t| now - t < Duration::from_millis(40)) {
            return;
        }
        self.last_draw = Some(now);
        let s = self.style;
        let failed =
            if self.failed > 0 { format!("  {}", s.red(&format!("{} failed", self.failed))) } else { String::new() };
        let line = format!(
            "{} {}/{}{}  {}",
            s.dim("▸"),
            thousands(self.done),
            thousands(self.total.max(self.done)),
            failed,
            s.dim(&format!("{:.1}s", self.started.elapsed().as_secs_f64())),
        );
        print!("\r\x1b[2K{line}");
        let _ = io::stdout().flush();
        self.drawn = true;
    }

    fn clear(&mut self) {
        if self.drawn {
            print!("\r\x1b[2K");
            self.drawn = false;
        }
    }

    pub fn finish(&mut self, summary: &Summary) {
        self.clear();
        if self.quiet {
            return;
        }
        match self.format {
            Format::Pretty => self.finish_pretty(summary),
            Format::Llm => self.finish_llm(summary),
            Format::Json => {
                let counts: serde_json::Map<String, serde_json::Value> =
                    summary.counts.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
                println!(
                    "{}",
                    json!({
                        "event": "summary",
                        "counts": counts,
                        "collection_errors": summary.collect_errors.iter().map(|(id, text)| json!({"nodeid": id, "longrepr": text})).collect::<Vec<_>>(),
                        "warnings": summary.warnings.len(),
                        "flaky": summary.flaky.iter().map(|(id, _)| id).collect::<Vec<_>>(),
                        "coverage": summary.coverage.as_ref().map(|c| json!({
                            "total": round(c.total),
                            "fail_under": c.fail_under,
                            "written": c.written,
                        })),
                        "duration": round(summary.elapsed.as_secs_f64()),
                        "workers": summary.workers,
                        "exit_code": summary.exit_code(),
                    })
                );
            }
        }
        let _ = io::stdout().flush();
    }

    fn finish_pretty(&self, summary: &Summary) {
        let s = self.style;
        let width = term_width();

        if !summary.collect_errors.is_empty() {
            println!("\n{}", s.red(&rule("ERRORS", '=', width)));
            for (nodeid, text) in &summary.collect_errors {
                println!("{}", s.red(&rule(&format!("ERROR collecting {nodeid}"), '_', width)));
                println!("{}", text.trim_end());
            }
        }

        if !summary.problems.is_empty() {
            println!("\n{}", s.red(&rule("FAILURES", '=', width)));
            for p in &summary.problems {
                let title = match p.outcome.when.as_str() {
                    "call" => p.nodeid.clone(),
                    when => format!("{} at {when}", p.nodeid),
                };
                println!("{}", s.red(&rule(&title, '_', width)));
                if let Some(text) = &p.outcome.longrepr {
                    println!("{}", text.trim_end());
                }
                for (title, body) in &p.outcome.sections {
                    println!("{}", s.dim(&rule(title, '-', width)));
                    println!("{}", body.trim_end());
                }
            }
        }

        for msg in &summary.internal {
            println!("\n{}", s.red(&rule("INTERNAL ERROR", '=', width)));
            println!("{}", msg.trim_end());
        }

        if let Some(n) = self.durations {
            let mut slow: Vec<&TestReport> = summary.reports.iter().collect();
            slow.sort_by(|a, b| b.dur.total_cmp(&a.dur));
            println!("\n{}", s.bold(&format!("slowest {}", plural(n.min(slow.len()), "test"))));
            for r in slow.into_iter().take(n) {
                println!("  {}  {}", s.yellow(&format!("{:>7.2}s", r.dur)), r.nodeid);
            }
        }

        if !summary.flaky.is_empty() {
            println!("\n{}", s.yellow(&rule("flaky: failed, then passed on a rerun", '=', width)));
            for (nodeid, round) in &summary.flaky {
                println!("{} {nodeid} {}", s.yellow("FLAKY "), s.dim(&format!("(rerun {round})")));
            }
        }

        if let Some(cov) = &summary.coverage {
            println!("\n{}", s.bold(&rule("coverage", '-', width)));
            if !cov.text.is_empty() {
                println!("{}", cov.text.trim_end());
            }
            for line in &cov.written {
                println!("{line}");
            }
            println!("{}", coverage_verdict(cov, s));
        }

        if summary.is_failure() {
            println!("\n{}", s.bold("short test summary"));
            for (nodeid, _) in &summary.collect_errors {
                println!("{} {nodeid}", s.red("ERROR "));
            }
            for p in &summary.problems {
                let label = if p.outcome.cat == "error" { "ERROR " } else { "FAILED" };
                let msg = p.outcome.msg.as_deref().map(|m| format!(" - {m}")).unwrap_or_default();
                println!(
                    "{} {}{}",
                    s.red(label),
                    p.nodeid,
                    s.dim(&truncate(&msg, width.saturating_sub(p.nodeid.len() + 8)))
                );
            }
        }

        let parts = summary.line_parts();
        let body = if parts.is_empty() {
            s.yellow("no tests ran")
        } else {
            parts.iter().map(|(t, c)| s.named(t, c)).collect::<Vec<_>>().join(", ")
        };
        let mut tail = format!("{:.2}s", summary.elapsed.as_secs_f64());
        if let Some((py, pt)) = &summary.versions {
            tail.push_str(&format!(" · {} · python {py} · pytest {pt}", plural(summary.workers, "worker")));
        }
        println!("\n{} {} {}", body, s.dim("in"), s.dim(&tail));
    }

    fn finish_llm(&self, summary: &Summary) {
        for (nodeid, text) in &summary.collect_errors {
            println!("ERROR collecting {nodeid}\n{}\n", clip(text));
        }
        for p in &summary.problems {
            let label = if p.outcome.cat == "error" { "ERROR" } else { "FAILED" };
            let when = if p.outcome.when == "call" { String::new() } else { format!(" (at {})", p.outcome.when) };
            println!("{label} {}{when}", p.nodeid);
            if let Some(text) = &p.outcome.longrepr {
                println!("{}", clip(text));
            }
            for (title, body) in &p.outcome.sections {
                println!("[{}]\n{}", title.to_lowercase(), clip(body));
            }
            println!();
        }
        for msg in &summary.internal {
            println!("INTERNAL ERROR\n{}\n", clip(msg));
        }
        for (nodeid, round) in &summary.flaky {
            println!("FLAKY {nodeid} (failed, then passed on rerun {round})");
        }
        if let Some(cov) = &summary.coverage {
            // The full table only when someone asked for it; the total is usually enough.
            if !cov.text.is_empty() {
                println!("{}", cov.text.trim_end());
            }
            println!("{}", coverage_verdict(cov, Style { on: false }));
        }
        println!("{}", summary.status_line());
    }
}

fn coverage_verdict(cov: &crate::coverage::Report, s: Style) -> String {
    match cov.fail_under {
        Some(min) if cov.below_minimum() => {
            s.red(&format!("FAIL required coverage of {min}% not reached, total coverage {}", cov.total_text()))
        }
        Some(min) => s.green(&format!("required coverage of {min}% reached, total coverage {}", cov.total_text())),
        None => format!("total coverage {}", cov.total_text()),
    }
}

/// Worst outcome of a test across setup/call/teardown.
pub fn main_outcome(outcomes: &[Outcome]) -> Option<&Outcome> {
    outcomes
        .iter()
        .find(|o| matches!(o.cat.as_str(), "failed" | "error"))
        .or_else(|| outcomes.iter().rev().find(|o| o.when == "call"))
        .or_else(|| outcomes.last())
}

fn clip(text: &str) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    if lines.len() <= LLM_MAX_LINES {
        return lines.join("\n");
    }
    // Tracebacks end with the interesting part, so keep the tail.
    let cut = lines.len() - LLM_MAX_LINES;
    format!("[… {cut} lines cut]\n{}", lines[cut..].join("\n"))
}

fn rule(title: &str, fill: char, width: usize) -> String {
    let title = format!(" {title} ");
    let len = title.chars().count();
    if len + 4 >= width {
        return format!("{fill}{fill}{title}{fill}{fill}");
    }
    let left = (width - len) / 2;
    let right = width - len - left;
    format!("{}{}{}", fill.to_string().repeat(left), title, fill.to_string().repeat(right))
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max || max < 4 {
        return s.to_string();
    }
    let cut: String = s.chars().take(max - 1).collect();
    format!("{cut}…")
}

fn term_width() -> usize {
    std::env::var("COLUMNS").ok().and_then(|c| c.parse().ok()).filter(|&w| w > 20).unwrap_or(88)
}

fn round(x: f64) -> f64 {
    (x * 10000.0).round() / 10000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_centered() {
        assert_eq!(rule("X", '=', 11), "==== X ====");
    }

    #[test]
    fn clip_keeps_tail() {
        let text: Vec<String> = (0..100).map(|i| i.to_string()).collect();
        let out = clip(&text.join("\n"));
        assert!(out.starts_with("[… 40 lines cut]"));
        assert!(out.ends_with("99"));
    }
}
