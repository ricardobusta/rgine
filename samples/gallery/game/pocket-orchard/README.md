# Pocket Orchard

Tend a small island. Pick fruit, water the trees, chase the crow and fill the
orders of your guests. Twenty orders open the Harvest Fair. Open it with **6** in
the gallery menu.

| Input | Action |
| --- | --- |
| Tap or click a tree | Pick its fruit, or water it while it grows |
| Tap or click a wild plot or bare soil | Clear it, then choose a tree |
| Tap or click a guest or an order | Sell, once the basket holds the fruit |
| Tap or click the crow's tree | Chase it before it steals a fruit |
| Arrow keys or a stick, then Enter or Space | Move the ring and act there |
| 1 to 4 | Choose a tree in the planting panel |

New trees arrive with the orders: pears after 3, oranges after 8 and cherries
after 13. Coins clear the six wild plots and buy beehives, which make every tree
grow faster. **Replant** replaces a tree. A full visit takes about ten minutes.

Trees grow with the calendar, so they also grow while the game is closed. Each
holds at most three fruits, which caps what an absence can earn. A clock that
runs backwards adds nothing.

Progress is stored in the `orchard` record of the
[gallery checkpoint](../../README.md#saves). Version 3 keeps the plots, basket and
orders. Records of versions 1 and 2, from the earlier idle game, turn their
harvest into coins and their levels into cleared plots.

**Gift** opens a panel for the fake reward and review providers of the engine. It
exercises accepted, confirmed, cancelled, failed and unavailable outcomes and
shows the last provider diagnostic. It uses no external services or credentials.
Each accepted attempt pays at most once, also after early, stale or repeated
confirmations.

```sh
target/debug/rgine --project samples/gallery test --scenario growth
target/debug/rgine --project samples/gallery test --scenario fair
target/debug/rgine --project samples/gallery test --scenario offline
target/debug/rgine --project samples/gallery test --scenario provider
python3 samples/gallery/game/pocket-orchard/source/placeholders.py
python3 samples/gallery/game/pocket-orchard/source/level.py
```

The scenarios supply calendar time directly, so long absences run in a few
simulation steps. `growth` picks, waters, sells and plants, and `fair` plays all
twenty orders. The browser test migrates an old save, taps a tree, sells an order
and checks the progress after a reload.

[placeholders.py](source/placeholders.py) builds the meshes and icons.
[level.py](source/level.py) writes the scene, the prices and the orders. The scene
sets [`free_mouse`](../../../../docs/architecture.md#pointers-in-the-scene), so that a
click reaches the script. No physical phone has been measured.
