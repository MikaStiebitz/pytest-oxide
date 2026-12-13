#!/usr/bin/env bash
# Benchmarks pyox against pytest and pytest-xdist on the generated projects.
#
#   cargo build --release
#   python -m venv .venv && .venv/bin/pip install pytest pytest-xdist
#   bench/run.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
python="${PYTHON:-$root/.venv/bin/python}"
pyox="$root/target/release/pyox"
# Quoted for the command strings hyperfine hands to a shell.
py=$(printf %q "$python")
ve=$(printf %q "$pyox")
out="$root/bench/results"
# Outside the repo, so the git baseline below never touches it.
work="${BENCH_DIR:-${TMPDIR:-/tmp}/pyox-bench}"
mkdir -p "$out"

for size in medium:200 large:1000; do
    name="${size%%:*}"
    files="${size##*:}"
    project="$work/$name"
    "$python" "$root/bench/generate.py" "$project" --files "$files"
    cd "$project"

    hyperfine --warmup 1 --runs "${RUNS:-5}" --export-markdown "$out/$name-run.md" --export-json "$out/$name-run.json" \
        -n "pytest" --prepare true "$py -m pytest -q -p no:cacheprovider" \
        -n "pytest -n auto (xdist)" --prepare true "$py -m pytest -q -p no:cacheprovider -n auto" \
        -n "pyox (cold cache)" --prepare "rm -rf .pyox_cache" "$ve --python $py --format llm" \
        -n "pyox" --prepare true "$ve --python $py --format llm"

    hyperfine --warmup 1 --runs "${RUNS:-5}" --export-markdown "$out/$name-cov.md" --export-json "$out/$name-cov.json" \
        -n "pytest --cov" "$py -m pytest -q -p no:cacheprovider --cov=app --cov-report=" \
        -n "pytest -n auto --cov (xdist)" "$py -m pytest -q -p no:cacheprovider -n auto --cov=app --cov-report=" \
        -n "pyox --cov" "$ve --python $py --format llm --cov=app --cov-report="

    hyperfine --warmup 1 --runs "${RUNS:-5}" --export-markdown "$out/$name-collect.md" --export-json "$out/$name-collect.json" \
        -n "pytest --collect-only" "$py -m pytest -q -p no:cacheprovider --collect-only" \
        -n "pyox --collect-only" "$ve --collect-only"
done

# --affected: one source module changed in a git checkout of the large project.
cd "$work/large"
rm -rf .git
git init -q && git add -A && git -c user.name=bench -c user.email=bench@localhost commit -qm baseline
echo "# touched" >> src/app/mod3.py
hyperfine --warmup 1 --runs "${RUNS:-5}" --export-markdown "$out/large-affected.md" --export-json "$out/large-affected.json" \
    -n "pytest (everything)" "$py -m pytest -q -p no:cacheprovider" \
    -n "pyox (everything)" "$ve --python $py --format llm" \
    -n "pyox --affected" "$ve --python $py --format llm --affected"
"$pyox" --python "$python" --affected | head -1
