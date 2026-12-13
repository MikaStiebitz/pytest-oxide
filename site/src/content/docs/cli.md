---
title: CLI reference
description: Every pyox command and flag.
group: Reference
order: 1
---

```text
pyox [OPTIONS] [PATHS]... [-- <PYTEST_ARGS>...]
pyox verify [OPTIONS] [PATHS]...
pyox mcp
```

`PATHS` are files, directories or node ids (`path::Class::test`). Without them pyox
runs `testpaths`, or the current directory. Arguments after `--` go to every pytest
worker unchanged.

## Selecting tests

| Flag | Meaning |
|---|---|
| `-k EXPR` | keyword expression, as in pytest |
| `-m MARKEXPR` | mark expression, as in pytest |
| `--lf`, `--last-failed` | only the tests that failed last run |
| `--affected [REF]` | only tests affected by changes since REF; default `HEAD` (uncommitted changes) |
| `--ignore PATH` | ignore a path during collection; repeatable |
| `--collect-only`, `--co` | list tests without running them |

## Running

| Flag | Meaning |
|---|---|
| `-n N`, `--workers N` | number of workers, or `auto` (default) for one per CPU |
| `-x`, `--exitfirst` | stop after the first failure |
| `--maxfail N` | stop after N failures |
| `--timeout SECS` | stop a test after SECS and report it with its stack |
| `--reruns N` | rerun failing tests up to N times; passes count as flaky |
| `-w`, `--watch` | rerun affected tests whenever a file changes |
| `-s` | don't capture output |
| `--python PATH` | interpreter for the workers (env `PYOX_PYTHON`) |
| `--rootdir DIR` | override the rootdir pytest would pick |

## Output

| Flag | Meaning |
|---|---|
| `--format FORMAT` | `pretty` (default), `llm` or `json` (env `PYOX_FORMAT`) |
| `-v` | print every test as it finishes; repeat for more |
| `--tb STYLE` | traceback style: `auto`, `long`, `short`, `line`, `native`, `no` |
| `--durations N` | show the N slowest tests |
| `--junitxml PATH` | also write a JUnit XML report |
| `--color WHEN` | `auto`, `always` or `never` |

## Coverage

`--cov`, `--cov-report`, `--cov-branch`, `--cov-fail-under`, `--cov-config`,
`--cov-append`, `--no-cov`. See [coverage](/docs/coverage).

## Subcommands

| Command | Meaning |
|---|---|
| `pyox verify` | run with plain pytest and with pyox, compare every outcome ([verify](/docs/verify)) |
| `pyox mcp` | serve pyox to coding agents over MCP on stdio ([agents](/docs/agents)) |

## Exit codes

| Code | Meaning |
|---|---|
| 0 | all tests passed |
| 1 | tests failed, or coverage was below `--cov-fail-under` |
| 2 | interrupted, for example by collection errors |
| 3 | internal error |
| 4 | usage error |
| 5 | no tests were collected |
