---
title: Installation
description: Install pyox as a tool, as a dev dependency or from source.
group: Start
order: 2
---

pyox is a single native binary. It needs Python with pytest installed in the environment
it tests, like pytest itself.

> pytest-oxide is on PyPI; the crates.io release follows. Until then, build it from
> source with `cargo install --git https://github.com/MikaStiebitz/pytest-oxide`.

## As a tool

```bash
uv tool install pytest-oxide
```

```bash
pipx install pytest-oxide
```

The tool is installed once and works in every project. It finds each project's Python on
its own (see below).

## As a dev dependency

```bash
uv add --dev pytest-oxide
```

```bash
pip install pytest-oxide
```

This pins the version per project, which is what you want in CI.

## With Cargo

```bash
cargo install pytest-oxide
```

## Which Python pyox uses

pyox runs your tests with the first interpreter it finds:

1. `--python PATH`
2. the `PYOX_PYTHON` environment variable
3. the active virtualenv (`VIRTUAL_ENV`)
4. a `.venv` or `venv` directory in the project or one of its parents
5. `python3` on the `PATH`

That interpreter needs pytest. For `--cov` it also needs `coverage`; pytest-cov itself is
not required.

## Check the install

```bash
pyox --version
pyox --collect-only    # lists your tests without importing anything
pyox verify            # runs the suite with pytest and with pyox and compares
```
