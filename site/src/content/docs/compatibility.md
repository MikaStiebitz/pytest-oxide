---
title: Compatibility
description: What works, what behaves differently, and the known limits.
group: Reference
order: 3
---

Because every test runs inside a real `pytest.main()`, almost everything pytest does
works unchanged. The differences come from running in several processes, and they are
the same as with pytest-xdist.

## Tested

| | Status |
|---|---|
| fixtures of every scope, `conftest.py`, hooks | ✅ run by pytest |
| `parametrize`, marks, `skip`, `xfail`, `-k`, `-m` | ✅ |
| pytest plugins | ✅ loaded by pytest in each worker |
| pytest-django | ✅ each worker gets its own test database |
| pytest-asyncio | ✅ |
| pytest-mock | ✅ |
| pytest-bdd | ✅ scenarios run; see the listing note below |
| pytest-cov flags | ✅ handled by pyox, combined across workers |
| xdist's `worker_id`, `testrun_uid`, `PYTEST_XDIST_WORKER` | ✅ set per worker |
| pytest exit codes | ✅ 0 to 5 |
| Python / pytest | 3.10+ / 7+; tested so far with 3.15 / 9.2 |
| macOS, Linux | ✅ |
| Windows | not tested yet; no stack dumps on timeout |

The plugin rows are covered by pyox's own test suite, on several workers at once.

## Different from a single pytest process

- **Session-scoped fixtures** run once per worker, as under xdist.
- **Test order** across files is not global. Inside one file it is pytest's order.
- **Shared state between tests** in different files is not shared anymore. `pyox
  verify` finds tests that relied on it.

## Limits

- `--collect-only` is static. Tests created while pytest imports a module, such as
  pytest-bdd scenarios, run normally but are not listed by name; pyox names the files
  that may contain them. Ids computed at runtime show as `test_x[…]`.
- Import errors show when the tests run, not during `--collect-only`.
- `--affected` cannot follow `importlib.import_module(name)` or plugins loaded by entry
  point.
- Coverage of a test that crashes its worker is lost.
