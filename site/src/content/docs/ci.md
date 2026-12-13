---
title: CI
description: Run pyox in GitHub Actions and other CI systems.
group: Guides
order: 5
---

pyox exits with pytest's codes and writes JUnit XML, so it drops into an existing job.

## GitHub Actions

```yaml
- uses: actions/setup-python@v5
  with:
    python-version: "3.13"
- run: pip install -e . pytest pytest-oxide coverage
- run: pyox --cov=src --cov-report=xml --junitxml=junit.xml --timeout 300 --reruns 2
```

Runners have few cores, so the speedup is smaller than on a workstation; with
`--durations` you can see where the time goes.

## Only the tests a pull request touches

On pull requests, run what the branch can affect first and stop early when it fails:

```yaml
- uses: actions/checkout@v4
  with:
    fetch-depth: 0
- run: pyox --affected origin/${{ github.base_ref }}
- run: pyox
```

Keep the full run. `--affected` cannot see dynamic imports, and a merge should always
run everything once.

## Caching durations

pyox schedules better when it knows how long each file took. Cache `.pyox_cache`
between runs:

```yaml
- uses: actions/cache@v4
  with:
    path: .pyox_cache
    key: pyox-${{ github.ref }}-${{ github.run_id }}
    restore-keys: pyox-${{ github.ref }}-
```

## Reports

| Output | Flag |
|---|---|
| JUnit XML | `--junitxml PATH` |
| Coverage XML / LCOV | `--cov-report xml:PATH`, `--cov-report lcov:PATH` |
| Machine-readable results | `--format json` (one object per test, then a summary) |
