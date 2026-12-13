import pytest
from shop.models import Item


@pytest.mark.django_db
def test_create_item():
    Item.objects.create(name="apple", price=3)
    assert Item.objects.count() == 1


@pytest.mark.django_db
def test_rolled_back():
    assert Item.objects.count() == 0


def test_settings(settings):
    settings.USE_TZ = False
    assert not settings.USE_TZ
