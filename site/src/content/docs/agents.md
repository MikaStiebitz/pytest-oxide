---
title: Coding agents
description: The MCP server, llm output and timeouts for agent loops.
group: Guides
order: 1
---

A coding agent runs tests many times per task. Each run costs time, and every line of
output costs tokens. pyox is built to keep both small.

## MCP server

`pyox mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server on
stdio. Add it to Claude Code:

```bash
claude mcp add pyox -- pyox mcp
```

Other clients take the same command in their MCP configuration:

```json
{
  "mcpServers": {
    "pyox": { "command": "pyox", "args": ["mcp"] }
  }
}
```

The server offers two tools.

### `run_tests`

Runs tests and returns failures with short tracebacks plus the summary line.

| Argument | Type | Meaning |
|---|---|---|
| `paths` | string[] | files, directories or node ids; default: the whole suite |
| `keyword` | string | `-k` expression |
| `marker` | string | `-m` expression |
| `affected` | boolean | only tests the current changes can reach |
| `base` | string | git ref for `affected`, e.g. `main` |
| `last_failed` | boolean | only last run's failures |
| `maxfail` | integer | stop after this many failures |
| `timeout` | number | per-test timeout in seconds |
| `reruns` | integer | rerun failures; passes are reported as flaky |
| `coverage` | string | measure coverage of this package and report missing lines |
| `pytest_args` | string[] | extra pytest arguments |
| `project_dir` | string | project directory; default: the server's working directory |

Failing tests are a normal result. The tool reports an error only when pyox itself
could not run (exit code 3 or 4).

### `list_tests`

Lists test ids without running or importing anything. Takes `paths`, `keyword`,
`marker`, `affected`, `base` and `project_dir`.

## The `llm` format

`--format llm` prints each failure with a short traceback, its captured output, and the
summary line. Passing tests, progress and colors are left out; tracebacks are clipped to
their last 60 lines. It turns on by itself when pyox runs inside Claude Code (the
`CLAUDECODE` environment variable); elsewhere set `PYOX_FORMAT=llm`.

```text
FAILED tests/test_cart.py::test_wrong_total
tests/test_cart.py:22: in test_wrong_total
    assert total({"apple": 1}) == 4
E   AssertionError: assert 3 == 4
E    +  where 3 = total({'apple': 1})
[captured stdout call]
debug: computing total

1 failed, 3 passed in 0.25s
```

## Hanging tests

With `--timeout SECS`, a test that runs too long is stopped and reported as failed with
the stack it was stuck in, innermost frame last. The worker is replaced and the rest of
its files still run. See [timeouts and flaky tests](/docs/timeouts-and-flaky).

## Instructions for your agent

Put lines like these in `AGENTS.md` or `CLAUDE.md`:

```markdown
- Run tests with `pyox` (or the pyox MCP tools), not `pytest`.
- After a change, run `pyox --affected` first; run the full suite before finishing.
- Use `pyox --lf` to recheck failures.
```
