---
title: Configuration
description: What pyox reads from pytest's configuration, and where its own defaults go.
group: Reference
order: 2
---

## pytest's configuration

pyox finds the rootdir and config file the way pytest does, in `pytest.toml`,
`pytest.ini`, `pyproject.toml`, `tox.ini` or `setup.cfg`, and uses:

- `testpaths`, `python_files`, `python_classes`, `python_functions` and `norecursedirs`
  to find tests;
- `pythonpath` to resolve imports for `--affected`;
- `addopts`, from which pyox takes the coverage flags; pytest reads the rest in each
  worker.

`-n` and `--dist` in `addopts` are ignored: pyox does the parallelism. Every other
setting is read by pytest in each worker, as always.

## pyox's own defaults

Put flags you would type into `[tool.pyox]` in `pyproject.toml`:

```toml
[tool.pyox]
addopts = ["--timeout", "60", "--reruns", "1", "--cov=src"]
```

`addopts` can also be one string. pyox uses the closest `pyproject.toml` with a
`[tool.pyox]` table, from the current directory upward.

## Environment

| Variable | Effect |
|---|---|
| `PYOX_ADDOPTS` | extra flags, after `[tool.pyox]` and before the command line |
| `PYOX_FORMAT` | default output format: `pretty`, `llm` or `json` |
| `PYOX_PYTHON` | interpreter for the workers |
| `PYTEST_ADDOPTS` | read by pytest as usual; coverage flags in it are handled by pyox |

Flags on the command line win over all of them.

## What pyox stores

`.pyox_cache/` in the rootdir holds the measured duration of each file, the last
failures (for `--lf`) and per-worker coverage data. Add it to `.gitignore`; deleting it is
always safe.

## What workers see

Each worker sets `PYTEST_XDIST_WORKER` (`gw0`, `gw1`, …),
`PYTEST_XDIST_WORKER_COUNT` and `PYTEST_XDIST_TESTRUNUID`, and looks like an xdist worker
to plugins. Fixtures such as `worker_id` and `testrun_uid`, and plugins that give each
worker its own database, keep working.
