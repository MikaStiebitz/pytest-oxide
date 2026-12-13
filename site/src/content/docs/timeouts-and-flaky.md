---
title: Timeouts and flaky tests
description: Stop hanging tests with their stack, and tell flaky tests from real failures.
group: Guides
order: 4
---

## Timeouts

```bash
pyox --timeout 30
```

A test that runs longer than the timeout is stopped and reported as failed. Before it is
stopped, pyox asks Python for the stack of every thread, so the report points at the line
the test was stuck on:

```text
tests/test_hang.py::test_hangs timed out after 1s
FAILED tests/test_hang.py::test_hangs
Timeout: the test ran longer than 1s and was stopped.

Current thread 0x00000001f949a240 (most recent call last):
  File "tests/test_hang.py", line 10 in test_hangs
  File "tests/test_hang.py", line 6 in wait_forever

1 failed, 1 passed in 1.78s
```

pytest's and pluggy's own frames are left out and paths are relative to the project.
The worker is replaced and the remaining files of its share still run. The timeout
applies to each test, including its fixtures.

On Windows the test is stopped without a stack; the stack dump needs Unix signals.

## Reruns and flaky tests

```bash
pyox --reruns 2
```

Failing tests run again, in fresh workers, up to two more times. A test that passes on a
rerun counts as **flaky**: it is listed in its own section, and it doesn't fail the run.
A test that fails every time is a failure.

```text
rerunning 1 failed test (round 1 of 2)
FLAKY tests/test_flaky.py::test_passes_second_time (failed, then passed on rerun 1)
3 passed, 1 flaky in 0.45s
```

With `--format json` the summary has a `flaky` list of test ids, so CI can track flaky
tests over time instead of rerunning jobs by hand.

## As defaults

```toml
[tool.pyox]
addopts = ["--timeout", "60", "--reruns", "1"]
```
