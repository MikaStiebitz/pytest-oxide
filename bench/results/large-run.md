| Command | Mean Wall Time [s] | Change | Factor |
|:---|---:|---:|:---|
| `pytest` | 20.550 ± 0.181 |  |  |
| `pytest -n auto (xdist)` | 14.029 ± 2.478 | -31.7% | (1.5x faster) |
| `veloce (cold cache)` | 4.099 ± 0.018 | -80.1% | (5.0x faster) |
| `veloce` | 3.986 ± 0.027 | -80.6% | (5.2x faster) |
