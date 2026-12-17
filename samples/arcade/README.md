# Pocket Arcade

One Rgine project, nine single-screen or single-course games. Each starts from the same menu and takes seconds to replay. The artwork, sounds and small 3D meshes are original to this sample.

From the engine checkout, build once and open the URL printed by preview.

```sh
tools/cargo build --locked -p rgine
tools/build-web
target/debug/rgine --project samples/arcade preview --port 8732
```

Click or tap a card, or press its number. Use arrow keys or WASD and Space. On touch screens use the stick and action button. Press **R** to restart and **Escape** to return. If the browser captures the mouse, Escape may release it first.

The menu counts unique stages cleared. The browser stores progress for the
current origin. Retrying a stage preserves your clears, and replaying a clear
counts once. The sample upgrades version 1 checkpoints to version 2 by removing
duplicates and preserving the order of first completion.

| Key | Scene and replay | Goal and controls |
| --- | --- | --- |
| 1 | Cloudstep · `jump` | Run right and jump across the gaps. |
| 2 | Cargo Cove · `push` | Push two crates onto the pads. Space undoes the last move. |
| 3 | Prism Rush · `aim` | Turn toward each crystal and fire with Space. Also supports mouse capture and drag aiming. |
| 4 | Twin Posts · `command` | Select a lane with up/down and dispatch with Space. Hold both posts before time runs out. |
| 5 | Pine Circuit · `drive` | Accelerate with W or Space. Steer with A/D and complete a clockwise lap. Grass slows the car. |
| 6 | Foxglove · `quest` | Approach the slime, strike twice, collect the key and reach the tower. |
| 7 | Sky Steps · `leap` | Jump forward, right, then forward to the flag. The shadow marks the landing spot. |
| 8 | Ridge Rush · `kart` | Hold W or Space and steer left, right and back to centre. Pass all three gates in eight seconds. |
| 9 | Grove Quest · `grove` | Move close and pulse twice with Space. Pick up the key and reach the gold arch. |

## Edit and replay

The menu uses [menu.rhai](menu.rhai). The first six games share [play.rhai](play.rhai). The last three share [three.rhai](three.rhai). Each scene has its own JSON, HUD instructions and deterministic route. For a quick reload check, edit `data.goal` in [leap.json](leap.json) while Sky Steps is running. The HUD changes without a restart. Mesh shape changes require running `python3 samples/arcade/mini3d.py`. The per-scene sprite sheets, crystals and sounds can be regenerated with `python3 samples/arcade/art.py`.

```sh
target/debug/rgine --project samples/arcade test --scenario leap
target/debug/rgine --project samples/arcade test --scenario kart
target/debug/rgine --project samples/arcade test --scenario grove
node tools/test-arcade.mjs http://127.0.0.1:8732
```

`tools/check` includes all nine headless routes and the game save migration
case. The Chrome test checks the pixel grid, rendered landmarks, wins, retries,
portrait sizing and simultaneous touch. It seeds a legacy checkpoint, verifies
its durable upgrade, clears all nine stages and reloads the completed menu on
both backends. Screenshots go to `.rgine/captures/`. Tests use a controlled
frame clock. Actual frame rate and physical phone usability need separate
measurements.

The menu has small English, Arabic and Japanese catalogs. Open the preview with `?locale=ar` or `?locale=ja`, or use the language buttons, to inspect right-to-left direction, CJK text, and English fallback for untranslated keys. The selection persists across scene changes and reloads through the versioned browser save slot. This verifies browser text behavior; shipped font assets and physical-device rendering are not covered yet.

## Inspect performance

Press **F3** in the live preview, or open it with `?stats=1`. The overlay reports frame timing, CPU update plus UI time, render submission, triangles and engine-managed asset bytes. Switching from the menu to Sky Steps should release the menu atlas. For a fixed replay with GPU timestamps where available, run `target/debug/rgine --project samples/arcade profile --scenario leap --warmup 3 --frames 70 --render`. See the [measurement notes](../../docs/verification.md#asset-cooking-and-memory-checks).

## Check scene loading

The menu fetches its own background and HUD at startup. Other scenes acquire their media when you open them. Cancel a slow transition with Escape or the Cancel button. Retry a failed fetch without restarting the game. A browser may reuse previously fetched data from its HTTP cache.

Run `target/debug/rgine --project samples/arcade test --scenario kart --target web` to check a cooked racing replay in the native simulator. The `bundleReads` result covers the entire route, including repeated reads. Run `node tools/test-stream.mjs EXTRACTED_ARCADE_DIRECTORY` to verify actual browser requests, cancellation and recovery.

## Package for a browser playtest

The web profile in [game.toml](game.toml) keeps the pixel grid at full resolution and converts the generated sound effects to 16 kHz 8-bit PCM. The live preview plays the original files. Inspect the cache summary with `target/debug/rgine --project samples/arcade cook --target web`. Choose an unused output filename for every export.

```sh
target/debug/rgine --project samples/arcade export --development --itch --output samples/arcade/.rgine/builds/playtest.zip
python3 tools/test-itch-package.py samples/arcade/.rgine/builds/playtest.zip
```

The [runtime contract](../../docs/architecture.md#pixel-grid-touch-controls-and-scripted-3d) covers the configurable 256 × 224 base grid, touch bindings, sprites and 3D poses. Platform collision, vehicle movement and encounter rules live in the sample scripts.
