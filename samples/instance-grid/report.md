# Instance Grid profile

Measured 2026-12-16 on an Apple M3 Max with the release CLI, Metal offscreen
renderer, and a 1280 × 720 target. The run used seed 31, 30 warmup frames, and
300 measured frames from the 256-entity moving-mesh sample at revision
`aa74017d2d6effe3d5f97bacdda330143d5cba2eab06fba23923b4f08dfaafb2`.

| Measurement | Result |
| --- | ---: |
| CPU simulation/script update median / p95 | 0.602 / 0.621 ms |
| CPU render submission median / p95 | 0.052 / 0.061 ms |
| GPU render-pass median / p95 | 0.188 / 0.195 ms |
| GPU timestamp coverage | 300 / 300 frames |
| Main-view mesh draw calls | 2 |
| Visible mesh instances | 256 |
| Changed transform upload per frame | 5,120 bytes |
| Submitted triangles, including the ground | 3,084 |
| GPU asset payload at peak | 7,732 bytes |
| Geometry / pose buffers | 2,592 / 5,140 bytes |

The two main-view mesh draws are the static ground and one batch for all 256
compatible actors. The geometry buffer contains one ground and one shared marker
mesh. Freezing the sample produces zero transform upload; hiding the first row
compacts the active list to 240 instances and uploads 4,800 bytes while they
move. The browser probe checks those counters on WebGPU and WebGL2.

This is one short desktop workload. It does not establish a speedup against a
previous renderer, mobile performance, long-session memory behavior, thermal
limits, or production-scene budgets. The sustained physical-device check and a
bounded transient-effects pool remain open.
