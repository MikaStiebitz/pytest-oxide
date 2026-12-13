| Command | Mean Wall Time [s] | Change | Factor |
|:---|---:|---:|:---|
| `pytest` | 5.221 ± 0.706 |  |  |
| `pytest -n auto (xdist)` | 5.169 ± 1.099 | -1.0% |  |
| `veloce (cold cache)` | 1.228 ± 0.092 | -76.5% | (4.3x faster) |
| `veloce` | 1.300 ± 0.031 | -75.1% | (4.0x faster) |
