# Verdant Reach

**This scene is the engine's graphics benchmark.** It should come to use every
graphics feature of the engine, at the highest quality a device can show. The
present version stays as it is until those features arrive. Then the scene must
grow with them: [M3.1](../../../../docs/checklist.md) sets its targets, and each
new graphics feature is finished only after it is used and measured here.

Choose **Verdant Reach** in the menu. Follow the trail along the west bank and turn right onto the timber deck. Click to capture the mouse, use WASD to walk, and press E when the prompt appears to hear the falls. Escape releases the pointer, and a second Escape returns to the menu. On a touch screen, put a finger anywhere on the left half to move with a stick that starts there, and drag on the right half to look around. Tap **Listen** at the falls.

The scene uses the full browser drawing buffer. Retro scaling is an explicit project choice through `[pixel]` in `game.toml`, which the gallery leaves out.

## Run locally

From the engine checkout, start the preview and open the URL printed by the CLI.

```sh
tools/cargo build --locked -p rgine
tools/build-web
target/debug/rgine --project samples/gallery preview --port 8733
```

## Rebuild the art

The six images in `texture-sources/` are original AI-generated sources. Run `python3 samples/gallery/game/verdant-walk/source/build_materials.py` with Pillow to pack one 1024 × 1024 tile per material into the 3072 × 2048 atlas. RGM2 mesh UVs repeat the grass and soil tiles every two world units. Five additional filtered levels reduce shimmer at grazing angles.

Run `python3 samples/gallery/game/verdant-walk/source/generate.py` to regenerate the meshes and sound using the Python standard library. The generator reads oak positions and water height from `meadow.json`. Regenerate after changing them to update the static ground shading and pond mesh.

## Rendering scope

Each of six foreground oaks uses a forked trunk, 15 crown clusters and 2,025 cutout leaves. The wind moves the leaf cards. Distant trees use simplified meshes. The pond intersects a continuous basin. A mirrored camera draws the surroundings at half width and height. The water shader distorts that image with animated slopes, varies the reflection by viewing angle and blends in a depth tint painted into the mesh. Falling water uses a separate animated sheet.

The leaves cast moving shadows across the path. The scene uses a 2048 × 2048 sun depth map and baked contact shading near the roots. Look for reflected clouds in the pond and highlights on wet granite beside the falls. The rocks use lower roughness than the tree bark or soil. Edit `lighting.shadows.strength`, `atmosphere.clouds` or the wet granite's `components.pbr.roughness` in [meadow.json](scenes/meadow.json) to compare effects in preview. Each accepts zero through one. See the [lighting settings](../../../../docs/architecture.md) for details.

The sky uses approximate single scattering and a flat cloud layer. The water has no refraction or fluid simulation. Movement stays at a fixed eye height and the water is walkable.

Run `target/debug/rgine --project samples/gallery test --scenario walk` for the 396-tick route. The [measurement report](report.md) covers the browser package, captures and native profiling.
