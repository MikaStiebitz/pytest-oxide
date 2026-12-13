import asyncio


def rate():
    return 1.0


def total(prices):
    return sum(prices) * rate()


async def fetch_price(name):
    await asyncio.sleep(0.01)
    return {"apple": 3, "pear": 4}[name]
