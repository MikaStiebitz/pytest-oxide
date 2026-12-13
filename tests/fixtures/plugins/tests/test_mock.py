from shop import cart


def test_discount(mocker):
    mocker.patch("shop.cart.rate", return_value=0.5)
    assert cart.total([4, 6]) == 5


def test_spy(mocker):
    spy = mocker.spy(cart, "rate")
    cart.total([1])
    spy.assert_called_once()
