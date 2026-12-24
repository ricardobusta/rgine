# Instance Grid

A generated rendering workload with 256 entities that share one small mesh and
material. Every tick animates each transform. The renderer should keep one
vertex copy, group the compatible entities into one instanced draw, and upload
the changed pose range. The local preview meter and native render profile report
draw calls, instance count, upload bytes, triangles, timings, and GPU payload.
The moving field also emits short HUD pulses from an eight-slot presentation
pool. The profiler measures peak occupancy and rejected cues. Freezing the
field stops new pulses, and the current pulses expire on schedule.

Regenerate the synthetic scene and mesh with Python 3, then run the project
checks:

```sh
python3 fixtures/instance-grid/source/generate_scene.py
python3 fixtures/instance-grid/source/generate_mesh.py
target/debug/rgine --project fixtures/instance-grid validate
target/debug/rgine --project fixtures/instance-grid test --scenario field
target/debug/rgine --project fixtures/instance-grid profile --scenario field --warmup 30 --frames 300 --render --output fixtures/instance-grid/.rgine/profiles/field.json
```

The local release Metal run is recorded in the [profile report](report.md).

The sources are engine-owned and generated locally without downloads. The scene
is a rendering stress fixture, not a full game or a physical mobile device
benchmark.
