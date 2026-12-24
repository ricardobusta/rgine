# Ember Depths

A fast first-person shooter. Open it with **7** in the gallery menu. Find the
blue, gold and red keys. Each opens the door of its colour, and the lift waits
behind the red one. The best time is saved.

| Input | Action |
| --- | --- |
| WASD or arrow keys | Run |
| Mouse | Aim. Click the scene once so that it captures the mouse |
| Left button, held | Fire |
| 1, 2, 3 | Bolt gun, scatter gun, plasma gun |
| P | Pause and free the mouse |
| R | Start over |

On a touch screen, put a finger anywhere on the left half to move with a stick that starts there, and drag on the right half to look around.
Hold **Fire** to shoot and tap **1**, **2** or **3** to change guns.

The bolt gun is quick and exact. The scatter gun fires eight pellets and is best
at close range. A plasma ball bursts and also hurts whoever stands too near,
the player included. Armour takes two thirds of the damage while it lasts.
Gunners throw fire and circle, hounds run in to bite, and brutes throw three
balls at once.

| Part | How it works |
| --- | --- |
| Level | [level.py](source/level.py) turns one text map into the mesh, the solid walls, the items, the enemies and the wall cells that the script reads |
| Light | The lamps are baked into the vertex colours, with shadows from the map. The scene draws no shadow maps |
| Shots | [depths.rhai](scripts/depths.rhai) walks a ray through the wall cells and then checks each enemy as a box |
| Enemies | They wake when they see the player, hear a close shot or are hit. A search from the player's cell runs a few cells per tick, and enemies out of sight follow it around corners |
| Bodies | Fifteen [mesh frames](../../../../docs/architecture.md#mesh-frames) for walking, attacking, being hit and falling |

```sh
target/debug/rgine --project samples/gallery test --scenario escape
python3 samples/gallery/game/ember-depths/source/level.py
python3 samples/gallery/game/ember-depths/source/placeholders.py
```

The `escape` replay plays the whole level with all three guns, and `fallen`
loses a fight and starts over. The other commands rebuild the level and the
meshes.
