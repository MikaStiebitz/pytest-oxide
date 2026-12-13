//! `pyox mcp`: a Model Context Protocol server on stdio, so coding agents can run tests as a
//! tool call instead of through a shell. Each call runs pyox itself with `--format llm`.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use serde_json::{Value, json};

const PROTOCOLS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
/// Agents pay for every character we return.
const MAX_OUTPUT: usize = 40_000;

const INSTRUCTIONS: &str = "pyox runs a Python project's pytest suite in parallel and reports only \
failures, with short tracebacks, plus one summary line. Use run_tests instead of running pytest in a \
shell. After editing code, run_tests with affected=true runs only the tests your changes can reach; \
last_failed=true rechecks what failed before.";

pub fn serve() -> ExitCode {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                let reply = json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": e.to_string()}});
                let _ = writeln!(out, "{reply}");
                continue;
            }
        };
        let method = msg.get("method").and_then(Value::as_str).unwrap_or_default();
        let result = handle(method, msg.get("params").unwrap_or(&Value::Null));
        // Notifications get no answer.
        let Some(id) = msg.get("id").cloned() else { continue };
        let reply = match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
        };
        if writeln!(out, "{reply}").and_then(|_| out.flush()).is_err() {
            break;
        }
    }
    ExitCode::SUCCESS
}

fn handle(method: &str, params: &Value) -> Result<Value, (i64, String)> {
    match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or_default();
            let version = PROTOCOLS.iter().find(|v| **v == asked).unwrap_or(&PROTOCOLS[0]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "pyox", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let argv = match name {
                "run_tests" => run_args(&args),
                "list_tests" => list_args(&args),
                _ => return Err((-32602, format!("unknown tool: {name}"))),
            };
            Ok(match argv {
                Ok(argv) => call(&argv, args.get("project_dir").and_then(Value::as_str)),
                Err(msg) => json!({"content": [{"type": "text", "text": msg}], "isError": true}),
            })
        }
        m if m.starts_with("notifications/") => Ok(Value::Null),
        _ => Err((-32601, format!("method not found: {method}"))),
    }
}

fn tools() -> Value {
    let common = json!({
        "paths": {"type": "array", "items": {"type": "string"}, "description": "Files, directories or node ids (path::Class::test). Default: the whole suite."},
        "keyword": {"type": "string", "description": "pytest -k expression, e.g. \"login and not slow\"."},
        "marker": {"type": "string", "description": "pytest -m expression."},
        "affected": {"type": "boolean", "description": "Only tests that uncommitted changes (or changes since `base`) can affect."},
        "base": {"type": "string", "description": "Git ref to compare against with `affected`, e.g. \"main\". Default HEAD."},
        "project_dir": {"type": "string", "description": "Project directory. Default: the server's working directory."},
    });
    let mut run = common.clone();
    let extra = json!({
        "last_failed": {"type": "boolean", "description": "Only rerun the tests that failed last time."},
        "maxfail": {"type": "integer", "minimum": 1, "description": "Stop after this many failures."},
        "timeout": {"type": "number", "description": "Fail any test running longer than this many seconds and show where it hung."},
        "reruns": {"type": "integer", "minimum": 0, "description": "Rerun failures this many times; passes on rerun are reported as flaky."},
        "coverage": {"type": "string", "description": "Measure coverage of this package or directory; reports missing lines per file."},
        "pytest_args": {"type": "array", "items": {"type": "string"}, "description": "Extra arguments passed to pytest as-is."},
    });
    run.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    json!([
        {
            "name": "run_tests",
            "title": "Run tests",
            "description": "Run the project's pytest tests in parallel. Returns failures with short tracebacks and a pytest-style summary line; passing tests are only counted.",
            "inputSchema": {"type": "object", "properties": run},
            "annotations": {"readOnlyHint": false, "openWorldHint": false},
        },
        {
            "name": "list_tests",
            "title": "List tests",
            "description": "List test node ids without running or importing anything (static analysis).",
            "inputSchema": {"type": "object", "properties": common},
            "annotations": {"readOnlyHint": true, "openWorldHint": false},
        },
    ])
}

fn selection_args(args: &Value) -> Result<Vec<String>, String> {
    let mut argv = Vec::new();
    if let Some(k) = str_arg(args, "keyword")? {
        argv.extend(["-k".into(), k]);
    }
    if let Some(m) = str_arg(args, "marker")? {
        argv.extend(["-m".into(), m]);
    }
    if bool_arg(args, "affected")? {
        argv.push(match str_arg(args, "base")? {
            Some(base) => format!("--affected={base}"),
            None => "--affected".into(),
        });
    }
    argv.extend(list_arg(args, "paths")?);
    Ok(argv)
}

