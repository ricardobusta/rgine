# Rush Hour

A city crossing at noon. Open it with **4** in the gallery menu. The traffic
lights change, cars stop at the lines and a large group crosses in every
direction. Turn the view with A and D, zoom with W and S, and use **Fewer** and
**More** to walk 1,000, 2,000 or 4,000 people along the pavements.

It is the engine's sample for [crowds](../../../../docs/architecture.md#crowds).
The scene lists walking paths, eight kinds of people and their meshes. The
engine places every figure from its index and one clock, and draws figures that
share a mesh together. [city.rhai](scripts/city.rhai) only sets the number of
people and the clocks of the crossing groups, so its cost does not grow with the
crowd. Far figures use simpler meshes.

| Crowd | Figures | Moves |
| --- | --- | --- |
| `strollers` | Up to 4,000 | Always, around the blocks |
| `plaza` | 40 | Always, in the square |
| `crossers`, `diagonal` | 144 and 48 in groups | While the walk light is on |

```sh
target/debug/rgine --project samples/gallery test --scenario traffic
target/debug/rgine --project samples/gallery profile --scenario traffic --warmup 5 --frames 60 --render
python3 samples/gallery/game/rush-hour/source/placeholders.py
```

The replay checks the crowd sizes, the light cycle and the pause. The last
command rebuilds the stand-in meshes. Mobile devices have not been measured.

The scene loads the shapes in `assets/shapes`. `assets/models` holds another,
[textured set](../shared/source/README.md) with the same names and sizes. To use
it, change the paths in `game.toml` and name the atlas in the scene.
