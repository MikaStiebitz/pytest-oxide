| Command | Mean Wall Time [s] | Change | Factor |
|:---|---:|---:|:---|
| `pytest --cov` | 4.275 ± 0.030 |  |  |
| `pytest -n auto --cov (xdist)` | 3.671 ± 0.061 | -14.1% |  |
| `pyox --cov` | 1.445 ± 0.014 | -66.2% | (3.0x faster) |
