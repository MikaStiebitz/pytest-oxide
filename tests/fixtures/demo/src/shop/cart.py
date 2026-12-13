from .prices import price_of


def total(items):
    return sum(price_of(i) * n for i, n in items.items())
