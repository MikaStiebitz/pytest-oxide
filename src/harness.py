# Worker side of pyox: runs a real pytest session and streams results as JSON lines.
import faulthandler
import io
import json
import os
import signal
import sys
import time

# Behave like the `pytest` script, which does not put the cwd on sys.path.
if sys.path and sys.path[0] in ("", os.getcwd()):
    sys.path.pop(0)

# Results go to a private copy of stdout; everything else printed lands on stderr.
_out = os.fdopen(os.dup(1), "w", encoding="utf-8", buffering=1)
os.dup2(2, 1)

# On --timeout pyox asks for a stack dump before killing us. pytest captures fd 2 during
# tests, so dump to a copy of the real stderr.
if hasattr(signal, "SIGUSR1"):
    faulthandler.register(signal.SIGUSR1, file=os.fdopen(os.dup(2), "w"), all_threads=True)


def send(**msg):
    _out.write(json.dumps(msg, separators=(",", ":")) + "\n")


class Reporter:
    def __init__(self, request):
        self.color = request.get("color", False)
        self.worker = request.get("worker")
        self.config = None
        self.pending = {}

    def pytest_configure(self, config):
        self.config = config
        # Look like an xdist worker so `worker_id` and per-worker resources keep working.
        if self.worker and not hasattr(config, "workerinput"):
            config.workerinput = dict(self.worker, mainargv=list(sys.argv))
            config.workeroutput = {}

    def pytest_collection_finish(self, session):
        send(ev="collected", n=len(session.items))

    def pytest_deselected(self, items):
        send(ev="deselected", n=len(items))

    def pytest_collectreport(self, report):
        if report.failed:
            send(ev="collect_error", nodeid=report.nodeid, longrepr=self.render(report))

    def pytest_make_collect_report(self, collector):
        # Module import time counts toward a file's cost when scheduling.
        start = time.perf_counter()
        yield
        if type(collector).__name__ == "Module":
            send(ev="module", nodeid=collector.nodeid, dur=time.perf_counter() - start)

    def pytest_runtest_logstart(self, nodeid, location):
        send(ev="start", nodeid=nodeid)
        self.pending[nodeid] = {"dur": 0.0, "outcomes": []}

    def pytest_runtest_logreport(self, report):
        entry = self.pending.setdefault(report.nodeid, {"dur": 0.0, "outcomes": []})
        entry["dur"] += report.duration
        status = self.config.hook.pytest_report_teststatus(report=report, config=self.config)
        category = status[0] if status else ""
        if not category:
            return
        outcome = {"when": report.when, "cat": category}
        if report.failed:
            outcome["longrepr"] = self.render(report)
            crash = getattr(report.longrepr, "reprcrash", None)
            if crash is not None:
                outcome["msg"] = str(crash.message).split("\n", 1)[0]
            sections = [[title, body] for title, body in report.sections if body]
            if sections:
                outcome["sections"] = sections
        if category in ("skipped", "xfailed", "xpassed"):
            outcome["reason"] = skip_reason(report)
        entry["outcomes"].append(outcome)

    def pytest_runtest_logfinish(self, nodeid, location):
        entry = self.pending.pop(nodeid, None)
        if entry is not None:
            send(ev="test", nodeid=nodeid, **entry)

    def pytest_warning_recorded(self, warning_message, when, nodeid, location):
        text = f"{warning_message.category.__name__}: {warning_message.message}"
        send(ev="warning", nodeid=nodeid, text=text)

    def render(self, report):
        # Not report.longreprtext: it strips the leading indentation.
        try:
            from _pytest._io import TerminalWriter

            buf = io.StringIO()
            writer = TerminalWriter(file=buf)
            writer.hasmarkup = self.color
            report.toterminal(writer)
            return buf.getvalue().rstrip()
        except Exception:
            return report.longreprtext


def skip_reason(report):
    if getattr(report, "wasxfail", ""):
        return report.wasxfail
    longrepr = report.longrepr
    if isinstance(longrepr, tuple) and len(longrepr) == 3:
        reason = str(longrepr[2])
        return reason[len("Skipped: "):] if reason.startswith("Skipped: ") else reason
    return ""


def main():
    request = json.loads(sys.stdin.readline())
    sys.stdin.close()
    sys.stdin = open(os.devnull)
    try:
        import pytest
    except ImportError:
        send(ev="fatal", text=f"pytest is not installed for {sys.executable}")
        return 3

    # Runs before other plugins so they already see the worker info.
    Reporter.pytest_configure = pytest.hookimpl(tryfirst=True)(Reporter.pytest_configure)
    Reporter.pytest_make_collect_report = pytest.hookimpl(hookwrapper=True)(Reporter.pytest_make_collect_report)

    cov = start_coverage(request.get("coverage"))
    if cov is False:
        return 3
    send(ev="hello", python=sys.version.split()[0], pytest=pytest.__version__)
    try:
        code = pytest.main(request["args"], plugins=[Reporter(request)])
    finally:
        if cov:
            cov.stop()
            cov.save()
    send(ev="done", exit=int(code))
    return 0


def start_coverage(spec):
    if not spec:
        return None
    try:
        import coverage
    except ImportError:
        send(ev="fatal", text=f"--cov needs coverage installed for {sys.executable} (pip install coverage)")
        return False
    cov = coverage.Coverage(
        data_file=spec["data_file"],
        data_suffix=True,
        source=spec["source"] or None,
        branch=spec["branch"] or None,
        config_file=spec["config"],
    )
    cov.start()

    # pyox stops timed-out workers with SIGTERM: keep what was measured so far.
    def save_and_exit(signum, frame):
        cov.stop()
        cov.save()
        os._exit(1)

    signal.signal(signal.SIGTERM, save_and_exit)
    return cov


if __name__ == "__main__":
    sys.exit(main())
