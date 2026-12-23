# Two Views

One place drawn in both [view styles](../../../../docs/architecture.md#view-styles)
at the same time. Press **8** in the gallery menu. Move with WASD or the arrow
keys, switch with **Space** and return with **Escape**.

| Scene | Cameras, back to front |
| --- | --- |
| [`two-views`](scenes/garden.json) | A realistic main camera at full resolution, then a 64 × 64 pixel-perfect map in the corner |
| [`two-views-pixel`](scenes/board.json) | A realistic backdrop at full resolution, then pixel sprites on a 256 × 224 grid |

Both scenes share [views.rhai](scripts/views.rhai). It moves the main camera
with `camera` and the backdrop with `cameras.backdrop`. The map keeps the pose
from its scene file. The meshes come from Pocket Arcade and are in `game/shared/`.

```sh
target/debug/rgine --project samples/gallery test --scenario two_views
```
