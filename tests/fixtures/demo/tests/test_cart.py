import pytest
from shop.cart import total


def test_total(cart):
    assert total(cart) == 6


@pytest.mark.parametrize("items, expected", [({"apple": 1}, 3), ({"pear": 2}, 8), ({}, 0)])
def test_totals(items, expected):
    assert total(items) == expected


@pytest.mark.parametrize("n", [1, 2.5, "x", None, True, -1, b"\xff"])
@pytest.mark.parametrize("name", ["apple", "pear"])
def test_ids(name, n):
    pass


def test_wrong_total():
    print("debug: computing total")
    assert total({"apple": 1}) == 4


def test_setup_error(broken):
    pass


@pytest.mark.skip(reason="not today")
def test_skipped():
    pass


@pytest.mark.xfail(reason="known bug")
def test_xfail():
    assert False


@pytest.mark.slow
def test_slow_marked():
    pass


class TestCart:
    def test_empty(self):
        assert total({}) == 0

    @pytest.mark.parametrize("x", [pytest.param(1, id="one"), 2])
    def test_param(self, x):
        assert x


class TestBroken:
    def __init__(self):
        pass

    def test_never(self):
        pass
