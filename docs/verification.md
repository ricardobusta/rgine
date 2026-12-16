# Testing and profiling

Status **Partially implemented** · The test layers below describe the target coverage. Performance thresholds remain provisional until standalone workloads and hardware are fixed.

## Test layers

| Layer | What it verifies |
| --- | --- |
| Unit and invariants | Math, scheduling rules, stable ID mapping, save migrations, scene schemas, lease accounting, and capability resolution. Test malformed and older data, including data rejected partway through loading. |
| Headless gameplay | Start a scene at a fixed tick rate with a specified seed, recorded input, and deterministic test adapters. Assert scores, positions, events, scene transitions, save behavior, and resource ownership at named ticks. Use fixture files and test implementations of window, audio, and network services. |
| Reload and tool integration | Exercise the public CLI and MCP paths from a real project. Cover stale revisions, invalid scripts, failed multi-file edits, recovery, cancelled jobs, and revision reporting. Smoke-test discovery and round trips with Codex. |
| Rendering and UI | Capture offscreen frames at known ticks and viewports. Assert layout bounds, semantic UI state, action routing, and stable visual regions. Keep tolerance-based images and baselines for selected backend/device classes, including browser and touch layouts. |
| Import and content | Run versioned fixtures for geometry, materials, hierarchies, unsupported fields, and repeated imports. Assert stable IDs, preserved overrides, readable loss reports, and reproducible output. |
| Packaging and runtime | Build each platform from its normal entry point and launch on reference hardware/browser. Verify controls, audio on user interaction where needed, scene loads, persistence after restart, pause/resume where applicable, and expected module/package contents. |

The replay contract is reproducibility for a pinned engine/project version and test profile. Record fixed tick rate, RNG seed, action inputs, authored and cooked content identifiers, and test-double behavior. Compare stable sorted snapshots and declared gameplay tolerances across target architectures. Establish any stricter floating-point or network determinism guarantees separately, with fixtures for the specific physics, scripting and networking implementation.

The standalone sample replays check first-person movement and collision, target selection, interaction outcomes, inventory changes, and repeated actions. Compare snapshots at named events and camera landmarks so platform timing differences can be evaluated against declared tolerances.

The standalone test portfolio uses the same named scenario and reporting interfaces across several generated workloads: responsive 2D input and layout, deterministic scheduled action, accelerated progression and transactions, and first-person interactions. Every fixture lives in the engine workspace and can run without external project files, credentials, or proprietary tools.

Run fast simulation, schema and tool tests on each change. Run GPU/browser smoke and visual suites on relevant changes, then a broader matrix on scheduled and release runs. Keep real-device mobile tests and heavier profiles on known runners. Retain logs and captures with the applied revision and build settings for diagnosis.

## Current check evidence

The [Pocket Orchard sample](../samples/pocket-orchard/README.md) runs five controlled-calendar replays for growth, capped offline accrual, fake provider results, clock rollback, and v1 save migration. Its browser test restores a legacy checkpoint, advances time without waiting, persists a claim across reload, checks the upgraded storage cap, and rejects cancelled, failed, unavailable, unsolicited, and duplicate rewards. The probe runs against exported WebGPU and WebGL2 builds and is included in CI. This verifies save and progression behavior; it does not measure an instanced rendering workload or sustained physical-device performance.

The [Target Run sample](../samples/target-run/README.md) has four headless scenarios for changing aim, cooldown rejection, target hits and score, scheduled reuse with generation counters, pause/resume, retry, and versioned best-score restore. Its browser probe checks a real Space fire, pauses while further fire input and 20 frame advances leave score unchanged, reloads the saved best score in WebGPU and WebGL2, and retries without losing the record. These are contract-sized gameplay checks, not a production combat or performance benchmark.

The [Instance Grid profile](../samples/instance-grid/report.md) ran 300 measured release frames after 30 warmups at 1280 × 720 on Apple M3 Max/Metal, with positive GPU intervals on all frames. It recorded 256 instances in two main-view mesh draws, 5,120 changed-transform upload bytes per frame, and 7,732 GPU asset bytes. The [browser counter probe](../tools/test-instance-grid.mjs) also verified zero uploads for a frozen workload and 240-instance compaction on WebGPU and WebGL2. This is a desktop smoke workload, not a mobile performance or sustained thermal result.