fn run_args(args: &Value) -> Result<Vec<String>, String> {
    let mut argv: Vec<String> = ["--format", "llm", "--color", "never"].map(String::from).to_vec();
    argv.extend(selection_args(args)?);
    if bool_arg(args, "last_failed")? {
        argv.push("--lf".into());
    }
    if let Some(n) = args.get("maxfail").and_then(Value::as_u64) {
        argv.push(format!("--maxfail={n}"));
    }
    if let Some(t) = args.get("timeout").and_then(Value::as_f64) {
        argv.push(format!("--timeout={t}"));
    }
    if let Some(n) = args.get("reruns").and_then(Value::as_u64) {
        argv.push(format!("--reruns={n}"));
    }
    if let Some(src) = str_arg(args, "coverage")? {
        argv.extend([format!("--cov={src}"), "--cov-report=term-missing:skip-covered".into()]);
    }
    let passthrough = list_arg(args, "pytest_args")?;
    if !passthrough.is_empty() {
        argv.push("--".into());
        argv.extend(passthrough);
    }
    Ok(argv)
}

fn list_args(args: &Value) -> Result<Vec<String>, String> {
    let mut argv: Vec<String> = ["--collect-only", "--format", "llm", "--color", "never"].map(String::from).to_vec();
    argv.extend(selection_args(args)?);
    Ok(argv)
}

/// Runs pyox and turns its output into a tool result. Test failures are a normal result;
/// only pyox itself failing (exit 3 or 4) is a tool error.
fn call(argv: &[String], dir: Option<&str>) -> Value {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("pyox"));
    let mut cmd = Command::new(exe);
    cmd.args(argv).env_remove("PYOX_FORMAT").env_remove("PYOX_ADDOPTS");
    if let Some(dir) = dir {
        cmd.current_dir(dir);
    }
    let (text, error) = match cmd.output() {
        Ok(out) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&out.stderr);
            if !stderr.trim().is_empty() {
                text.push_str(&format!("\n{}", stderr.trim_end()));
            }
            (text, matches!(out.status.code(), Some(3 | 4) | None))
        }
        Err(e) => (format!("could not start pyox: {e}"), true),
    };
    json!({"content": [{"type": "text", "text": shorten(text.trim())}], "isError": error})
}

fn shorten(text: &str) -> String {
    if text.len() <= MAX_OUTPUT {
        return text.to_string();
    }
    let mut cut = MAX_OUTPUT;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    // The summary line is at the end; keep it.
    let last = text.lines().last().unwrap_or_default();
    format!("{}\n[… output cut at {MAX_OUTPUT} characters]\n{last}", &text[..cut])
}

fn str_arg(args: &Value, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("`{key}` must be a string")),
    }
}

fn bool_arg(args: &Value, key: &str) -> Result<bool, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("`{key}` must be true or false")),
    }
}

fn list_arg(args: &Value, key: &str) -> Result<Vec<String>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| v.as_str().map(String::from).ok_or_else(|| format!("`{key}` must be strings")))
            .collect(),
        Some(Value::String(s)) => Ok(vec![s.clone()]),
        Some(_) => Err(format!("`{key}` must be a list of strings")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negotiates_protocol() {
        let r = handle("initialize", &json!({"protocolVersion": "2025-03-26"})).unwrap();
        assert_eq!(r["protocolVersion"], "2025-03-26");
        let r = handle("initialize", &json!({"protocolVersion": "1999-01-01"})).unwrap();
        assert_eq!(r["protocolVersion"], PROTOCOLS[0]);
    }

    #[test]
    fn builds_run_args() {
        let argv = run_args(&json!({
            "paths": ["tests/api"],
            "keyword": "login",
            "affected": true,
            "base": "main",
            "timeout": 30,
            "pytest_args": ["-p", "no:randomly"],
        }))
        .unwrap();
        assert_eq!(
            argv,
            [
                "--format",
                "llm",
                "--color",
                "never",
                "-k",
                "login",
                "--affected=main",
                "tests/api",
                "--timeout=30",
                "--",
                "-p",
                "no:randomly"
            ]
        );
    }

    #[test]
    fn rejects_bad_arguments() {
        assert!(run_args(&json!({"keyword": 3})).is_err());
        assert_eq!(handle("nope", &json!({})).unwrap_err().0, -32601);
    }

    #[test]
    fn keeps_summary_when_cutting() {
        let long = format!("{}\n1 failed in 1.00s", "x".repeat(MAX_OUTPUT * 2));
        assert!(shorten(&long).ends_with("1 failed in 1.00s"));
    }
}
