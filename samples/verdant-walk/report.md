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

## Browser decoding

On 2026-12-16 the [decoder probe](../../tools/test-decode.mjs) ran against an extracted development ZIP built from the same project revision with local engine changes on `a5854242321f`. The archive had 26 entries, 19,218,011 bytes compressed and 39,019,359 bytes expanded. Its SHA-256 was `f4ee0beee2b08de215b2b7cb1dad41a438c39414d4015acddd25ae9984d7a71f`.

On an Apple M3 Max running macOS and headless Chrome 159.0.8154.107 at 1280 × 720, each of three fresh browser launches loaded the same scene in each mode, with no warmup. An 8 ms timer sampled event loop gaps from page initialization until the first frame was ready to draw. The table gives the median of the three largest gaps, one maximum per run. Each backend ran the modes in the order shown, so caching may affect the comparison.

| Backend | No worker API | Worker | Worker creation blocked |
| --- | ---: | ---: | ---: |
| WebGPU | 125.1 ms | 52.3 ms | 155.9 ms |
| WebGL2 | 181.9 ms | 64.5 ms | 188.2 ms |

The worker returned 40,022,496 bytes of pixels and vertices per run. The main thread processed 13–14 timer callbacks during each 102–109 ms worker operation. At zero simulation ticks all three modes produced byte-identical screenshots within each backend. The gaps include other startup work and say nothing about GPU time or total load time. The blocked case incurs an attempted worker launch and local buffer staging. Hosted iframe behavior and mobile performance remain unverified.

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
