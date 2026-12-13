#!/usr/bin/env bash
# Benchmarks veloce against pytest and pytest-xdist on the generated projects.
#
#   cargo build --release
#   python -m venv .venv && .venv/bin/pip install pytest pytest-xdist
#   bench/run.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
python="${PYTHON:-$root/.venv/bin/python}"
veloce="$root/target/release/veloce"
# Quoted for the command strings hyperfine hands to a shell.
py=$(printf %q "$python")
ve=$(printf %q "$veloce")
out="$root/bench/results"
# Outside the repo, so the git baseline below never touches it.
work="${BENCH_DIR:-${TMPDIR:-/tmp}/veloce-bench}"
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
        -n "veloce (cold cache)" --prepare "rm -rf .veloce_cache" "$ve --python $py --format llm" \
        -n "veloce" --prepare true "$ve --python $py --format llm"

    hyperfine --warmup 1 --runs "${RUNS:-5}" --export-markdown "$out/$name-collect.md" --export-json "$out/$name-collect.json" \
        -n "pytest --collect-only" "$py -m pytest -q -p no:cacheprovider --collect-only" \
        -n "veloce --collect-only" "$ve --collect-only"
done

# --affected: one source module changed in a git checkout of the large project.
cd "$work/large"
rm -rf .git
git init -q && git add -A && git -c user.name=bench -c user.email=bench@localhost commit -qm baseline
echo "# touched" >> src/app/mod3.py
hyperfine --warmup 1 --runs "${RUNS:-5}" --export-markdown "$out/large-affected.md" --export-json "$out/large-affected.json" \
    -n "pytest (everything)" "$py -m pytest -q -p no:cacheprovider" \
    -n "veloce (everything)" "$ve --python $py --format llm" \
    -n "veloce --affected" "$ve --python $py --format llm --affected"
"$veloce" --python "$python" --affected | head -1
