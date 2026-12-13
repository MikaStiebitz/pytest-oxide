---
title: Introduction
description: What pytest-oxide is, and what it is not.
group: Start
order: 1
---

pytest-oxide is a test runner for Python projects that already use pytest. Its command,
`pyox`, takes the arguments you pass to `pytest` and runs the same tests, several times
faster on a multi-core machine.

It is **not** a new test framework and not a reimplementation of pytest. Every test runs
inside a real `pytest.main()`, in a pool of Python worker processes. pyox is the Rust
program around them: it finds your tests without importing anything, decides which
worker runs which file, collects the results and prints one report.

## What you get

- **Speed without changes.** Your fixtures, `conftest.py` files, hooks, markers and
  plugins behave as before, because pytest runs them.
- **Only the tests that matter.** `pyox --affected` runs the tests your change can reach,
  found through your imports.
- **A loop made for agents.** An [MCP server](/docs/agents), compact failure-only output,
  and timeouts that point at the line a test hung on.
- **The things CI needs.** [Coverage](/docs/coverage) with pytest-cov's flags,
  [reruns and flaky detection](/docs/timeouts-and-flaky), JUnit XML, JSON output and
  pytest's exit codes.
- **A way to check all of it.** [`pyox verify`](/docs/verify) runs your suite with plain
  pytest and with pyox and compares every outcome.

## When it helps less

pyox speeds up everything around your tests: startup, collection, distribution. It cannot
make a single slow test faster. A suite dominated by one long test, or by a session
fixture that takes most of the run, gains less. Run `pyox verify` to see the real
number for your suite.

Next: [install pyox](/docs/installation).
