# Target Run

A shooting stall in a forest clearing. Open it with **2** in the gallery menu.
Aim with the mouse and **click** to shoot. Monsters step out from the
sides, stop in the open for a moment and leave. Five waves add one idea each, with
a short rest between them, and at most three monsters are out at a time. Every four
hits in a row raise the combo, a miss resets it and a hit on a blue owl scares it
away and costs 30 points. The round takes about 90 seconds and ends with up to three
stars. For three, let at most two monsters go and hit with 75% of the shots. Press P to pause and R to start over. On a touch screen, drag
to aim with one thumb and tap the **Fire** button on the other side.

| Monster | Points | Hits |
| --- | --- | --- |
| Blob | 10 | 1 |
| Imp, fast | 20 | 1 |
| Moth, flies | 30 | 1 |
| Brute, from the fourth wave | 50 | 3 |
| Bullseye on a plank, once a wave | 25 | 1 |

[range.rhai](scripts/range.rhai) follows the view ray in `event.aim`. It meets
each rail in turn, first the wood and then the monsters behind it. Monsters come
from a fixed set of entities, and each walks, flinches and falls over with
[mesh frames](../../../../docs/architecture.md#mesh-frames). The waves are listed in
[level.py](source/level.py), so every round is the same and can be learned. The best score
is stored when a round ends.

```sh
target/debug/rgine --project samples/gallery test --scenario round
target/debug/rgine --project samples/gallery test --scenario blocked
target/debug/rgine --project samples/gallery test --scenario pause_retry
target/debug/rgine --project samples/gallery test --scenario save_restore
python3 samples/gallery/game/target-run/source/placeholders.py
python3 samples/gallery/game/target-run/source/level.py
```

`round` plays all five waves, beats all 36 monsters and earns three stars. `blocked` checks shots that meet wood,
a bullseye and an owl. The last two commands rebuild the meshes and the waves. The
[browser probe](../../../../tools/test-target-run.mjs) shoots with real mouse
clicks on WebGPU and WebGL2.
