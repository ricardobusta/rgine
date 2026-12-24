# Gallery art sources

[export_models.py](export_models.py) turns each named collection of a saved `.blend`
into an RGM model with the engine's converter. It needs Blender 5.0.1. Run it from the
engine checkout.

```sh
blender -b samples/gallery/game/target-run/source/target-run.blend --python-exit-code 1 --python samples/gallery/game/shared/source/export_models.py
```

| Folder | Models | Triangles, total and largest | Atlas |
| --- | ---: | ---: | --- |
| `target-run/` | 75 | 50,094 and 14,328 | `range-atlas.png` |
| `lantern-isles/` | 50 | 25,184 and 3,600 | `isles-atlas.png` |
| `rush-hour/` | 116 | 34,424 and 2,304 | `city-atlas.png` |
| `sunwake/` | 13 | 5,346 and 1,932 | none, vertex color only |

The games use the plain shapes in their `assets/shapes` folders for now, so gallery
builds leave these models out.

## Origin

The models are original work built with Blender scripts. The four images in the
`source/texture-sources/` folders of `target-run`, `lantern-isles` and `rush-hour`
are original AI-generated sources, made for this gallery with OpenAI image generation.
Their embedded content credentials record that origin. The atlases are cropped from
these images. No third-party asset is included.

The last row of `city-materials.png` has five materials and the atlas has four columns.
The atlas uses the first four, foliage, red, blue and skin, and leaves out the purple cloth.

## Known differences from the intended shapes

- The lit lighthouse changes its door columns and light. The tower has no real opening.
- The fox has a simple silhouette. Its jump frame is about 1.17 units tall.
- Building bodies are 24 units wide. Roof trim reaches 24.5 to 24.78 units.
- Cars and the bus extend about 0.064 units past their 4 and 10 unit lengths.
- The lanterns are about 1.43 units tall.
- The bright studs on `artifact-ring` and `artifact-whole` are no wider than the ring,
  so they barely show.

Every animation frame was measured against its triangle limit. A visual check of every
frame is still to be done.
