//! Worker processes: a Python interpreter running `harness.py` around a real pytest session.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::Deserialize;

const HARNESS: &str = include_str!("harness.py");
/// How much worker stderr we keep around for crash reports.
const STDERR_TAIL: usize = 32 * 1024;

#[derive(Debug, Deserialize)]
#[serde(tag = "ev", rename_all = "snake_case")]
pub enum Event {
    Hello { python: String, pytest: String },
    Collected { n: usize },
    Deselected { n: usize },
    CollectError { nodeid: String, longrepr: String },
    Module { nodeid: String, dur: f64 },
    Start { nodeid: String },
    Test(TestReport),
    Warning { nodeid: String, text: String },
    Fatal { text: String },
    Done { exit: i32 },
}

#[derive(Debug, Clone, Deserialize)]
pub struct TestReport {
    pub nodeid: String,
    pub dur: f64,
    pub outcomes: Vec<Outcome>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Outcome {
    pub when: String,
    /// pytest's status category: passed, failed, error, skipped, xfailed, xpassed, ...
    pub cat: String,
    #[serde(default)]
    pub longrepr: Option<String>,
    #[serde(default)]
    pub msg: Option<String>,
    #[serde(default)]
    pub sections: Vec<(String, String)>,
    #[serde(default)]
    pub reason: Option<String>,
}

pub enum Msg {
    Event(usize, Event),
    Exit { worker: usize, stderr: String },
}

pub struct Spec<'a> {
    pub id: usize,
    pub count: usize,
    pub run_uid: &'a str,
    pub python: &'a Path,
    pub cwd: &'a Path,
    pub args: Vec<String>,
    pub color: bool,
    pub env: &'a [(String, String)],
    /// Forward worker stderr live instead of buffering it (`-s`).
    pub live_output: bool,
    pub coverage: Option<&'a serde_json::Value>,
}

#[derive(Clone)]
pub struct Worker {
    child: Arc<Mutex<Child>>,
}

impl Worker {
    pub fn spawn(spec: Spec, tx: Sender<Msg>) -> std::io::Result<Worker> {
        let worker_name = format!("gw{}", spec.id);
        let mut cmd = Command::new(spec.python);
        cmd.arg("-c")
            .arg(HARNESS)
            .current_dir(spec.cwd)
            .env("PYTHONUNBUFFERED", "1")
            .env("PYTEST_XDIST_WORKER", &worker_name)
            .env("PYTEST_XDIST_WORKER_COUNT", spec.count.to_string())
            .env("PYTEST_XDIST_TESTRUNUID", spec.run_uid)
            .env("PYOX_WORKER", &worker_name)
            .envs(spec.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn()?;

        let request = serde_json::json!({
            "args": spec.args,
            "color": spec.color,
            "coverage": spec.coverage,
            "worker": {
                "workerid": worker_name,
                "workercount": spec.count,
                "testrunuid": spec.run_uid,
            },
        });
        let mut stdin = child.stdin.take().expect("piped stdin");
        writeln!(stdin, "{request}")?;
        drop(stdin);

        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let child = Arc::new(Mutex::new(child));
        let id = spec.id;

        let err_thread = thread::spawn(move || collect_stderr(stderr, spec.live_output));
        let waiter = child.clone();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Ok(event) = serde_json::from_str::<Event>(&line)
                    && tx.send(Msg::Event(id, event)).is_err()
                {
                    break;
                }
            }
            let stderr = err_thread.join().unwrap_or_default();
            // Poll instead of blocking on wait() so kill() never waits on this lock.
            loop {
                if let Ok(Some(_)) | Err(_) = waiter.lock().unwrap().try_wait() {
                    break;
                }
                thread::sleep(Duration::from_millis(2));
            }
            let _ = tx.send(Msg::Exit { worker: id, stderr });
        });

        Ok(Worker { child })
    }

    pub fn kill(&self) {
        let _ = self.child.lock().unwrap().kill();
    }

    /// Asks the worker to save its coverage data and exit.
    pub fn terminate(&self) {
        #[cfg(unix)]
        {
            let pid = self.child.lock().unwrap().id();
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGTERM);
            }
        }
        #[cfg(not(unix))]
        self.kill();
    }

    /// Asks the worker to print every thread's stack to stderr (see harness.py).
    pub fn dump_stacks(&self) {
        #[cfg(unix)]
        {
            let pid = self.child.lock().unwrap().id();
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGUSR1);
            }
        }
    }
}

fn collect_stderr(mut stderr: impl Read, live: bool) -> String {
    let mut tail: VecDeque<u8> = VecDeque::new();
    let mut buf = [0u8; 8192];
    loop {
        match stderr.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if live {
                    let _ = std::io::stderr().write_all(&buf[..n]);
                }
                tail.extend(&buf[..n]);
                let excess = tail.len().saturating_sub(STDERR_TAIL);
                tail.drain(..excess);
            }
        }
    }
    String::from_utf8_lossy(tail.make_contiguous()).into_owned()
}
