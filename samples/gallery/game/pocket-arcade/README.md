# Pocket Arcade

Nine small, complete games in the **Retro** row of the gallery menu, one per genre. Eight have three, five or ten levels, and Foxglove is one large land. The artwork, sounds and small 3D meshes are original to this sample.

From the engine checkout, build once and open the URL printed by preview.

```sh
tools/cargo build --locked -p rgine
tools/build-web
target/debug/rgine --project samples/gallery preview --port 8731
```

Click or tap a cover, or choose it with the arrow keys and press Enter. Use arrow keys or WASD and Space. On touch screens use the stick and the button. Hold it for a higher jump or to keep firing. In Prism Rush the stick starts where a finger lands on the left half, and a drag on the right half aims. Press **R** to restart and **Escape** to return to the menu. If the browser captures the mouse, Escape may release it first.

Clearing a level opens the next one. The arrows beside the level number go back
to the ones you have opened, and each level keeps its best time or lowest number
of moves. The menu counts a game once its last level is cleared. The browser
stores progress for the current origin. The record is `arcade` in the [gallery save](../../README.md#saves), with
the finished games in `completed`, the furthest level in `levels` and the
results in `best`. The sample upgrades version 1 checkpoints to version 2 by removing
duplicates and preserving the order of first completion.

| Cover | Scene and replay | Goal and controls |
| --- | --- | --- |
| 1 | Cloudstep · `jump` | Three long levels with moving and crumbling platforms, springs, checkpoints and three hidden stars each. Land on enemies to beat them. |
| 2 | Cargo Cove · `push` | Ten rooms of crates and pads, with ice in the middle of the way. Space undoes the last move, and the result compares your moves with the shortest known solution. |
| 3 | Prism Rush · `aim` | Break every prism in three temples. Sentries glow red before they fire, and the Great Prism guards the last temple. Move with WASD, click once to aim with the mouse, and hold the mouse button or Space to fire. |
| 4 | Twin Posts · `command` | Five island maps. Click or tap one of your posts, then a neighbour, to send half of its soldiers. Camps train them, towers shoot, and holding both gold posts wins. |
| 5 | Pine Circuit · `drive` | Three races of three laps, seen from above. Accelerate with W or Space and steer with A/D. Arrows on the road give speed, and grass, puddles and ice take it. |
| 6 | Foxglove · `quest` | Explore a forest, a lake and ruins for three keys, stronger strikes and hidden hearts. The king of the slimes waits behind the last gate. |
| 7 | Sky Steps · `leap` | Climb around three towers over moving, crumbling and bouncing steps. The camera turns with the tower, and the shadow marks the landing spot. |
| 8 | Ridge Rush · `kart` | Three races of three laps in 3D against three rivals. Coins raise the top speed. |
| 9 | Grove Quest · `grove` | Three maps to clear with quick strokes: the third one in a row is a spin. Beaten enemies give levels, and guardians carry the keys. |

## Edit and replay

The [gallery menu](../menu/scripts/menu.rhai) opens the games and counts the clears. Each game has its own script. They start with the same functions for levels, saves and HUD texts, because a scene runs one script. All share the HUD [play.html](ui/play.html).

The levels are data in the scene files, written by the generators in `source/`. They also draw the sprite sheets, build the meshes and reject a level with something floating or out of place. Edit the maps there and run the one of the game with Python 3.

| Generator | Game |
| --- | --- |
| `cloudstep.py`, `cargo.py` with `cargo_rooms.py`, `temple.py`, `posts.py`, `circuit.py`, `foxglove.py`, `steps.py`, `ridge.py`, `grove.py` | The nine games, in the order of the table above |
| `foxes.py` | The fox and its animations in Sky Steps and Grove Quest |
| `mini3d.py`, `sounds.py` | Small shared meshes and the two jingles |
| `pixels.py`, `tracks.py` | Drawing and race track helpers of the others |

For a quick reload check, edit `data.goal` in [leap.json](scenes/leap.json) while Sky Steps is running. The HUD changes without a restart.

```sh
target/debug/rgine --project samples/gallery test --scenario leap
target/debug/rgine --project samples/gallery test --scenario kart
target/debug/rgine --project samples/gallery test --scenario grove
node tools/test-arcade.mjs http://127.0.0.1:8731
```

`tools/check` plays all nine games from the first level to the last one and
includes the game save migration case. `arcade_migration` replays the save upgrade. The Chrome test plays all of Cloudstep and a level of Sky Steps through the keyboard,
visits the other games, and checks the pixel grid, rendered landmarks, retries, level buttons,
portrait sizing and simultaneous touch. It seeds a legacy checkpoint, verifies
its durable upgrade and reloads the progress in the menu on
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
