# Verdant Reach measurements

Measured on 2026-12-16 at project revision `09981c6496101fba66c752d60f58d358bfebf4b60dc8d017a79269b02f0025bb`. The engine workspace lacked Git metadata at measurement time. These are local development measurements.

## Browser package

The 396-tick walk passed eight assertions, including acquisition of the overlook target, the interaction and the sound event. Chrome WebGPU and WebGL2 ran the same 1280 × 720 export. The [browser probe](../../tools/test-verdant.mjs) checks atlas dimensions, leaf UV bounds, cloud and trail shadow contrast, surface variation, animated water pixels and page errors. It sends movement and pointer input. Camera motion and physical audio playback require separate observation.

| Measurement | Result |
| --- | ---: |
| Cooked assets | 28,839,746 bytes |
| Browser Wasm | 8,577,099 bytes |
| Complete browser directory | 38,945,206 bytes |
| Development itch.io ZIP | 19,198,945 bytes |
| PNG atlas | 3072 × 2048 RGBA |
| Leaf cards per foreground tree | 2,025 |

The [local ZIP](.rgine/builds/verdant-lighting.zip) passed CRC, path, count and size checks. All 25 entries matched the browser build byte for byte. Hosting inside itch.io remains unverified. Local captures show [Metal](.rgine/captures/atmosphere.png), [WebGPU](.rgine/captures/browser-webgpu.png) and [WebGL2](.rgine/captures/browser-webgl2.png).

## Native Metal profile

Apple M3 Max, macOS, release CLI, seed 73, 1280 × 720 offscreen, 60 warmup ticks. The [short profile](.rgine/profiles/atmosphere-walk.json) measured a full route cycle. The [long profile](.rgine/profiles/atmosphere.json) crossed the 2,048-frame query batch boundary. Profiles loop the replay when it ends.

| Metric | 396 frames median / p95 | 2,400 frames median / p95 |
| --- | ---: | ---: |
| Simulation update | 5.833 / 23.875 µs | 8.667 / 31.875 µs |
| CPU render submission | 476.708 / 727.333 µs | 587.458 / 1,302.959 µs |
| GPU render passes | 0.761 / 1.221 ms | 0.752 / 1.596 ms |
| Positive GPU intervals | 396 of 396 | 2,400 of 2,400 |

The GPU interval spans the shadow, reflection, sky and main passes. It excludes presentation, browser compositing, HTML and audio. Timing spread between runs warrants repeated measurements before setting regression thresholds.

Peak submitted geometry was 543,249 triangles including shadow casters, reflected geometry and water. Peak CPU asset residency was 40,244,690 bytes. GPU asset payload was 54,002,216 bytes, including 33,546,240 bytes for the atlas and mip chain. Render targets, including the shadow map, transient allocations and driver overhead are excluded.

## Shadow cost

Before adding metal/roughness lighting and atmosphere, two 2,400-frame runs on the same machine varied only the directional shadow setting. The [disabled run](.rgine/profiles/no-shadows.json) measured 0.336 ms median and 0.470 ms p95 with 366,328 peak triangles. The [2048 × 2048 run](.rgine/profiles/sun-map.json) measured 0.562 ms median and 0.915 ms p95 with 543,249 peak triangles. Both returned all 2,400 GPU intervals. These single runs give a rough cost estimate for the scene.
