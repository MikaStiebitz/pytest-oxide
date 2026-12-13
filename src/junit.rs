//! JUnit XML in the shape pytest's `--junitxml` writes, so CI dashboards keep working.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::report::main_outcome;
use crate::summary::Summary;

pub fn write(path: &Path, summary: &Summary) -> std::io::Result<()> {
    let tests = summary.reports.len() + summary.collect_errors.len();
    let count = |cats: &[&str]| {
        summary
            .reports
            .iter()
            .filter(|r| main_outcome(&r.outcomes).is_some_and(|o| cats.contains(&o.cat.as_str())))
            .count()
    };
    let failures = count(&["failed"]);
    let errors = count(&["error"]) + summary.collect_errors.len();
    let skipped = count(&["skipped", "xfailed"]);

    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<testsuites name=\"pyox\">\n");
    let _ = writeln!(
        xml,
        "  <testsuite name=\"pyox\" tests=\"{tests}\" failures=\"{failures}\" errors=\"{errors}\" skipped=\"{skipped}\" time=\"{:.3}\">",
        summary.elapsed.as_secs_f64()
    );

    for (nodeid, text) in &summary.collect_errors {
        let (classname, name) = split_nodeid(nodeid);
        let _ = writeln!(xml, "    <testcase classname=\"{}\" name=\"{}\" time=\"0\">", esc(&classname), esc(&name));
        let _ = writeln!(xml, "      <error message=\"collection failure\">{}</error>", esc(text));
        xml.push_str("    </testcase>\n");
    }

    for r in &summary.reports {
        let (classname, name) = split_nodeid(&r.nodeid);
        let _ = writeln!(
            xml,
            "    <testcase classname=\"{}\" name=\"{}\" time=\"{:.3}\">",
            esc(&classname),
            esc(&name),
            r.dur
        );
        if let Some(o) = main_outcome(&r.outcomes) {
            let msg = esc(o.msg.as_deref().or(o.reason.as_deref()).unwrap_or(""));
            let body = esc(o.longrepr.as_deref().unwrap_or(""));
            match o.cat.as_str() {
                "failed" => {
                    let _ = writeln!(xml, "      <failure message=\"{msg}\">{body}</failure>");
                }
                "error" => {
                    let _ = writeln!(xml, "      <error message=\"{msg}\">{body}</error>");
                }
                "skipped" | "xfailed" => {
                    let _ = writeln!(xml, "      <skipped message=\"{msg}\"/>");
                }
                _ => {}
            }
        }
        xml.push_str("    </testcase>\n");
    }
    xml.push_str("  </testsuite>\n</testsuites>\n");

    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, xml)
}

/// `tests/test_a.py::TestX::test_y` -> (`tests.test_a.TestX`, `test_y`), like pytest.
fn split_nodeid(nodeid: &str) -> (String, String) {
    let mut parts: Vec<&str> = nodeid.split("::").collect();
    let name = parts.pop().unwrap_or_default().to_string();
    let mut class: Vec<String> = Vec::new();
    if let Some(file) = parts.first() {
        class.push(file.trim_end_matches(".py").replace('/', "."));
    }
    class.extend(parts.iter().skip(1).map(|s| s.to_string()));
    (class.join("."), name)
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XML 1.0 forbids most control characters; ANSI escapes would break parsers.
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classnames_like_pytest() {
        assert_eq!(
            split_nodeid("tests/test_a.py::TestX::test_y[1]"),
            ("tests.test_a.TestX".into(), "test_y[1]".into())
        );
        assert_eq!(split_nodeid("test_b.py::test_z"), ("test_b".into(), "test_z".into()));
    }

    #[test]
    fn escapes_xml() {
        assert_eq!(esc("a<b & \"c\"\x1b[31m"), "a&lt;b &amp; &quot;c&quot;[31m");
    }
}
