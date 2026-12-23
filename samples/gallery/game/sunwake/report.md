# Sunwake build and performance report

Recorded before this sample moved into the gallery, when it was a separate
project. Package sizes, revisions and tick counts refer to that project.

Local run on 2026-12-16. Project revision `40360aa3f0a80a8aaacb5857615e4fd64f00e9b5a8283a8dca6ec02fd1fcffd2`. The workspace lacked Git metadata, so this is an unpinned development export with optimized binaries. Shipping from a locked engine revision remains a separate gate.

## Assets and package

Five original RGM1 meshes and two synthesized mono 22.05 kHz PCM chimes come from [generate.py](source/generate.py). The engine reads these assets directly. The cooker selects them alongside three HTML layouts, three scene documents, three scripts, a shared prefab and the runtime manifest. All 18 inputs resolved, with no external game content or conversion adapters. Neither replay, the generator, local settings nor the preview watcher appeared in the archive.

| Measurement | Result |
| --- | ---: |
| Cooked project bytes | 537,414 |
| Wasm bytes | 8,615,758 |
| Total extracted bytes | 10,679,630 |
| ZIP bytes | 2,345,116 |
| Archive entries | 27 |

Two consecutive exports on this machine compared byte for byte equal. SHA-256 was `e9cbbfaebe99cb97a1be4afab500f34718d1ac7f3c828eeb4a37138869cad917`. The extracted ZIP passed the Chrome route locally on WebGPU and WebGL2. An upload to itch.io remains unverified.

## Browser profile

The [profile tool](../../../../tools/profile-web.mjs) ran the extracted build above in Chrome 159.0.8154.107 on macOS with an Apple M3 Max. Both runs used 1280 × 720, seed 42, 30 starting-view warmup frames and 504 measured crossing ticks. Both passed 25 replay assertions. Times are milliseconds, median / p95.

| Backend | Simulation | CPU render submission | GPU passes | Positive GPU intervals |
| --- | ---: | ---: | ---: | ---: |
| WebGPU | 0.20 / 0.40 | 0.30 / 0.60 | 0.393 / 0.786 | 504 of 504 |
| WebGL2 | 0.20 / 0.40 | 0.50 / 0.90 | unavailable | unavailable |

The WebGPU run recorded no invalid, skipped, zero or pending samples. The harness times the exported Wasm player with prefetched assets and excludes the normal page UI, storage, audio and network. These single runs include timing instrumentation and browser precision limits. Use repeated measurements on target devices before setting thresholds.

## Gameplay and images

The 504-tick crossing replay passed 25 assertions, including trying the beacon early, collecting each prism once, colliding with the plinth, completing the crossing, releasing scene assets and restarting. The resume route passed ten assertions. At sunrise the only four live resources were the terrace, sun, ending HUD and completion chime. MCP changed movement speed from 3 to 6 in a temporary copy. The next forward step doubled from 0.05 to 0.10 units, and restoring speed 3 preserved the original route.

The [browser probe](../../../../tools/test-sunwake.mjs) controls frame timing, sends DOM input, verifies an IndexedDB checkpoint across navigation, and checks the amber and cyan crystal facets at 1280 × 720 and 390 × 844. The lit disc at the ending must appear pale gold. RGB tolerance is ten per channel. The probe also uses the on-screen movement buttons and checks pickup. It writes title, courtyard, ending and portrait screenshots under `.rgine/captures/` for both backends. Physical mobile touch and sustained frame pacing remain open.

## Historical native profile

Apple M3 Max, macOS 27.2.1, Chrome 159.0.8154.107 for browser checks. Native release CLI, seed 42, 504 warmup ticks, 1,512 measured ticks per run. Render profiles include 1280 × 720 offscreen Metal rendering. CPU times are microseconds, shown as median / p95. The headless column comes from separate runs with rendering disabled.

| Run | Headless update | Update with rendering | CPU render submission | Positive GPU intervals |
| --- | ---: | ---: | ---: | ---: |
| 1 | 8.63 / 11.96 | 10.50 / 17.04 | 63.46 / 275.67 | 644 |
| 2 | 7.08 / 10.38 | 10.58 / 18.17 | 72.88 / 307.25 | 688 |
| 3 | 7.29 / 10.29 | 10.00 / 17.54 | 71.17 / 303.67 | 666 |

The three headless p95 values ranged from 10.29 to 11.96 µs. Render submission p95 ranged from 275.67 to 307.25 µs, with a 12.28 ms maximum on run one. The peak was 4,594 triangles and 420,770 bytes of engine-accounted resident assets. These totals exclude GPU allocations and browser memory.

The median **positive** GPU interval was about 0.034 ms in each run. Fewer than half of all frames had a positive interval. Only those intervals enter the current GPU statistics. The sample cannot establish a reliable per-frame GPU budget, and the offscreen timings omit browser compositing, UI, audio and presentation. Keep GPU regression thresholds disabled pending a timing coverage investigation.
