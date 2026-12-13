| Command | Mean Wall Time [s] | Change | Factor |
|:---|---:|---:|:---|
| `pytest` | 20.182 ± 0.138 |  |  |
| `pytest -n auto (xdist)` | 12.580 ± 0.240 | -37.7% | (1.6x faster) |
| `pyox (cold cache)` | 4.077 ± 0.026 | -79.8% | (5.0x faster) |
| `pyox` | 3.936 ± 0.032 | -80.5% | (5.1x faster) |
