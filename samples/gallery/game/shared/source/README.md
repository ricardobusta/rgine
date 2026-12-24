# Gallery art sources

[shapes.py](shapes.py) builds the vertex-coloured meshes of the newer games. Each
game has its own `source/placeholders.py` that calls it.

[export_models.py](export_models.py) turns each named collection of a saved `.blend`
into an RGM model with the engine's converter, for games that are modelled in Blender.
No gallery game uses it at the moment. It needs Blender 5.0.1.

```sh
blender -b GAME/source/GAME.blend --python-exit-code 1 --python samples/gallery/game/shared/source/export_models.py
```
