| Command | Mean Wall Time [s] | Change | Factor |
|:---|---:|---:|:---|
| `pytest --cov` | 19.519 ± 0.173 |  |  |
| `pytest -n auto --cov (xdist)` | 13.176 ± 0.308 | -32.5% | (1.5x faster) |
| `pyox --cov` | 4.582 ± 0.036 | -76.5% | (4.3x faster) |
