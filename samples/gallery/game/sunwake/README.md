# Sunwake

A short first-person exploration game built entirely from original assets and scripts. Collect the amber Dawn prism and the blue Tide prism, then return the light to the central beacon.

## Play

From the engine root, run the following commands and open the local URL.

```sh
tools/build-web
tools/cargo build --release --locked -p rgine
target/release/rgine --project samples/gallery preview --port 8731
```

Choose **Sunwake** in the menu, then select **Begin crossing** or press Enter. Use WASD to walk and E to take a prism or light the beacon. Click the canvas for mouse look and press Escape to release it. Press R in the courtyard to start over. Press Escape again to return to the menu. On narrow screens, hold an arrow to move, drag the world to look around, and tap **Use**. The save is local to the browser origin. Keep the same port between sessions to continue a crossing.

A route without mouse look starts with a sidestep to the left. Walk forward until the Dawn prompt appears and take it. Strafe right to Tide, collect it, then return to the center line and walk forward to the brass ring. Use the beacon and return to the title after sunrise.

## Agent guide

Read `rgine://project/guide` or run `rgine --project samples/gallery guide`. Start the MCP preview with seed 42. Use `preview_input` with `{"actions":["1"]}` to open Sunwake and `{"actions":["start"]}` to enter the court. Plan a change to `/move_speed` on scene `court`, apply with the planned revision and a new operation ID, then call `preview_reload`. Check that the tick and position survive and measure forward movement on the next tick. Speed 3 moves 0.05 units and speed 6 moves 0.10 units at 60 Hz in open space. Restore 3 before the replays, which use fixed movement durations.

The shared prism bounds and interaction kind live in `prism.json`. The two pickups have stable IDs in `court.json`. The script in `court.rhai` handles target checks, one-time collection, inventory persistence and the beacon. HTML layouts bind to script state. The title reads saved progress and the sunrise scene releases the court's assets.

## Reproduce

The checked-in meshes and chimes are ready to use. Run `python3 samples/gallery/game/sunwake/source/generate.py` to regenerate the RGM1 streams and PCM WAV files using the standard library. Use an unused output path for each export.

```sh
target/release/rgine --project samples/gallery test --scenario crossing
target/release/rgine --project samples/gallery test --scenario resume
target/release/rgine --project samples/gallery profile --scenario crossing --warmup 505 --frames 1515 --render
target/release/rgine --project samples/gallery export --development --itch --output target/gallery.zip
python3 tools/test-itch-package.py target/gallery.zip
python3 -m zipfile -e target/gallery.zip target/gallery
node tools/test-sunwake.mjs target/gallery
```

The last command uses Chrome and the Playwright installation from the browser CI job. See the [build and performance report](report.md).
