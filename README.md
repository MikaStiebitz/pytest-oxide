<div align="center">

# veloce

**A fast, pytest-compatible test runner written in Rust.**

Your tests, your fixtures, your plugins: run by real pytest, scheduled by Rust.

![license](https://img.shields.io/badge/license-MIT-blue)
![rust](https://img.shields.io/badge/rust-2024-orange)
![pytest](https://img.shields.io/badge/pytest-7%20%E2%80%93%209-green)
![status](https://img.shields.io/badge/status-alpha-yellow)

</div>

```console
$ veloce --affected
veloce v0.1.0 · 1,681 tests in 82 files · 18 workers · 1 file changed → 82 of 1,000 test files affected
1,681 passed in 1.09s · 18 workers · python 3.15.2 · pytest 9.2.0
```

| 20,843 tests, 1,000 files | pytest | pytest-xdist | **veloce** |
|---|---:|---:|---:|
| full run | 20.6 s | 14.0 s | **4.0 s** |
| collect only | 5.2 s | – | **0.04 s** |

<sub>Apple M5 Pro, generated suite, details and caveats in [Benchmarks](#benchmarks).</sub>

veloce finds your tests **statically**, spreads them over a pool of **real pytest
workers** and remembers how long every file takes, so the next run is balanced
better. With `--affected` it reads your imports and only runs the tests your
change can reach.

It was built for the way tests are run now: a coding agent edits a file, runs the
suite, reads the failure, edits again, a few dozen times per task. Every second
pytest spends starting up is paid again on every loop.

## Highlights

- **Drop-in.** Same paths, node ids, `-k`, `-m`, `-x`, `--lf`, same exit codes.
  Your tests run inside pytest itself, so fixtures, `conftest.py`, markers and
  plugins behave exactly as before.
- **Static collection.** A tree-sitter pass over your sources finds every test,
  including `@pytest.mark.parametrize` ids, without importing anything.
  `veloce --collect-only` answers in milliseconds.
- **Scheduling that learns.** Files are packed onto workers longest-first using
  the timings of earlier runs. Small suites get fewer workers instead of paying
  for 16 interpreter startups.
- **`--affected`.** Builds an import graph of your project and runs only the
  tests that can see your uncommitted changes (or everything since `main`).
- **Made for agents.** `--format llm` prints failures and a one-line summary,
  nothing else: no progress bars, no colors, tracebacks clipped to what matters.
  It switches on by itself inside Claude Code.
- **Crash-proof.** If a test segfaults or calls `os._exit`, that test is reported
  as failed and the rest of the worker's files keep running.
- **Plays well with CI.** `--junitxml`, `--format json`, `--durations`.

## Install

veloce needs Python with pytest in the environment you test, like pytest itself.

```bash
# from source, until the first release is on PyPI
git clone <this repo> && cd pyveloce
cargo install --path .
```

Wheels for `pip install pyveloce` / `uv tool install pyveloce` are built with
maturin (`pyproject.toml` is ready); publishing is on the roadmap.

veloce picks the interpreter in this order: `--python`, `$VELOCE_PYTHON`, the
active virtualenv, a `.venv` or `venv` next to your project, then `python3`.

## Usage

```bash
veloce                          # whole suite, like `pytest`
veloce tests/api -k login       # subset, like pytest
veloce tests/test_db.py::TestUser::test_create
veloce --lf                     # rerun last failures
veloce --affected               # tests touched by uncommitted changes
veloce --affected main          # tests touched since branching off main
veloce -w                       # watch mode: rerun affected tests on save
veloce --collect-only           # list tests without importing anything
veloce -n 4                     # fixed worker count (default: auto)
veloce --format llm             # compact output for coding agents
veloce -- -p no:randomly -W error   # anything else goes straight to pytest
```

### Output for agents

```console
$ veloce --format llm tests/test_cart.py::test_wrong_total tests/test_cart.py::TestCart
FAILED tests/test_cart.py::test_wrong_total
tests/test_cart.py:22: in test_wrong_total
    assert total({"apple": 1}) == 4
E   AssertionError: assert 3 == 4
E    +  where 3 = total({'apple': 1})
[captured stdout call]
debug: computing total

1 failed, 3 passed in 0.25s
```

Set `VELOCE_FORMAT=llm` in your agent's environment, or rely on the automatic
switch when `CLAUDECODE` is set. `--format json` emits one JSON object per test
plus a summary line, if your tooling would rather parse.

### Affected tests

```console
$ echo "# tweak" >> src/app/mod3.py
$ veloce --affected
veloce v0.1.0 · 1,681 tests in 82 files · 18 workers · 1 file changed → 82 of 1,000 test files affected
```

veloce follows `import` and `from … import` statements (relative ones too),
package `__init__.py` files and the `conftest.py` files above each test. A changed
non-Python file selects the modules that mention its name, so `fixtures/user.json`
reruns the tests that load it. Changing `pyproject.toml`, `setup.cfg`, lockfiles
and other project config runs everything.

## How it works

```
                 ┌──────────────────────── veloce (Rust) ────────────────────────┐
 pyproject.toml ─┤ config → walk → tree-sitter parse → -k / --lf / --affected    │
  your tests    ─┤        → schedule by cached durations (LPT) → N workers       │
                 └──────┬──────────────────┬──────────────────┬──────────────────┘
                        │ JSON lines       │                  │
                 ┌──────▼──────┐    ┌──────▼──────┐    ┌──────▼──────┐
                 │ python      │    │ python      │    │ python      │
                 │ pytest.main │    │ pytest.main │    │ pytest.main │
                 │ files A, D  │    │ files B, E  │    │ files C     │
                 └─────────────┘    └─────────────┘    └─────────────┘
```

1. **Collect statically.** veloce reads pytest's own config files
   (`pytest.toml`, `pytest.ini`, `pyproject.toml`, `tox.ini`, `setup.cfg`),
   honours `testpaths`, `python_files`, `python_classes`, `python_functions`,
   `norecursedirs` and `collect_ignore`, and parses every test file in parallel.
   Parametrize ids follow pytest's id rules, escaping included.
2. **Schedule.** Each file is a job weighted by its last measured cost (import
   plus test time). Jobs are packed onto workers longest-first. Each worker gets
   whole files, so module- and class-scoped fixtures run once, as they would
   under pytest.
3. **Run.** Each worker is one Python process running `pytest.main()` with a
   small plugin that streams results back as JSON lines. Only the worker's
   own files are collected; unlike pytest-xdist, no worker imports the whole
   suite.
4. **Report.** Results are merged into one pytest-style summary, timings and
   failures go to `.veloce_cache/` for the next run.

### Compatibility

| | |
|---|---|
| Fixtures, `conftest.py`, markers, plugins | ✅ run by pytest itself |
| `-k`, `-m`, `-x`, `--maxfail`, `-s`, `-v`, `--tb` | ✅ |
| `--lf`, `--junitxml`, `--durations` | ✅ (veloce's own implementation) |
| pytest exit codes | ✅ 0, 1, 2, 3, 4, 5 |
| xdist's `worker_id`, `testrun_uid`, `PYTEST_XDIST_WORKER` | ✅ set per worker |
| `-n` / `--dist` in `addopts` | ignored, veloce does the parallelism |
| session-scoped fixtures | run once **per worker**, same as with xdist |
| pytest-cov | not yet: coverage data isn't combined across workers |

`--collect-only` is static. It shows every id that can be known without running
code. Parametrize values computed at runtime show as `test_x[…]`; modules that
fail to import show up when the tests actually run.

## Development

```bash
python -m venv .venv && .venv/bin/pip install pytest pytest-xdist
cargo test                # unit tests + end-to-end tests against tests/fixtures/demo
cargo build --release
bench/run.sh              # needs hyperfine
```

## Benchmarks

All numbers come from `bench/run.sh`: [hyperfine](https://github.com/sharkdp/hyperfine)
with one warmup and five runs, on an Apple M5 Pro (18 cores), Python 3.15.2,
pytest 9.2.0 and pytest-xdist 3.9.0. Raw results are in [`bench/results`](bench/results).

The suites are generated by [`bench/generate.py`](bench/generate.py) to look like a
typical application: a package of 40 modules that do some work at import time,
test files importing three of them, function and class tests, parametrize, a
session fixture with 50 ms of setup, and about 4% of tests waiting on I/O
(`time.sleep` of 5–20 ms).

**Full run**

| Suite | pytest | pytest -n auto (xdist) | veloce, cold cache | veloce |
|---|---:|---:|---:|---:|
| medium: 4,178 tests, 200 files | 5.22 s ± 0.71 | 5.17 s ± 1.10 | 1.23 s ± 0.09 | **1.30 s ± 0.03** (4.0×) |
| large: 20,843 tests, 1,000 files | 20.55 s ± 0.18 | 14.03 s ± 2.48 | 4.10 s ± 0.02 | **3.99 s ± 0.03** (5.2×) |

**Collection** (`--collect-only`)

| Suite | pytest | veloce |
|---|---:|---:|
| medium | 1.565 s ± 0.493 | **0.012 s** (131×) |
| large | 5.160 s ± 0.065 | **0.040 s** (127×) |

**After a one-line change** to one of the 40 source modules, large suite

| | time | tests run |
|---|---:|---:|
| pytest | 20.80 s ± 0.41 | 20,843 |
| veloce | 4.22 s ± 0.21 | 20,843 |
| veloce `--affected` | **2.72 s ± 0.68** (7.7×) | 1,681 |

**Why it is faster**

- pytest runs everything in one process. veloce uses every core.
- pytest-xdist starts one worker per core, and *every* worker imports and
  collects the *whole* suite before running its share. On the medium suite
  that overhead eats the entire gain. veloce collects once, statically, and
  each worker only imports the files it runs.
- Static collection never imports your code, which is why `--collect-only`
  takes milliseconds.

**Caveats**

- These are generated suites, not your project. Suites dominated by a few slow
  tests or heavy session fixtures gain less from parallelism. Run
  `bench/run.sh`, or just time `veloce` against `pytest` on your own code.
- The machine was not idle: a native build was running alongside (load average
  16–33 on 18 cores). An earlier run under heavier load showed the same order
  but smaller margins (3.1× on the large suite).
- The collection comparison is not entirely like for like: pytest imports
  every module and would report import errors there, veloce reports them when
  the tests run.
- The warm cache barely matters here because the generated files are similar
  in cost. It is meant for suites whose files differ a lot in runtime, where
  balancing by measured time should pay off more.

## License

MIT
