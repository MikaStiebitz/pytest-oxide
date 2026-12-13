from shop.prices import price_of


def test_apple():
    assert price_of("apple") == 3


def test_pear():
    assert price_of("pear") == 4
