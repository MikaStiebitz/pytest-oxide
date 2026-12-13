---
title: Coverage
description: Measure coverage with pytest-cov's flags, combined across workers.
group: Guides
order: 3
---

pyox measures coverage itself, with coverage.py, and takes pytest-cov's flags. A setup
that already uses pytest-cov keeps working, whether the flags are on the command line or
in `addopts`.

```bash
pyox --cov=src --cov-branch --cov-report=term-missing --cov-report=xml --cov-fail-under=90
```

The interpreter that runs your tests needs `coverage`. pytest-cov itself is not needed.

## How it works

Each worker records its own data file in `.pyox_cache/coverage/`. When the run ends pyox
combines them into `.coverage` and writes the reports once, as if one process had run
every test. Settings in `.coveragerc`, `setup.cfg`, `tox.ini` or `[tool.coverage]` in
`pyproject.toml` apply as usual.

## Flags

| Flag | Meaning |
|---|---|
| `--cov[=SOURCE]` | measure SOURCE; repeatable; without a value, everything |
| `--cov-report TYPE[:DEST]` | `term`, `term-missing`, `html`, `xml`, `json`, `lcov`, `annotate`; repeatable; default `term` |
| `--cov-report term-missing:skip-covered` | leave fully covered files out of the table |
| `--cov-branch` | measure branches too |
| `--cov-fail-under MIN` | exit with `1` when the total is below MIN |
| `--cov-config PATH` | a coverage config file |
| `--cov-append` | add to existing data instead of starting over |
| `--no-cov` | turn coverage off, also when `addopts` turns it on |

`--cov-fail-under` compares at the precision of the report, like coverage.py: with
`precision = 0`, a total of 89.6% counts as 90%. When it is not given, `fail_under`
from the coverage config applies.

## For agents

The MCP tool `run_tests` takes `coverage: "src"`. It reports the total and the
missing lines of files that are not fully covered, which is usually what an agent needs to
add the right test.

## Limits

A test that crashes its worker (a segfault, `os._exit`) loses the coverage that worker
recorded since it started. A test stopped by `--timeout` keeps it: pyox lets the worker
save its data before stopping it.
