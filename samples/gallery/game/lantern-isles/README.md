# Lantern Isles

A 3D platformer on floating islands. Open it with **3** in the gallery menu.
Move with WASD or the arrow keys and jump with Space. Light the three lanterns
to open the lighthouse, then walk to its door. Coins, a time and a best time
give a reason to play again. A lantern is also the place where the fox returns
after a fall. Jump on a beetle to flip it away.

| Part | How it works |
| --- | --- |
| Ground | [isles.rhai](scripts/isles.rhai) checks the flat tops listed in the scene's `data.ground`. The same numbers place the island meshes |
| Jump | A press counts shortly before landing and shortly after leaving an edge. A shadow marks the landing spot |
| Fox | Twenty [mesh frames](../../../../docs/architecture.md#mesh-frames) for standing, running, jumping, falling, landing and cheering |
| Map | A second camera looks down on the same scene. Its [view style](../../../../docs/architecture.md#view-styles) is pixel-perfect at 64 by 64, beside the realistic main view |

```sh
target/debug/rgine --project samples/gallery test --scenario finish
python3 samples/gallery/game/lantern-isles/source/placeholders.py
```

The replay plays the whole level: three lanterns, the moving platform, the
spring and the lighthouse. The second command rebuilds the stand-in meshes.

The scene loads the shapes in `assets/shapes`. `assets/models` holds another,
[textured set](../shared/source/README.md) with the same names and sizes. To use
it, change the paths in `game.toml` and name the atlas in the scene.
