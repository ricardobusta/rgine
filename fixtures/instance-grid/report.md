# Instance Grid profile

Recorded before this sample moved into the gallery, when it was a separate
project. Package sizes, revisions and tick counts refer to that project.

The release CLI also measured the HUD cue pool on December 17, 2026 using
the Apple M3 Max Metal adapter at 1280 × 720. The run used seed 31, 30 warmup
frames and 300 measured frames from project revision
`74e74dfa316e5dc86bc4b94e09e3644b25cef05f1c4782554d7b7c2f79eb10a7`
and dirty engine checkout `ad5211c`. The pool ended with two active cues, peaked
at two of eight slots, and recorded zero rejected cues. The run recorded
300 CPU update samples, 300 CPU submission samples, and 300 GPU render-pass
intervals. This short run verifies the counters.

## Sustained run

Measured 2026-12-16 on an Apple M3 Max with the release CLI, Metal offscreen
renderer, and a 1280 × 720 target. The run used seed 31, 120 warmup frames, and
100,000 measured frames from the 256-entity moving-mesh sample at project
revision `aa74017d2d6effe3d5f97bacdda330143d5cba2eab06fba23923b4f08dfaafb2`.
The renderer source was at engine commit `bf97560`. The run completed in 67.9
seconds.

| Measurement | Result |
| --- | ---: |
| CPU simulation/script update median / p95 | 0.613 / 0.632 ms |
| CPU render submission median / p95 | 0.058 / 0.065 ms |
| GPU render-pass median / p95 | 0.188 / 0.195 ms |
| GPU timestamp coverage | 100,000 / 100,000 frames |
| Main-view mesh draw calls | 2 |
| Visible mesh instances | 256 |
| Changed transform upload per frame | 5,120 bytes |
| Submitted triangles, including the ground | 3,084 |
| Peak resident CPU asset counter | 1,600 bytes |
| GPU asset payload at peak | 7,732 bytes |
| Geometry / pose buffers | 2,592 / 5,140 bytes |

The two main-view mesh draws are the static ground and one batch for all 256
compatible actors. The geometry buffer contains one ground and one shared marker
mesh. Freezing the sample produces zero transform upload; hiding the first row
compacts the active list to 240 instances and uploads 4,800 bytes while they
move. The browser probe checks those counters on WebGPU and WebGL2.

The declared resident CPU asset counter stayed at 1,600 bytes and the GPU
payload counter stayed at 7,732 bytes across the measured frames. This is an
unpaced desktop throughput run, not a thermally representative game session. It
does not establish a speedup against a previous renderer, mobile performance,
scene-transition memory behavior, thermal limits, or production-scene budgets.
The bounded transient presentation pool is implemented and tested; mobile
device and suspend/resume validation remain open.
