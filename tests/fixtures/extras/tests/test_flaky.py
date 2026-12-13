from pathlib import Path

MARKER = Path(__file__).with_name(".flaky-ran")


def test_passes_second_time():
    # Fails on the first run in a fresh checkout, passes afterwards.
    first = not MARKER.exists()
    MARKER.touch()
    assert not first
