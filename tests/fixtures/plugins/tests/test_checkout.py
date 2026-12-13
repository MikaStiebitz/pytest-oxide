from pytest_bdd import given, scenarios, then, when

from shop.cart import total

scenarios("checkout.feature")


@given("a cart with an apple and a pear", target_fixture="prices")
def full_cart():
    return [3, 4]


@given("an empty cart", target_fixture="prices")
def empty_cart():
    return []


@when("I check out", target_fixture="paid")
def check_out(prices):
    return total(prices)


@then("I pay 7")
def pay_seven(paid):
    assert paid == 7


@then("I pay 0")
def pay_nothing(paid):
    assert paid == 0
