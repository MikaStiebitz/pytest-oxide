---
title: Quick start
description: Replace pytest with pyox in your daily commands.
group: Start
order: 3
---

Run `pyox` where you would run `pytest`. It reads the same configuration
(`pyproject.toml`, `pytest.ini`, `tox.ini`, `setup.cfg`, `pytest.toml`) and accepts the
same paths and node ids.

```bash
pyox                                     # the whole suite (testpaths)
pyox tests/api                           # a directory
pyox tests/test_db.py::TestUser::test_create
pyox -k "login and not slow"             # keyword expression
pyox -m integration                      # marker expression
pyox -x                                  # stop at the first failure
pyox --lf                                # only last run's failures
```

## Faster loops

```bash
pyox --affected            # only tests your uncommitted changes can reach
pyox --affected main       # ... everything changed since you branched off main
pyox -w                    # watch mode: rerun affected tests on every save
```

## Anything else goes to pytest

Arguments after `--` are passed to every pytest worker unchanged:

```bash
pyox -- -p no:randomly -W error::DeprecationWarning
```

## Output

In a terminal pyox shows a progress line, failures as they happen and a pytest-style
summary. Three other formats exist:

| Format | For |
|---|---|
| `--format llm` | coding agents: failures and the summary line, nothing else |
| `--format json` | tools: one JSON object per test, then a summary object |
| `--junitxml PATH` | CI systems that read JUnit XML (in addition to any format) |

## Exit codes

pyox exits with pytest's codes: `0` all passed, `1` tests failed, `2` interrupted
(for example by collection errors), `3` internal error, `4` usage error, `5` no tests ran.
