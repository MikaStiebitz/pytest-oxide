import pytest
import pytest_asyncio
from shop.cart import fetch_price


@pytest_asyncio.fixture
async def basket():
    return ["apple", "pear"]


@pytest.mark.asyncio
async def test_fetch(basket):
    prices = [await fetch_price(name) for name in basket]
    assert prices == [3, 4]
