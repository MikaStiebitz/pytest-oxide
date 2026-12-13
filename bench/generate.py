"""Generates a deterministic, realistic-looking pytest project for benchmarks.

    python bench/generate.py bench/projects/medium --files 200
"""

import argparse
import random
import shutil
from pathlib import Path

MODULE = '''\
import json
import re

PATTERN = re.compile(r"[a-z]+_{n}")
TABLE = {{f"key{{i}}": i * {n} for i in range(400)}}


def transform(values):
    return sorted(v * {n} % 97 for v in values)


def roundtrip(data):
    return json.loads(json.dumps(data))


class Store:
    def __init__(self):
        self.items = {{}}

    def put(self, key, value):
        self.items[key] = value
        return len(self.items)
'''

CONFTEST = '''\
import time

import pytest


@pytest.fixture(scope="session")
def database():
    time.sleep(0.05)
    return {"users": list(range(100))}


@pytest.fixture
def payload():
    return {"id": 1, "tags": ["a", "b", "c"], "nested": {"x": [1, 2, 3]}}
'''


def test_file(rng, index, modules):
    imports = rng.sample(range(modules), 3)
    lines = ["import time", "", "import pytest", ""]
    lines += [f"from app import mod{m}" for m in imports]
    lines.append("")

    def body():
        roll = rng.random()
        m = rng.choice(imports)
        if roll < 0.04:
            # Tests that wait on I/O: network mocks, subprocesses, files.
            return [f"    time.sleep({rng.choice([0.005, 0.01, 0.02])})", f"    assert mod{m}.transform([1, 2])"]
        if roll < 0.5:
            return [f"    data = mod{m}.roundtrip(payload)", "    assert data == payload"]
        return [f"    assert mod{m}.transform(range({rng.randint(50, 400)}))"]

    for t in range(rng.randint(6, 14)):
        lines += ["", f"def test_case_{t}(payload):"] + body()

    lines += ["", f"@pytest.mark.parametrize(\"n\", {list(range(rng.randint(3, 8)))})", "def test_param(n, payload):"] + body()

    lines += ["", f"class TestGroup{index}:"]
    for t in range(rng.randint(3, 8)):
        lines += ["", f"    def test_method_{t}(self, payload, database):"] + ["    " + l for l in body()]
    lines.append("")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out", type=Path)
    parser.add_argument("--files", type=int, default=200)
    parser.add_argument("--modules", type=int, default=40)
    parser.add_argument("--seed", type=int, default=7)
    args = parser.parse_args()

    rng = random.Random(args.seed)
    if args.out.exists():
        shutil.rmtree(args.out)
    (args.out / "src/app").mkdir(parents=True)
    (args.out / "tests").mkdir()

    (args.out / "pyproject.toml").write_text(
        '[project]\nname = "app"\nversion = "0"\n\n'
        '[tool.pytest.ini_options]\ntestpaths = ["tests"]\npythonpath = ["src"]\n'
    )
    (args.out / "src/app/__init__.py").write_text("")
    for m in range(args.modules):
        (args.out / f"src/app/mod{m}.py").write_text(MODULE.format(n=m + 1))

    (args.out / "tests/conftest.py").write_text(CONFTEST)
    for i in range(args.files):
        group = args.out / "tests" / f"area{i % 10}"
        group.mkdir(exist_ok=True)
        (group / f"test_feature{i}.py").write_text(test_file(rng, i, args.modules))


if __name__ == "__main__":
    main()
