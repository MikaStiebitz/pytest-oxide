---
title: How it works
description: Static collection, scheduling by duration, real pytest workers.
group: Reference
order: 4
---

pyox is a Rust program that does everything around your tests and leaves running them to
pytest.

## 1. Collect statically

pyox follows pytest's discovery rules (`testpaths`, `python_files`, `python_classes`,
`python_functions`, `norecursedirs`, `collect_ignore`) and parses every test file in
parallel with tree-sitter. Nothing is imported. It finds test functions, classes and
inherited methods, and expands `parametrize` with pytest's id rules, escaping included.

This is why `pyox --collect-only` lists 1,000 files in 39 ms, and why `-k`, `--lf` and
`--affected` can drop files before any Python starts.

## 2. Schedule by measured time

Each file is a job. Its weight is the time it took last run, import included, stored in
`.pyox_cache/`. Jobs are packed longest first onto the least loaded worker, so every
worker finishes at about the same time. Files stay whole: module and class fixtures run
once, as under pytest.

On the first run, without durations, the weight is estimated from the number of tests.

## 3. Run real pytest

Each worker is a Python process that calls `pytest.main()` with its own files and a
small plugin. The plugin streams each result back as a line of JSON. Workers import only
the files they were given.

A worker that crashes is replaced, and the files it had not run yet still run. A test
that exceeds `--timeout` has its stack dumped, then its worker is stopped and replaced.

## 4. Report

Results arrive as they happen and are merged into one pytest-style report, or `llm`,
`json` and JUnit XML output. Durations and failures are written to `.pyox_cache/` for the
next run.

## Affected tests

`--affected` builds an import graph from the same parse: absolute and relative imports,
imports inside functions, package `__init__.py` files and the `conftest.py` files above
each test. It walks the graph backwards from the files git reports as changed. See
[affected tests](/docs/affected).
