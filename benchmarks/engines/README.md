# Comparison with other engines

The same scenes in RGine, [Bevy](https://bevyengine.org) 0.20.1 and
[Fyrox](https://fyrox.rs) 1.0.1. They measure what the engine costs, so the
scenes are plain and generated. All three use the Rapier physics engine.

| Scene | Work in one frame |
| --- | --- |
| `empty` | Only the ground |
| `moving` | Game code sets position and rotation of every box |
| `native` | `moving` in a native Rust module. RGine only, up to 256 boxes |
| `physics` | Boxes fall in layers, settle and are drawn where they are |
| `crowd` | 8,192 figures that the engine moves. RGine only, needs `--render` |

RGine games run Rhai scripts by default, and games for the other two are Rust.
`moving` and `physics` therefore include the cost of the script. Every program
simulates one tick of 1/60 s in each frame and runs as fast as it can. With
`--render` it draws 1280 × 720 pixels with one light, without shadows,
antialiasing or post-processing.

```sh
cargo build --release -p rgine
(cd benchmarks/engines/bevy && cargo build --release)
(cd benchmarks/engines/fyrox && cargo build --release)
python3 benchmarks/engines/run.py --output report.json
python3 benchmarks/engines/run.py --render --output report-gpu.json
```

The three builds need about 5 GB. Close other programs before measuring.

- `cpuMsPerFrame` is the processor time of all threads, and `cpuSpread` its
  lowest and highest round. Compare engines by it.
- `wallMsPerFrame` is the time until the next frame can start. With `--render`,
  Bevy waits for the graphics card after each frame and RGine does not, so do
  not compare engines by it there.
- `gpuMs` is the time of the render passes. Fyrox does not report it, and Bevy
  reports it only where the graphics driver allows it, which excludes Metal.
- `peakMiB` is the most memory the process used. For RGine it includes the
  command line tools, and for Fyrox with `--render` a window.
- `error` means that the engine refused the scene. RGine limits what a script
  can do in one tick.

## Results on an Apple M3 Max

Measured on 2026-12-25 with RGine 0.1.20 and macOS 27.2.1 while other programs
were also running. The table shows `cpuMsPerFrame` with `--render`.

| Scene | RGine | Bevy | Fyrox |
| --- | ---: | ---: | ---: |
| `empty` | 0.23 | 4.02 | 0.72 |
| `moving`, 256 | 0.69 | 4.59 | 1.65 |
| `moving`, 640 | 1.71 | 4.55 | 3.11 |
| `moving`, 4,096 | refused | 6.56 | 14.67 |
| `physics`, 512 | 1.76 | 5.29 | 3.54 |
| `physics`, 2,000 | refused | 7.34 | 14.86 |

Without `--render`, which leaves only the simulation, `moving` with 640 boxes
costs 1.58, 0.16 and 0.05 ms, and `physics` with 512 costs 1.54, 0.44 and 0.66 ms.

These programs are not part of the engine workspace, its tests or its packages.
