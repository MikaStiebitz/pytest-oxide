---
title: Affected tests
description: Run only the tests a change can reach.
group: Guides
order: 2
---

`pyox --affected` asks git what changed and runs only the test files that can see those
changes through their imports.

```bash
pyox --affected          # uncommitted changes, including new untracked files
pyox --affected main     # everything that differs from main
pyox --affected HEAD~3   # any git ref works
```

The header says what was selected:

```text
pyox v0.1.0 · 1,681 tests in 82 files · 18 workers · 1 file changed → 82 of 1,000 test files affected
```

## How files are connected

pyox builds a static import graph of the project:

- `import a.b` and `from a.b import c`, including relative imports and imports inside
  functions;
- every package's `__init__.py` for the modules below it;
- every `conftest.py` above a test file, since pytest loads them for it.

Modules are resolved against the rootdir, `src/`, the `pythonpath` setting and the
directories pytest adds to `sys.path`. A test file is affected when it is changed itself
or reaches a changed file through this graph.

## Non-Python files

A changed data file, such as `tests/data/user.json`, selects the Python files that
mention its file name. Changes to project configuration (`pyproject.toml`, `setup.cfg`,
`setup.py`, `tox.ini`, `pytest.ini`, requirements and lock files) run everything.

## Limits

Imports pyox cannot see statically, such as `importlib.import_module(name)` or plugins
loaded by entry point, are not part of the graph. Run the full suite before you merge;
`--affected` is for the inner loop.

## Watch mode

`pyox -w` runs the suite once, then watches the project and reruns the affected tests on
every save.
