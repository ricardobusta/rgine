# Pocket Arcade

Nine single-screen or single-course games in the **Retro** row of the gallery menu. Each takes seconds to replay. The artwork, sounds and small 3D meshes are original to this sample.

From the engine checkout, build once and open the URL printed by preview.

```sh
tools/cargo build --locked -p rgine
tools/build-web
target/debug/rgine --project samples/gallery preview --port 8731
```

Click or tap a cover, or choose it with the arrow keys and press Enter. Use arrow keys or WASD and Space. On touch screens use the stick and action button. In Prism Rush the stick starts where a finger lands on the left half, and a drag on the right half aims. Press **R** to restart and **Escape** to return to the menu. If the browser captures the mouse, Escape may release it first.

The menu counts unique stages cleared. The browser stores progress for the
current origin. Retrying a stage preserves your clears, and replaying a clear
counts once. The record is `arcade` in the [gallery save](../../README.md#saves). The sample upgrades version 1 checkpoints to version 2 by removing
duplicates and preserving the order of first completion.

| Cover | Scene and replay | Goal and controls |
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

The [gallery menu](../menu/scripts/menu.rhai) opens the games and counts the clears. The first six games share [play.rhai](scripts/play.rhai). The last three share [three.rhai](scripts/three.rhai). Each scene has its own JSON, HUD instructions and deterministic route. For a quick reload check, edit `data.goal` in [leap.json](scenes/leap.json) while Sky Steps is running. The HUD changes without a restart. Mesh shape changes require running `python3 samples/gallery/game/pocket-arcade/source/mini3d.py`. The per-scene sprite sheets, crystals and sounds can be regenerated with `python3 samples/gallery/game/pocket-arcade/source/art.py`.

```sh
target/debug/rgine --project samples/gallery test --scenario leap
target/debug/rgine --project samples/gallery test --scenario kart
target/debug/rgine --project samples/gallery test --scenario grove
node tools/test-arcade.mjs http://127.0.0.1:8731
```

`tools/check` includes all nine headless routes and the game save migration
case. `arcade_migration` replays the save upgrade. The Chrome test checks the pixel grid, rendered landmarks, wins, retries,
portrait sizing and simultaneous touch. It seeds a legacy checkpoint, verifies
its durable upgrade, clears all nine stages and reloads the completed menu on
both backends. Screenshots go to `samples/gallery/.rgine/captures/`. Tests use a controlled
frame clock. Actual frame rate and physical phone usability need separate
measurements.

The menu has small English, Arabic and Japanese catalogs. Open the preview with `?locale=ar` or `?locale=ja`, or choose a language in **Settings**, to inspect right-to-left direction, CJK text, and English fallback for untranslated keys. The selection persists across scene changes and reloads through the versioned browser save slot. This verifies browser text behavior; shipped font assets and physical-device rendering are not covered yet.

## Inspect performance

Press **F3** in the live preview, or open it with `?stats=1`. The overlay reports frame timing, CPU update plus UI time, render submission, triangles and engine-managed asset bytes. For a fixed replay with GPU timestamps where available, run `target/debug/rgine --project samples/gallery profile --scenario leap --warmup 3 --frames 70 --render`. See the [measurement notes](../../../../docs/verification.md#asset-cooking-and-memory-checks).

## Check scene loading

The menu fetches its covers and HUD at startup. Other scenes acquire their media when you open them. Cancel a slow transition with Escape or the Cancel button. Retry a failed fetch without restarting the game. A browser may reuse previously fetched data from its HTTP cache.

Run `target/debug/rgine --project samples/gallery test --scenario kart --target web` to check a cooked racing replay in the native simulator. The `bundleReads` result covers the entire route, including repeated reads. Run `node tools/test-stream.mjs EXTRACTED_GALLERY_DIRECTORY` to verify actual browser requests, cancellation and recovery.

## Package for a browser playtest

The arcade ships in the gallery's package. Choose an unused output filename for every export.

```sh
target/debug/rgine --project samples/gallery export --development --itch --output samples/gallery/.rgine/builds/playtest.zip
python3 tools/test-itch-package.py samples/gallery/.rgine/builds/playtest.zip
```

The [runtime contract](../../../../docs/architecture.md#pixel-grid-touch-controls-and-scripted-3d) covers the 256 × 224 base grid, set by `view_style` in each scene, touch bindings, sprites and 3D poses. Platform collision, vehicle movement and encounter rules live in the sample scripts.
