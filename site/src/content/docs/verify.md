---
title: Verify against pytest
description: Check that pyox and plain pytest agree on every test in your suite.
group: Start
order: 4
---

Switching test runners is a question of trust. `pyox verify` answers it for your own
suite: it runs everything once with plain pytest in a single process, once with pyox,
and compares the outcome of every test id.

```bash
pyox verify
```

```text
pyox verify · running the suite with plain pytest, then with pyox…
pytest     24.65s  one process
pyox        4.10s  18 workers · 6.0× faster

✓ same outcome for all 20,843 tests (20,843 passed)
```

It takes the same paths and options as a normal run, so you can verify a part of the
suite:

```bash
pyox verify tests/api -m "not slow"
```

## When they differ

Every test whose outcome differs is listed with both results, and `pyox verify` exits
with `1`. The usual causes are:

- **Order dependence.** A test passes only after another test ran in the same process
  and left state behind (a module global, an environment variable, a database row).
  Under pyox the two may land on different workers. The fix is in the test, and it also
  makes the suite safe for pytest-xdist.
- **Shared resources.** Workers run at the same time. Tests that write the same file or
  use the same port collide. Use `tmp_path`, or the `worker_id` fixture to give each
  worker its own resource.
- **Session fixtures with side effects.** A session-scoped fixture runs once per worker,
  as under xdist, not once per run.

## In CI

`--format json` prints one object with `tests`, `agree`, `differences`,
`pytest_seconds`, `pyox_seconds` and `workers`. Running verify on a schedule catches a
new order dependence before it confuses anyone.
