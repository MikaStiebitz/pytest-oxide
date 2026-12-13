import os


def test_worker_id(worker_id):
    assert worker_id.startswith("gw")


def test_env():
    assert os.environ["PYTEST_XDIST_WORKER"].startswith("gw")
