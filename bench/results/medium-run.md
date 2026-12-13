| Command | Mean Wall Time [s] | Change | Factor |
|:---|---:|---:|:---|
| `pytest` | 4.087 ± 0.023 |  |  |
| `pytest -n auto (xdist)` | 3.262 ± 0.055 | -20.2% |  |
| `pyox (cold cache)` | 0.859 ± 0.010 | -79.0% | (4.8x faster) |
| `pyox` | 0.871 ± 0.018 | -78.7% | (4.7x faster) |
