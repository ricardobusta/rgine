# Sunwake

A first-person puzzle game built entirely from original assets and scripts. Turn mirrors to guide a beam of light, open the hall, free the three parts of an artifact and wake the sun.

## Play

From the engine root, run the following commands and open the local URL.

```sh
tools/build-web
tools/cargo build --release --locked -p rgine
target/release/rgine --project samples/gallery preview --port 8731
```

Choose **Sunwake** in the menu, then select **Begin crossing** or press Enter. Use WASD to walk and E or a click to turn a mirror, take a part or use the altar. Click the canvas for mouse look and press Escape to release it. Press R to start over. Press Escape again to return to the menu. On narrow screens, hold an arrow to move, drag the world to look around, and tap **Use**. The save is local to the browser origin. Keep the same port between sessions to continue a crossing.

| Place | Goal |
| --- | --- |
| Hall | Turn four mirrors to carry the light to the crystal beside the door. A fifth one leads nowhere |
| Court | Six mirrors share one beam. Bring it to the ring, the core and the lens, and take each part when its cage opens. The way to the lens is free only after you take the core |
| Altar | Join the three parts. The sun rises |

## How it works

[sanctuary.rhai](scripts/sanctuary.rhai) runs both places. The `data` of [hall.json](scenes/hall.json) and [court.json](scenes/court.json) puts the light source, mirrors and targets on a grid of two metres. The script follows the beam from cell to cell, turns it at mirrors and shows one mesh for each two metres. Walls, mirrors and parts are separate solid entities, so targeting and collision use the engine's own checks.

The `sunwake` record has version 2 with `hall`, `parts` and `complete`. The title upgrades version 1, which had two prisms and no hall. A started version 1 crossing continues in the court.

## Agent guide

Read `rgine://project/guide` or run `rgine --project samples/gallery guide`. Start the MCP preview with seed 42. Use `preview_input` with `{"actions":["1"]}` to open Sunwake and `{"actions":["start"]}` to enter the hall. Plan a change to `/move_speed` on scene `hall`, apply with the planned revision and a new operation ID, then call `preview_reload`. Check that the tick and position survive and measure forward movement on the next tick. Restore the value before the replays, which use fixed movement durations.

## Reproduce

The checked-in meshes and chimes are ready to use. Run `python3 samples/gallery/game/sunwake/source/generate.py` to regenerate the court, its sky and the PCM WAV files using the standard library. `source/placeholders.py` writes the stand-in meshes of the hall, the mirrors and the artifact. Use an unused output path for each export.

```sh
target/release/rgine --project samples/gallery test --scenario crossing
target/release/rgine --project samples/gallery test --scenario resume
target/release/rgine --project samples/gallery test --scenario first_save
target/release/rgine --project samples/gallery profile --scenario crossing --warmup 505 --frames 1515 --render
target/release/rgine --project samples/gallery export --development --itch --output target/gallery.zip
python3 tools/test-itch-package.py target/gallery.zip
python3 -m zipfile -e target/gallery.zip target/gallery
node tools/test-sunwake.mjs target/gallery
```

The last command uses Chrome and the Playwright installation from the browser CI job. The [build and performance report](report.md) describes the earlier version with two prisms.

The light puzzle and the artifact load the shapes in `assets/shapes`. `assets/models`
holds [another set](../shared/source/README.md) of the same pieces for comparison.
