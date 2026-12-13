# Combines the coverage data of all workers and writes the reports pytest-cov would.
import io
import json
import sys


def main():
    req = json.loads(sys.stdin.read())
    try:
        import coverage
        from coverage.exceptions import CoverageException
    except ImportError:
        return {"error": f"coverage is not installed for {sys.executable} (pip install coverage)"}

    cov = coverage.Coverage(source=req["source"] or None, branch=req["branch"] or None, config_file=req["config"])
    if req["append"]:
        cov.load()
    else:
        cov.erase()
    cov.combine([req["data_dir"]], keep=False)
    cov.save()

    out = {"text": "", "written": []}
    term = io.StringIO()
    try:
        total = None
        for spec in req["reports"]:
            kind, _, arg = spec.partition(":")
            if kind in ("term", "term-missing"):
                skip = arg == "skip-covered" or None
                total = cov.report(file=term, show_missing=kind == "term-missing", skip_covered=skip)
            elif kind == "html":
                total = cov.html_report(directory=arg or None)
                out["written"].append(f"HTML report written to {arg or cov.config.html_dir}")
            elif kind == "xml":
                total = cov.xml_report(outfile=arg or None)
                out["written"].append(f"XML report written to {arg or cov.config.xml_output}")
            elif kind == "json":
                total = cov.json_report(outfile=arg or None)
                out["written"].append(f"JSON report written to {arg or cov.config.json_output}")
            elif kind == "lcov":
                total = cov.lcov_report(outfile=arg or None)
                out["written"].append(f"LCOV report written to {arg or cov.config.lcov_output}")
            elif kind == "annotate":
                cov.annotate(directory=arg or None)
                out["written"].append(f"annotated sources written to {arg or 'next to the sources'}")
            elif kind:
                return {"error": f"unknown --cov-report type: {spec}"}
        if total is None:
            total = cov.report(file=io.StringIO())
    except CoverageException as e:
        return {"error": f"coverage: {e}"}

    fail_under = req["fail_under"]
    if fail_under is None:
        fail_under = cov.get_option("report:fail_under") or None
    out.update(
        text=term.getvalue(),
        total=total,
        precision=cov.get_option("report:precision") or 0,
        fail_under=fail_under,
    )
    return out


if __name__ == "__main__":
    # Coverage warnings go to stderr; keep stdout for our answer.
    result = main()
    sys.stdout.write(json.dumps(result) + "\n")
