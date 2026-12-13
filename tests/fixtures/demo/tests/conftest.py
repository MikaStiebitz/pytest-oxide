import pytest


@pytest.fixture
def cart():
    return {"apple": 2}


@pytest.fixture
def broken():
    raise RuntimeError("fixture exploded")
