<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/banner-dark.svg">
  <img alt="pytest-oxide: your pytest suite, several times faster. Built for the agent loop." src=".github/assets/banner-light.svg" width="100%">
</picture>

[![CI](https://github.com/MikaStiebitz/pytest-oxide/actions/workflows/ci.yml/badge.svg)](https://github.com/MikaStiebitz/pytest-oxide/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-c72b76)](LICENSE)
![Python 3.10+](https://img.shields.io/badge/python-3.10%2B-3776ab?logo=python&logoColor=white)
![Written in Rust](https://img.shields.io/badge/written%20in-Rust-b7410e?logo=rust&logoColor=white)
![MCP server](https://img.shields.io/badge/MCP-server-1b1416)
[![PyPI](https://img.shields.io/pypi/v/pytest-oxide?color=c72b76)](https://pypi.org/project/pytest-oxide/)
![Status: alpha](https://img.shields.io/badge/status-alpha-f5c761)

**[Install](#install)** · **[Quick start](#quick-start)** · **[For agents](#for-coding-agents)** ·
**[Benchmarks](#benchmarks)** · **[Docs](https://pytest-oxide.vercel.app/docs)**

</div>

<br>

`pyox` is a drop-in runner for pytest, written in Rust. It doesn't reimplement pytest:
it runs *your* pytest, with your fixtures, conftest files and plugins, on every core.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/bench-dark.svg">
  <img alt="Benchmark on 20,843 tests: pytest 20.18s, pytest -n auto 12.58s, pyox 3.94s, pyox --affected 1.10s" src=".github/assets/bench-light.svg" width="100%">
</picture>

<sub>Generated suite. Numbers on a real suite will be lower; `pyox verify` measures yours.
Details and caveats under [Benchmarks](#benchmarks).</sub>

## Why pyox

Coding agents run tests dozens of times per task: edit, run, read the failure, edit
again. Every second of test startup is paid on every loop, and every line of noise in
the output is paid in tokens. pyox makes that loop short and quiet, without asking you
to change a single test.

<table>
<tr>
<td width="50%" valign="top">

**It is pytest**<br>
Each worker is a real `pytest.main()`. Fixtures, `conftest.py`, markers, hooks, plugins
and assertion rewriting are unchanged, because nothing was reimplemented.
`pyox verify` proves it on your suite.

</td>
<td width="50%" valign="top">

**Fast where pytest is slow**<br>
Tests are found by a static tree-sitter pass, without importing anything, then packed
onto workers by the time each file took last run. Unlike pytest-xdist, a worker only
imports the files it runs.

</td>
</tr>
<tr>
<td valign="top">

**Runs only what your change can break**<br>
`--affected` follows your imports from the files you changed to the tests that can see
them. One module changed in a 1,000-file suite: 1.1 s instead of 22 s.

</td>
<td valign="top">

**Made for agents**<br>
An MCP server (`pyox mcp`), a compact `llm` output that shows failures and nothing else,
and timeouts that show *where* a test hung.

</td>
</tr>
<tr>
<td valign="top">

**Ready for CI**<br>
Coverage with pytest-cov's flags, combined across workers. JUnit XML, JSON, pytest's exit
codes.

</td>
<td valign="top">

**Honest about flaky tests**<br>
`--reruns` retries failures in fresh workers and reports tests that pass on a rerun as
flaky, in a list of their own.

</td>
</tr>
</table>

## Install

```bash
uv tool install pytest-oxide     # or: pipx install pytest-oxide
```

Or as a dev dependency in your project (`uv add --dev pytest-oxide`,
`pip install pytest-oxide`), or with `cargo install pytest-oxide`. The package ships a
single native binary, `pyox`; it needs Python and pytest in the environment you test,
like pytest itself.

> [!NOTE]
> pytest-oxide is on PyPI; the crates.io release follows. Until then, `cargo install
> --git https://github.com/MikaStiebitz/pytest-oxide` builds it from source.

pyox picks the interpreter in this order: `--python`, `$PYOX_PYTHON`, the active
virtualenv, a `.venv` or `venv` next to your project, then `python3`.

## Quick start

Replace `pytest` with `pyox`. The arguments you use day to day work the same:

```bash
pyox                              # the whole suite
pyox tests/api -k "login and not slow" -x
pyox tests/test_db.py::TestUser::test_create
pyox --lf                         # last failures
pyox --affected                   # tests your uncommitted changes can reach
pyox --affected main              # ... since branching off main
pyox -w                           # watch: rerun affected tests on save
pyox --cov=src --cov-report=term-missing
pyox -- -p no:randomly -W error   # anything else goes straight to pytest
```

Before you switch, check that pyox and pytest agree on your suite:

```console
$ pyox verify
pyox verify · running the suite with plain pytest, then with pyox…
pytest     24.65s  one process
pyox         4.10s  18 workers · 6.0× faster

✓ same outcome for all 20,843 tests (20,843 passed)
```

It runs the suite once with plain pytest in one process and once with pyox, then compares
every test id and outcome. Any difference is listed; usually it is a test that depends on
the order tests run in.

## For coding agents

### MCP server

`pyox mcp` speaks the [Model Context Protocol](https://modelcontextprotocol.io) on
stdio. Agents get two tools: `run_tests` (paths, `-k`, `-m`, affected, last failed,
timeout, reruns, coverage) and `list_tests`. Results come back as failures plus one
summary line; a run that fails tests is a normal result, not a tool error.

```bash
claude mcp add pyox -- pyox mcp
```

For other clients (Cursor, Windsurf, Zed, VS Code), add the same command to their MCP
config:

```json
{ "mcpServers": { "pyox": { "command": "pyox", "args": ["mcp"] } } }
```

### Output that costs fewer tokens

`--format llm` prints failures with short tracebacks, clipped to the last 60 lines, and
the summary. No progress bar, no colors, no passing tests. It turns on by itself inside
Claude Code; elsewhere set `PYOX_FORMAT=llm`.

```console
$ pyox --format llm
FAILED tests/test_cart.py::test_wrong_total
tests/test_cart.py:22: in test_wrong_total
    assert total({"apple": 1}) == 4
E   AssertionError: assert 3 == 4
E    +  where 3 = total({'apple': 1})
[captured stdout call]
debug: computing total

1 failed, 3 passed in 0.25s
```

### Hanging tests

A test that hangs stalls an agent until someone notices. With `--timeout`, pyox stops
the test, reports it as failed with the stack it was stuck in, replaces the worker and
carries on with the rest:

```console
$ pyox --timeout 1 tests/test_hang.py
tests/test_hang.py::test_hangs timed out after 1s
FAILED tests/test_hang.py::test_hangs
Timeout: the test ran longer than 1s and was stopped.

Current thread 0x00000001f949a240 (most recent call last):
  File "tests/test_hang.py", line 10 in test_hangs
  File "tests/test_hang.py", line 6 in wait_forever

1 failed, 1 passed in 1.78s
```

### Suggested AGENTS.md / CLAUDE.md lines

```markdown
- Run tests with `pyox` (or the pyox MCP tools), not `pytest`.
- After a change, run `pyox --affected` first; run the full suite before finishing.
- Use `pyox --lf` to recheck failures.
```

## Coverage, reruns and config

**Coverage.** pyox takes pytest-cov's flags, from the command line or from `addopts` in
your pytest config, so an existing setup keeps working. Each worker records its own data
with coverage.py; pyox combines them and writes the reports once, as if one process had
run everything. It needs `coverage` installed, not pytest-cov.

```bash
pyox --cov=src --cov-branch --cov-report=term-missing --cov-report=xml --cov-fail-under=90
```

**Flaky tests.** `--reruns N` runs failing tests again, in fresh workers, up to N times. A
test that passes on a rerun is reported as **flaky**, listed separately, and doesn't fail
the run. In `--format json` the summary carries a `flaky` list, so CI can track them.

**Configuration.** pyox reads pytest's own configuration (`pytest.toml`, `pytest.ini`,
`pyproject.toml`, `tox.ini`, `setup.cfg`). Its own defaults go in `pyproject.toml`, as the
same flags you would type; `PYOX_ADDOPTS` does the same from the environment, and
command-line flags win.

```toml
[tool.pyox]
addopts = ["--timeout", "60", "--reruns", "1"]
```

**In CI.**

```yaml
- run: pip install pytest-oxide
- run: pyox --cov=src --cov-report=xml --junitxml=junit.xml --timeout 300 --reruns 2
```

<details>
<summary>Supported coverage reports and pytest config keys</summary>

<br>

Reports: `term`, `term-missing` (both with `:skip-covered`), `html`, `xml`, `json`, `lcov`
and `annotate`, each with an optional `:DEST`. Settings in `.coveragerc` or
`[tool.coverage]` apply as usual.

pytest config keys pyox reads itself: `testpaths`, `python_files`, `python_classes`,
`python_functions`, `norecursedirs`, `pythonpath`, `addopts`.

</details>

## How it works

```
                ┌──────────────────────── pyox (Rust) ─────────────────────────┐
 pyproject.toml ┤ config → walk → tree-sitter parse → -k / --lf / --affected   │
  your tests    ┤       → schedule by recorded durations (LPT) → N workers     │
                └──────┬──────────────────┬──────────────────┬─────────────────┘
                       │ JSON lines       │                  │
                ┌──────▼──────┐    ┌──────▼──────┐    ┌──────▼──────┐
                │ python      │    │ python      │    │ python      │
                │ pytest.main │    │ pytest.main │    │ pytest.main │
                │ files A, D  │    │ files B, E  │    │ files C     │
                └─────────────┘    └─────────────┘    └─────────────┘
```

1. **Collect statically.** pyox honours pytest's discovery rules and parses every test
   file in parallel. Parametrize ids follow pytest's id rules, escaping included.
2. **Schedule.** Each file is a job weighted by its last measured cost (import plus test
   time), packed onto workers longest-first. Files stay whole, so module- and class-scoped
   fixtures run once, as under pytest.
3. **Run.** Each worker runs `pytest.main()` on its own files with a small plugin that
   streams results back. A worker that crashes or times out is replaced and the rest of
   its files still run.
4. **Report.** Results are merged into one pytest-style report; timings and failures go
   to `.pyox_cache/` for the next run.

`--affected` builds a static import graph: absolute and relative imports, package
`__init__.py` files and the `conftest.py` files above each test. A changed data file
selects the modules that mention its name; changed project config runs everything.

## Compared to

| | pytest | pytest-xdist | pytest-testmon | **pyox** |
|---|:---:|:---:|:---:|:---:|
| Runs your tests with real pytest | ✅ | ✅ | ✅ | ✅ |
| Parallel | | ✅ | | ✅ |
| Collection without importing | | | | ✅ |
| Workers import only their own files | | | | ✅ |
| Scheduling by measured duration | | | | ✅ |
| Only tests affected by a change | | | ✅ (coverage based) | ✅ (import graph) |
| Coverage combined across workers | with pytest-cov | with pytest-cov | | ✅ |
| Per-test timeout with stack | plugin | plugin | | ✅ |
| Flaky detection | plugin | plugin | | ✅ |
| Agent output and MCP server | | | | ✅ |
| Verify against plain pytest | | | | ✅ |

There are several other Rust-based runners. Most reimplement parts of pytest or bring
their own test API, so fixtures, hooks or plugins you rely on may behave differently.
pyox deliberately leaves running tests to pytest and only speeds up everything around it.

## Compatibility

Fixtures, `conftest.py`, hooks, markers and plugins are run by pytest itself, so they
work as they do today. pytest-django, pytest-asyncio, pytest-mock and pytest-bdd are
tested; each worker gets its own Django test database.

<details>
<summary>Full compatibility table and known limitations</summary>

<br>

| | |
|---|---|
| Fixtures, `conftest.py`, hooks, markers, plugins | ✅ run by pytest itself |
| `-k`, `-m`, `-x`, `--maxfail`, `-s`, `-v`, `--tb`, `--lf`, `--durations`, `--junitxml` | ✅ |
| pytest-cov flags (`--cov`, `--cov-report`, `--cov-fail-under`, ...) | ✅ combined across workers |
| pytest exit codes | ✅ 0 to 5 |
| xdist's `worker_id`, `testrun_uid`, `PYTEST_XDIST_WORKER` | ✅ set per worker |
| `-n` / `--dist` in `addopts` | ignored, pyox does the parallelism |
| session-scoped fixtures | once **per worker**, as with xdist |
| pytest-django, pytest-asyncio, pytest-mock, pytest-bdd | ✅ tested; each worker gets its own Django test database |
| Python / pytest | 3.10+ / 7+ supported, so far tested with 3.15 / 9.2 |
| macOS, Linux, Windows | ✅ tested in CI; stack dumps on timeout are Unix only |

**Limitations.** `--collect-only` is static: tests created at import time, like pytest-bdd
scenarios, run normally but are only named, per file, in the listing. Ids computed at
runtime show as `test_x[…]`, and import errors show when the tests run. Dynamic imports
(`importlib.import_module`) are invisible to `--affected`. Coverage of a test that crashed
its worker is lost.

</details>

## Benchmarks

Measured with [hyperfine](https://github.com/sharkdp/hyperfine) (1 warmup, 5 runs) on an
Apple M5 Pro with 18 cores, Python 3.15.2, pytest 9.2.0, pytest-xdist 3.9.0, coverage 7.18.
`bench/run.sh` reproduces every number.

The suites are generated by `bench/generate.py`: a package of source modules plus test
files with fixtures, parametrize, classes and a `conftest.py`, about 21 tests per file.
**medium** has 200 files (4,178 tests), **large** has 1,000 files (20,843 tests).

| | medium | large |
|---|---:|---:|
| `pytest` | 4.09 s | 20.18 s |
| `pytest -n auto` | 3.26 s (1.3×) | 12.58 s (1.6×) |
| **`pyox`** | **0.87 s (4.7×)** | **3.94 s (5.1×)** |

<details>
<summary>Coverage, affected-only runs, listing tests, and caveats</summary>

<br>

**With coverage** (`--cov=app`, no report)

| | medium | large |
|---|---:|---:|
| `pytest --cov` | 4.28 s | 19.52 s |
| `pytest -n auto --cov` | 3.67 s (1.2×) | 13.18 s (1.5×) |
| `pyox --cov` | 1.45 s (3.0×) | 4.58 s (4.3×) |

**One source module changed** (large, git checkout)

| | |
|---|---:|
| `pytest`, everything | 22.05 s |
| `pyox`, everything | 4.52 s (4.9×) |
| `pyox --affected` | 1.10 s (20×) |

**Listing tests**

| | medium | large |
|---|---:|---:|
| `pytest --collect-only` | 1.11 s | 5.09 s |
| `pyox --collect-only` | 0.012 s (91×) | 0.039 s (130×) |

**Without the duration cache** (first run): `pyox` takes 0.86 s on medium and 4.08 s on
large, so the speedup doesn't depend on a warm cache.

Caveats, so you can judge the numbers:

- The machine was not idle (load average around 11 on 18 cores), which slows every
  command; the ratios are more reliable than the absolute times.
- Generated tests are cheap. On a real suite, where single tests or session fixtures take
  seconds, the speedup is smaller. Run `pyox verify` on yours for the real number.
- `--collect-only` is not like for like: pyox reads files statically, pytest imports them.

Real-project benchmarks are the next step.

</details>

## Development

```bash
python -m venv .venv && .venv/bin/pip install pytest pytest-xdist coverage \
    django pytest-django pytest-asyncio pytest-mock pytest-bdd
cargo test                # unit tests + end-to-end tests against tests/fixtures
cargo build --release
bench/run.sh              # needs hyperfine
```

## License

[MIT](LICENSE)
