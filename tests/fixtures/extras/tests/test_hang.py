import time


def wait_forever():
    while True:
        time.sleep(0.05)


def test_hangs():
    wait_forever()


def test_after_hang():
    assert True