On 2026-12-16, `tools/check` passed formatting, the permissive Cargo license allow-list (211 active packages), Clippy with warnings denied, 11 CLI unit tests, 15 runtime contract tests, CLI build, and the generic stdio MCP contract. The MCP contract covers the project guide and indexed scene, prefab, asset and replay discovery; scene and prefab field edits; source reads and edits; preview/reload; revision conflicts; invalid-source recovery; replay; and profiling. The project-workspace test confirms `.rgine/` creates ignored `cache`, `builds`, `captures`, `logs`, `profiles`, `temp`, and `transactions` directories while preserving existing ignore rules. The itch HTML5 export produced and validated an 18-file contract ZIP with root `index.html` and 10,179,631 expanded bytes. Browser automation on the extracted ZIP passed on WebGPU and WebGL2 for rendering, keyboard, audio, touch, reflow, and save behavior. `python3 tools/test-codex-host.py` passed through Codex app-server discovery, edit/reload, replay, CPU profile, requested render profile with graceful no-adapter reporting, asynchronous profile cancellation/completion, and release itch export/manifest reading. It was rerun after stream-index metadata changes. The sandboxed run covered no-adapter behavior. A [second run with Metal access](#codex-gpu-profiling) covered direct and queued GPU timings. No upload to an itch.io draft has been performed. Hosted CI and mobile and desktop export readiness also remain unverified. Cargo reports a non-fatal future-compatibility warning from `block` 0.1.6.

## Asset cooking and memory checks

The browser audio contract spies on decoded buffers and playback starts. Repeated rendering of a frame must not replay its sound event, and one cue decodes once before playback. The probe passes on Chrome WebGPU and WebGL2.

Run `tools/check` for the 100-cycle lease test, budget rejection, six target cook profiles, selective invalidation, corrupt cache recovery and MCP discovery. With a web host built, `python3 tools/test-cook.py` also compares ZIPs from a warmed cache and a fresh copy of the same fixture after removing its generated workspace. Both ZIPs matched byte for byte locally.

For an interactive check, use **F3** or `?stats=1` on the live preview. Every 30 frame intervals the panel shows FPS, p95 frame time, CPU time for simulation plus UI, CPU time for render submission, triangles, CPU residency and GPU asset bytes. WebGPU also reports render pass p95 when timestamp queries are supported. Each result counts positive, zero and missed intervals separately. Only positive intervals enter the percentile. Four asynchronous readback slots bound pending work. The renderer skips samples if all slots are busy. Results may arrive in the next window. Switching scenes, resizing, reloading or hiding the panel discards the old window. WebGL2 and devices without timestamp queries display an explicit unavailable status. Only the preview host serves the panel. Run `node tools/test-arcade.mjs http://127.0.0.1:8732` against the arcade preview to exercise the panel on WebGPU and WebGL2.

Run `node tools/profile-web.mjs EXTRACTED_DIRECTORY REPLAY.json [OUTPUT.json]` to measure an exported player in Chrome. Pass an unused output path in the project's ignored profiles directory. The [standalone report](../samples/sunwake/report.md) records the results for an extracted ZIP. The tool prefetches content, warms the starting view for 30 frames, advances one fixed tick per animation frame, checks replay assertions and drains outstanding queries. CPU times include the Wasm step and render submission respectively. The harness excludes network transfer, DOM UI, audio playback and save writes. Browser timer quantization and device load can affect short intervals.

On 2026-12-16, four cycles from the menu to Sky Steps and back on each browser backend returned to 917,600 and 75,228 active GPU asset bytes respectively with the current vertex layout. Renderer-owned fallback bindings are excluded. The menu previously used 5,767,264 bytes. Splitting the artwork by scene saved 84% of the menu's GPU payload. The menu and five 2D scene screenshots matched the previous PNGs byte for byte. The web cook reused all eight media variants on a warm run, and the development ZIP passed the package check and all nine Chrome routes. The earlier streaming build contained 45 files and measured 2,381,030 bytes compressed and 10,679,419 expanded. Two exports had identical SHA-256 digests. The extracted files matched the browser-tested static directory.

Run `node tools/test-stream.mjs EXTRACTED_ARCADE_DIRECTORY` against an arcade export. The Chrome probe compares requested content hashes with the startup inventory. On WebGPU and WebGL2 the initial 16 files accounted for 44,793 of 722,517 cooked game bytes. That defers about 94% of game content. The figures exclude the engine, player scripts, index, notices, and transport compression. They measure body sizes from the requested files and do not predict startup latency.

The same probe checks actual worker messages, transfer sizes and digests. It cancels a completed decode before scene activation and verifies the old scene stays playable and the worker is released. It also delays a request, cancels it and enters a different scene, then corrupts a response and retries it successfully. It checks reuse on restart and a fresh request after leaving and re-entering the course. A runtime test compares 100 cycles of deferred loading against the eager simulator, including failed digest verification, canceled staging, explicit retention and release. A separate test checks hot reload with stale bytes. The browser preview probe verifies that an inactive asset stays deferred, 22 scene parameter edits reuse the resident mesh, and changing that mesh causes exactly one new fetch and decode while preserving selection. It also checks that a scene without a sky retains its background when directional lighting changes.

## Native background loading

`BundlePlayer` reads cook-indexed documents on the caller and moves the digest reader to a bounded native worker. It verifies source hashes, decodes PNG and RGM there, then imports results only after the simulation's full transition budget passes. The `Poll` API lets a native host keep presenting the last committed session while startup or a tick waits. Cancellation drops pending scene changes and staging. A single queue bounds work, and per-batch channels prevent a canceled reply from leaking into a later request. `bundleStreaming` reports source and decoded bytes, worker time, and peak or remaining staging. Existing `bundleReads` totals remain available.

Run `python3 tools/test-native-stream.py` to compare every authored route across the six cook profiles. On 2026-12-16, all 19 routes matched authored assertion counts and gameplay state on every profile. The local macOS release CLI completed each replay. Media tests check worker affinity, stalled reads, cancellation, queue backpressure, corrupt sources, budget rejection, invalid vertices, recovery, and 100 load/release cycles against eager simulation. `tools/check` and `python3 tools/test-cook.py` exercise contracts and MCP/job reports. Native UI integration and other operating systems remain unverified.

Run `node tools/test-decode.mjs EXTRACTED_MEADOW_DIRECTORY` to compare a worker, a missing worker API and a blocked worker constructor. The [browser sample report](../samples/verdant-walk/report.md#browser-decoding) records event-loop responsiveness and frame equality. Runtime contracts cover budget rejection before decode, stale and malformed results, partial cancellation, both mesh layouts and texture reload. The separate `profile-web.mjs` harness drives the Wasm player directly with synchronous decoding.

All nine arcade routes passed native cooked replay for each of the six profile names. For example, `target/release/rgine --project samples/arcade test --scenario kart --target web` read 299,352 bytes during the route. A profile selects data conversion. Device launch, native distribution and platform-specific graphics require separate checks.

The table records local release CLI profiles for arcade source revision `55155e7f613184bfec54c1765120efddcde40a828d167ab3e7e4fd4de5e2e01c`. Each run used Metal on an Apple M3 Max, three warmup ticks and 70 measured ticks at a fixed 426 × 240 logical render size. These are short samples of each route. The final column shows the limited number of positive GPU timestamp intervals. Timing comparisons need wider coverage.

| Scenario | Peak resident CPU bytes during samples | CPU high-water bytes including transition | Peak active GPU asset bytes | Peak triangles | Valid timestamps |
| --- | ---: | ---: | ---: | ---: | ---: |
| jump | 980,769 | 1,900,982 | 950,464 | 4 | 46/70 |
| leap | 80,609 | 1,000,822 | 50,172 | 696 | 48/70 |
| kart | 259,025 | 1,179,238 | 228,568 | 3,174 | 36/70 |
| grove | 226,337 | 1,146,550 | 195,940 | 2,616 | 36/70 |

For example, run `target/release/rgine --project samples/arcade profile --scenario jump --warmup 3 --frames 70 --render`. The `gpuAssetsAtPeak` categories sum to `peakGpuAssetBytes`. These count the renderer's active vertex, pose and sprite buffers and uncompressed atlas textures. They exclude attachments, driver overhead, pipeline state, upload staging and allocations retained by submitted GPU work. CPU asset bytes follow the [runtime lease contract](architecture.md#runtime-leases). Process memory and device-wide GPU memory require separate measurements.

## Coordinated edits and recovery

- [The stdio test](../tools/test-mcp.py) plans and applies a five-file edit across two scenes, a prefab, a script and a HUD. It verifies local and world positions, prefab inheritance, the live tick and revision, targeting, invalid light settings, missing parents, cycles, stale requests, and retries after a later change. The [runtime contract](../crates/runtime/tests/contracts.rs) also moves a nested collider through reload.
- [The CLI test](../tools/test-batch.py) races four processes with the same operation, checks a stale writer, reconstructs interrupted journals in a temporary project, verifies byte-exact rollback and receipt recovery, and confirms preservation of an unexpected external modification. A 90-entity batch with fractional coordinates checks numeric round trips. These simulations cover process interruption, without testing power loss or filesystem failure.
- [The live browser probe](../tools/test-preview.mjs) applies scene and prefab changes from a second CLI process. At 400 × 800, the center pixel changes to red under a front light, black under a reversed light, then the background after the parent moves off center. Chrome WebGPU and WebGL2 both passed within two channel levels. The unlit fixture retained its baseline colors. The nine arcade routes, streaming checks and Sunwake playthrough passed on both backends with this renderer.

## Asynchronous jobs and high-resolution showcase

- The engine CLI passed Clippy and the 10 CLI plus 13 runtime contract tests. The new [MCP job probe](../tools/test-jobs.py) passed queued and running cancellation, same-operation retries, stale-revision rejection, play preview during a long profile, revision-pinned replay/profile/cook, local web and itch exports, immutable manifests, exact archive extraction, output cleanup and server disconnect cleanup.
- [Verdant Reach](../samples/verdant-walk/report.md) runs at 1280 × 720 without a pixel grid. Its 396-tick route reaches the overlook and requests audio. The Chrome probe checks cloud contrast, shadow across the trail, animated water pixels and textured surfaces on WebGPU and WebGL2. Native offscreen Metal profiles cover a route cycle and query slot reuse. Timestamps span all enabled passes from the sun depth map through the reflection, sky and main view. Triangle counts include the additional submissions. GPU asset bytes exclude depth maps and other render targets.

## Scene edit latency

Local measurements used an Apple M3 Max, macOS 27.2.1, a debug CLI, the optimized Wasm player, Chrome 159.0.8154.107 and the small standalone board fixture at revision `83dcf9905d6d1d1dfcc5250188ccf9640ed8e402d04cde1e5ada67d8587c75c6`. Values exclude engine compilation, preview startup and agent response time.

| Warm operation | Samples | Median | p95 |
| --- | ---: | ---: | ---: |
| Local MCP reload after one field edit | 50 | 0.92 ms | 1.11 ms |
| MCP plan, commit and reload for one field | 50 | 26.07 ms | 27.88 ms |
| Local MCP reload after three file edits | 50 | 1.06 ms | 1.14 ms |
| MCP plan, commit and reload for three files | 50 | 38.85 ms | 41.02 ms |
| Scene write through HUD change on WebGPU | 20 | 114.03 ms | 119.37 ms |
| Scene write through HUD change on WebGL2 | 20 | 100.87 ms | 117.24 ms |

Run `python3 tools/test-mcp.py --timing` after `tools/check`. The stdio measurement alternated four and five columns in an isolated copy after five warmups per case. The batch also changed a prefab color and an inactive scene parameter. It checked the new center coordinate, applied revision and unchanged tick. Run `node tools/test-preview.mjs` after the browser CI build steps to repeat the browser probe. It alternates widths after two warmups at 400 × 800, checks one changed file per save, and observes the HUD in an animation frame. This measures the page update, excluding physical display latency. The same run checks script and HTML changes, failed edits and recovery. Larger projects need separate measurement.

## Pinned engine and browser runtime

Run `python3 tools/test-codex-host.py` to test the current build inputs in a disposable Git repository. After committing the changes, run `python3 tools/test-codex-host.py --committed` to build a local clone of HEAD. Both modes need the Codex executable, Git and a cached web and native toolchain. The probe creates a separate game repository, gives the temporary Codex home a trust entry for that project, and launches the local app-server. It does not change the developer's Codex settings, send a model request or upload a build.

On 2026-12-16 the real engine checkout at `a585424` passed linking, trusted Codex discovery, preview edits, reload, replay, job handling, release ZIP creation and dirty-checkout rejection in an isolated clone. The full 64-character object ID appeared in the lock and build manifest. The same workflow passed again with the updated checks in a disposable SHA-256 commit based on that revision. The CLI ran from the sibling game directory. A wrong pin, missing browser receipt, development receipt, wrong host commit and altered Wasm each failed without leaving an output ZIP. The passing MCP release archive had 17 files and its manifest matched the MCP resource. These runs exercised the unavailable-GPU fallback. The app-server logged a background WebSocket failure that did not affect local MCP calls.

Temporary copies of Pocket Arcade and Sunwake also launched preview from their own directories using one engine binary. They resolved the same engine lock, recorded matching development override hashes and had different project-scoped MCP entries. The browser manifests identified the correct games and both servers returned Wasm. Opening the exported artifact through the interactive Codex client remains a separate check.

## Profiling interface

### Codex GPU profiling

On 2026-12-16 the [app-server probe](../tools/test-codex-host.py) built an independent engine checkout, linked its full Git commit to a temporary trusted project, and exercised the MCP workflow on Apple M3 Max. Codex app-server 0.178.0-alpha.5 returned Metal intervals for 30 of 30 direct frames and 5 of 5 queued frames. A pinned release ZIP passed the local checker and its manifest matched the MCP resource. A dirty checkout correctly failed release export. The app-server logged a Responses WebSocket connection error. This probe uses local RPC without a model turn.

### Interpreting native GPU timings

`gpuTimingScope: render_passes` spans the first render pass through the end of the main pass. Older geometry-only profiles use a different scope. Timestamp readback waits for GPU completion after each batch of up to 2,048 frames. The wait contributes to elapsed wall time and is excluded from CPU submission samples. Coverage is the fraction of measured frames with a positive interval. The profiler counts submitted triangles including reflected meshes, water and sprites. Render targets are excluded from GPU asset bytes.

Native profiles can request offscreen rendering and GPU timestamps where the adapter supports them. The report separates script/simulation update, CPU render submission, GPU pass timing, peak decoded asset bytes and submitted triangle counts. `renderRequested`, `renderAvailable` and `renderError` distinguish an explicit CPU-only profile from a requested render pass that cannot initialize because there is no adapter. In either case the CPU samples complete. A null GPU metric with an available adapter means timestamp queries were unsupported or yielded no positive intervals. Profile runs record adapter, backend, operating system, architecture, build type, resolution, seed and revision. Compare profiles only when these fields match.

Example CLI for the same operations exposed through MCP:

```sh
rgine test --scenario reflow --seed 42
rgine profile --scenario reflow --warmup 120 --frames 300 --output .rgine/profiles/reflow.json
rgine profile --scenario reflow --warmup 120 --frames 300 --render --output .rgine/profiles/reflow-render.json
rgine profile compare baseline.json .rgine/profiles/reflow.json
```

- **CPU and responsiveness.** Measure frame, fixed tick, script, render extraction and submission, UI layout, audio callbacks, and asset decode/upload CPU time. Track process CPU utilization, system timing spans, scheduling stalls, allocation counts where instrumented, process RSS where available, and runtime-managed memory on all tiers. Track elapsed time from last atomic source save to applied revision and from local invocation to an interactive preview.
- **GPU.** Record frame/pass timestamps when the backend exposes valid queries. Include backend, driver/browser, GPU, query availability, render resolution, draw calls, and primitives. Resolve queries asynchronously to avoid changing the workload being measured. Report unavailable GPU timing explicitly and preserve CPU frame and rendering counters for comparisons on restricted profiles. [wgpu timestamp query example](https://wgpu.rs/doc/wgpu_examples/timestamp_queries/index.html).
- **Mobile load.** For the portable instancing sample, record instance counts, uploaded instance bytes, effect-pool occupancy and high-water marks, and overflows. Use a short repeatable scenario to compare changes. For release checks, run the same workload for 20–30 minutes on the agreed physical devices and record frame pacing over time, memory growth, and available thermal or battery metrics.
- **Assets and builds.** Track asset residency by owner, CPU staging and GPU allocations accounted by the engine, loading and transition times, shipped modules, package size, and web startup transfer size. Include explicit retention, peak transition memory, and deferred GPU retirement in reports.
- **Outputs and comparison.** Write machine-readable summaries and optional trace/capture artifacts. Record commit/content revision, engine/profile config, fixture, seed, target, adapter, environment, frame/sample count, and warmup. Compare median and p95 against matching baselines, using repeated runs and a noise allowance measured on the same runner before enabling CI failures. Report cold startup separately from warmed execution.

## Pilot performance targets

| Metric | Proposed budget and conditions |
| --- | --- |
| Script and stylesheet reload | p95 ≤ 1 s on the warmed development host, from source save to applied revision in the reference scene |
| Interactive preview | p95 ≤ 5 s from invocation with the engine already built and a warm asset cache, excluding AI request time |
| Quick verification | Common headless scenario command ≤ 5 s wall time on a warmed runner, using the prebuilt runner |
| Short profiling pass | ≤ 15 s wall time for the warmup plus sample run and summary on the reference scene, with vsync/measurement settings documented |
| Frame delivery | Provisional p95 ≤ 16.7 ms frame time for the standalone 3D sample on selected desktop hardware and render settings. Set mobile and web targets after choosing devices and browsers. Measure CPU and GPU separately to explain misses. |
| Asset lifetime | After 100 load/unload cycles and completion of deferred frees, live asset counts and engine-accounted asset bytes return to the baseline plus explicitly retained assets, with staging queues drained. Record process memory separately. |

At the first milestone record actual device models, OS/browser versions, resolutions, renderer profiles, and fixture sizes next to the initial results. Set mobile install size, web initial transfer, peak resident memory, and advanced 3D budgets from the standalone workloads and target audience.
