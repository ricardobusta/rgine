# Target Run

A shooting stall in a forest clearing. Open it with **2** in the gallery menu.
Aim with the mouse and **click** to shoot. Monsters cross behind three rails
while painted wood slides past in front of them. Every four hits in a row raise
the combo, a miss resets it and a hit on a blue owl costs 30 points. A round
takes 60 seconds. Press P to pause and R to start over. On a touch screen, drag
to aim and tap **Fire**.

| Monster | Points | Hits |
| --- | --- | --- |
| Blob | 10 | 1 |
| Imp, fast | 20 | 1 |
| Moth, flies | 30 | 1 |
| Brute, after 15 seconds | 50 | 3 |

[range.rhai](scripts/range.rhai) follows the view ray in `event.aim`. It meets
each rail in turn, first the wood and then the monsters behind it. Monsters come
from a fixed set of entities, and each walks and disappears with
[mesh frames](../../../../docs/architecture.md#mesh-frames). The round uses its
own seeded numbers, so a replay always meets the same monsters. The best score
is stored when a round ends.

```sh
target/debug/rgine --project samples/gallery test --scenario round
target/debug/rgine --project samples/gallery test --scenario blocked
target/debug/rgine --project samples/gallery test --scenario pause_retry
target/debug/rgine --project samples/gallery test --scenario save_restore
python3 samples/gallery/game/target-run/source/placeholders.py
```

`round` plays a full round with 61 hits. `blocked` checks a shot that meets wood
and one that meets an owl. The last command rebuilds the stand-in meshes. The
[browser probe](../../../../tools/test-target-run.mjs) shoots with real mouse
clicks on WebGPU and WebGL2.

The scene loads the shapes in `assets/shapes`. `assets/models` holds another,
[textured set](../shared/source/README.md) with the same names and sizes. To use
it, change the paths in `game.toml` and name the atlas in the scene.
