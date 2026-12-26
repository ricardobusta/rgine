# Testing and profiling

Status **Partially implemented** · The test layers below describe the target coverage. Performance thresholds remain provisional until standalone workloads and hardware are fixed.

See the [test suite and implementation handoff](test-plan.md) for runnable
commands and a milestone coverage map. The release replay suite discovers
registered routes in all engine-owned fixtures and samples. The local run
covered 30 authored routes, 304 assertions and 180 comparisons across six
cooking profiles on one host. The [browser parity test](../tools/test-parity.py)
compares 244 snapshots from those routes per backend, 488 total across Chrome
WebGPU and WebGL2 on macOS. Physical device verification is separate.

The [save recovery probe](../tools/test-save-recovery.mjs) passed on Chrome
WebGPU and WebGL2 on macOS. It covers denied storage, a transaction abort with
a successful retry, and preservation of existing data after a rejected
restore or a newer record encountered before or during play. All three
checkpoint protection cases run in the required web lane. The quick lane
also verifies that Instance Grid leaves its animation at tick 5 through
120 suspended steps and advances to tick 6 on resume.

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

The `m1_3_live_sprite_selection` acceptance case exports an engine-owned
sprite scene with BC3-sRGB KTX2 and PNG variants, then runs the packaged player
on Chrome WebGPU and WebGL2. On the local BC-capable WebGPU adapter, a damaged
optional variant is rejected while the PNG stays active. A verified variant
then uploads, changes `spriteTextureFormat` to `bc3-srgb`, and reduces active
GPU atlas bytes by more than half. WebGL2 keeps the PNG. A WebGPU adapter
without BC support was unavailable for this run.

The `m1_4_safe_area_container` case exports an engine-owned HUD with a
`data-safe-area` node and a full-viewport sibling. Chrome WebGPU and WebGL2
checks apply nonzero simulated insets in portrait and landscape, verify the
content rectangle, full-resolution and pixel-grid script viewport insets, and
full-bleed world area, and activate a button inside the safe area. The arm64
Android player builds with content rectangle forwarding, and synthetic
portrait and landscape rectangles pass conversion checks. Physical device
insets and native HUD layout remain open.

The `m1_4_ios_safe_area_viewport` case installs an engine-owned development
bundle on a booted iPhone Simulator, presents two frames and checks that the
reported viewport has positive top and bottom insets within its dimensions.
The simulator verifies the UIKit-to-runtime path; physical devices remain open.
The native HUD geometry core covers a safe-area container beside a full-viewport
sibling, percentage or pixel offsets, portrait and landscape reflow, hit
regions and rejection of invalid or nested safe areas. The native parser reads
the authored markup subset in all engine-owned sample HUDs, retains text and
stylesheet content, and rejects unsupported elements, attributes, undeclared
actions and nested safe areas. The installed iOS case checks reported
rectangles and the declared button action from an authored HUD. It also samples
the GPU output of the same scene and overlay passes, verifying blue full-screen,
green inset and red button regions. Those colors now come from simple class and
tag stylesheet rules; the native parser applies these rules before inline
styles and compiles them once per HUD document. The same installed test injects
a down/up pair through the player's pointer queue and checks that the button's
declared action reaches scene state. A native unit case checks cancellation,
release outside, world-pointer forwarding and per-pointer capture. Android
builds with the same HUD parser, drawing path and touch router. Media queries,
complex selectors, flow and flex layout, nested text, image drawing, richer
controls and physical touch input remain open.

The `m1_4_native_capture_hud_text` GPU case first failed because adding text
to an authored button did not change the offscreen PNG. The native compositor
now rasterizes direct text with the bundled Noto Sans face into retained glyph
masks and draws those over the HUD boxes. The case passes on Metal, and a
synthetic capture was inspected for readable white button text. The installed
iOS safe-area case passes with the text label present; its box-color sample is
taken outside glyph coverage. `tools/build-ios` and `tools/build-android`
compile the font path, and their package notices include the font's OFL text.
Wrapping, clipping, nested styled text, international font fallback and
full browser-canvas UI remain open.

The `m1_4_canvas_hud` packaged web case first failed because the HUD still
populated the visible DOM. A HUD limited to the implemented box and text subset now
uses the Rust layout, overlay and pointer router inside the WebAssembly player.
Chrome WebGPU and WebGL2 screenshots showed the blue full viewport, green inset
panel and red button on the canvas with an empty DOM HUD; clicking the canvas
button entered the next scene. A follow-up regression first found the button
too small and displaced at 2× density. The shared layout now scales pixel
lengths and font sizes to the physical drawing buffer; the packaged case passes
the same visible pixel and action checks at 1× and 2× on both backends. The
installed iOS case checks the button rectangle against the window scale, and
the required `web` lane passed after the display-scale change. The full
packaged `web` suite passed before the display-scale change, including
the existing rich HUDs, localization, streaming, save recovery and
live preview checks. Browser CSS grid/flex, media queries, bindings, images,
virtual controls and pixel-grid HUDs still use the DOM path and are not covered
by the canvas parity claim.
The same packaged case failed again after its colors and button layout moved
to simple tag/class stylesheet rules: the visible HUD had three DOM children.
The canvas selector now validates each stylesheet block before accepting it,
rejecting unsupported selectors and declarations. The case passes on WebGPU
and WebGL2 at 1× and 2× density with only the engine canvas visible. The
required `web` lane and `tools/check` passed after this change.

The `m1_4_pixel_canvas_hud` packaged case initially failed because the HUD
used visible DOM children. The browser now renders the low-resolution world to
an intermediate texture, presents it in the full-size canvas with nearest
sampling, and draws the shared HUD above it at display resolution. Packaged
WebGPU and WebGL2 cases at 1× and 2× check a visible world color outside the
safe panel, the panel and button pixels, the physical canvas size, a resized
letterbox, and a button-triggered scene change. The required `web` lane and
`tools/check` passed. Native pixel-grid presentation and richer CSS remain
outside this parity check.

The `m1_4_pixel_capture_hud` GPU case first returned a `320×180` PNG for a
`1280×720` surface. Capture now nearest-presents the pixel-grid world into the
physical viewport before drawing the supported HUD. The Metal case passes with
the full PNG dimensions, a red HUD pixel and a cyan world pixel on the same
scanline. A GPU adapter remains required for this capture path.
The `gpu` and `web` lanes, `tools/build-web` and `tools/check` passed after the
shared presenter move.

The installed `m1_4_ios_pixel_grid_hud` case first sampled cyan world color at
the display origin, where a letterbox should be black. Native windows and
their GPU smoke captures now reuse the same low-resolution world presentation
before drawing the supported HUD at physical size. The installed iOS Simulator
case passes with a black origin, cyan center world sample, red safe-area button
and script action. An Android arm64 build verifies the shared native path
compiles there; physical mobile input and insets still need device checks.
The installed `native-ios-sim` lane, `tools/build-ios`, `tools/build-android`
and `tools/check` passed after the change.

The `m1_4_canvas_state_hud` packaged case first showed four visible DOM HUD
children. Positioned `data-bind` and `data-visible` nodes now resolve scene
state in the shared Rust layout. Chrome WebGPU and WebGL2 at 1× and 2× show a
bound label changing on the canvas and a hidden button disappearing from draw
and hit testing. The `m1_4_capture_bound_hud` Metal case checks that two bound
values change capture pixels and a false visibility value reveals the blue
background beneath the button. Dynamic state on richer flow and nested-text
HUDs still uses the browser DOM path.
The installed iOS pixel-grid case now also hides its action button after an
injected tap and confirms that it leaves the reported HUD layout and GPU
samples. `tools/build-ios`, `tools/build-android`, `tools/build-web`, the
required `web` and `gpu` lanes, and `tools/check` passed.

The `m1_4_canvas_localized_hud` packaged case first rendered four visible DOM
children. The shared layout now resolves positioned `data-l10n` leaves from
the selected catalog and its fallback. WebGPU and WebGL2 at 1× and 2× render
the selected label on the canvas while the missing translated control label
uses the fallback. The Metal `m1_4_capture_localized_hud` case matches a
localized default-catalog label against the same literal text pixel for pixel.
Canvas selection rejects right-to-left, missing-font, combining or overlong
catalog text. The `m1_4_live_localized_hud` preview case first kept stale DOM
text after a catalog edit. It now checks canvas and DOM updates, both
transitions, and removal of the selected locale and of the catalog on WebGPU
and WebGL2 at 2×. For this change the iOS Simulator, Android and macOS players
were built but not run. Web canvas shaping, font fallback and locale buttons remain open.

The iOS surface now converts screen-positioned window geometry through the
same bounded content-rectangle rule as Android. Synthetic portrait and
landscape cases cover offsets, negative origins and oversized content. The
iOS target builds with this conversion, and the installed simulator safe-area
and checkpoint cases passed after the change. Physical-device rotation and
system-bar changes remain unverified.

On 2026-12-22, an engine-owned sample exported for the iOS Simulator installed
and launched on an iPhone 17 Pro simulator running iOS 26.5. A 1206 × 2622
screen capture showed the scene presented. The initial export failed to install
because its `Resources` directory prevented bundle discovery. Moving cooked
files to the app root and resolving them there fixed installation. That capture
checks simulator startup and presentation; separate installed checkpoint tests
are described below. Input, audio, device lifecycle and physical hardware
remain unverified.

`tools/build-ios`, the `native-ios` acceptance lane, `simctl install`,
`simctl launch`, and `simctl io screenshot` passed after the fix. The same
change set passed `tools/check`, `tools/build-web`, `tools/build-android`, the
`native-android` acceptance lane and the full local native lane. No Android
device was attached for playback. A headless Android emulator booted but ADB
remained unauthorized, so the APK was not installed there.

The opt-in `native-ios-sim` lane installs a unique synthetic app on the booted
simulator. Its first two-tick launch saves value 2 in SQLite, and a fresh
launch restores it and saves value 4. A second export with the same save ID
installs over the first; its game script migrates the saved payload from
version one to two and advances to values 6 and 8 across two launches. After
changing the installed storage record to an unsupported version, a further
launch reports a newer checkpoint and leaves the record unchanged. The lane
uninstalls its app. Simulator can relocate the data container on reinstall,
so the test resolves its current path after the upgrade. Installed upgrades
on other targets remain unverified.

The distance-based mesh probe on Apple M3 Max Metal keeps 256 actors in one
draw and reduces submitted triangles from 3,072 to 256 at the farther
position. Returning to the nearer position restores 3,072 triangles. The
[packaged browser probe](../tools/test-lod.mjs) verifies both geometry colors
and draw counts as its camera moves from two detailed meshes through a
mixed batch to two coarse meshes, then returns. It checks that both meshes
stay resident and that pose storage stays at one transform per actor.

The Instance Grid headless profile records two live HUD cues at peak in an
eight-slot pool and zero overflows across 90 measured frames after five
warmup frames. The acceptance case also fills a single-slot pool across two
replay loops. It observes two measured rejections, ignores the warmup
rejection, and verifies that expired cues release the slot. See the
[profiling acceptance test](../tools/acceptance/test_workloads.py).

The [animation fixture](../fixtures/animation/bend.json) exercises joint
inheritance, suspension and clip looping. The [packaged browser test](../tools/test-animation.mjs)
tracks the colored tip through deformation and checks that the fixed base
stays in place. It then blends to a second clip and checks an intermediate pose,
the held end pose and that the held pose performs no skin upload. The
[blend replay](../fixtures/animation/lean.json) checks clip ticks and weights
through suspension. Acceptance cases cover interrupted blends, two entities on
one skeleton, rejected selections and foot contacts per clip. The blend passed in
Chrome on WebGL2 on Linux. On macOS 27.2.1 with an Apple M3 Max, the packaged
browser test passed on Chrome WebGPU (`BrowserWebGpu`) and WebGL2 (`Gl`) after
building the web player from the local engine revision. The browser test also
checks the vertex upload size and confirms that
redrawing an unchanged pose performs no skin upload. Native unit coverage
checks bind pose, quaternion interpolation, hierarchy and weighted vertices.
An Apple M3 Max Metal release profile of the same scene at 1280 × 720
recorded 432 peak skin upload bytes, four triangles, and GPU render-pass
timestamps for all 30 measured frames after five warmup frames. The fixture
checks the rendering path and upload counter at small scale.

The [spatial audio replay](../fixtures/contracts/spatial.json) exercises a
streamed, original synthesized PCM test tone. It checks its fixed-tick expiry
and suspension cleanup. Native tests measure the actual mixed channels and
verify that invalid WAV data leaves the session and leases unchanged. The
[browser probe](../tools/test-spatial.mjs) checks on-demand fetching, mono
playback, pan and gain changes during listener movement, and disconnection
when the voice completes on Chrome WebGPU and WebGL2.

The `native-macos` acceptance lane exports a synthetic project and runs its
packaged player with `--probe-ticks 3 --probe-audio`. The PCM peaks are nonzero
in both channels and stronger on the right for a cue to the listener's right.
Mixer and device-command tests check listener updates, spatial voice retirement
and decoded-byte release without removing ordinary cues. The macOS, Android
arm64 and iOS Simulator release hosts build with the shared native submission
path. This probe renders PCM without a physical output device; speaker playback
and device queue latency remain unverified.

The [physics checkpoint tests](../crates/runtime/tests/contracts.rs) restore
a 2D world while its sensor-entry event is pending. Subsequent snapshots
match an uninterrupted replay through the transition and 3D landing. The
quick lane also restores a 3D world partway through a fall after an impulse
and checks the final pose and velocity after landing. Invalid checkpoints,
including a mismatched layout and an out-of-range tick, leave the current
session intact.
The [packaged physics probe](../tools/test-physics.mjs) saves through the
browser UI, reloads from IndexedDB at physics tick four, passes through the
sensor once, and reaches the 3D contact on Chrome WebGPU and WebGL2.

The 3D landing scene uses a two-triangle floor and the ball falls under gravity
from scene entry. The packaged replay matches the native snapshot on both
Chrome backends. A Rust probe uses a translated and rotated single triangle
to check ray hits on both faces, a miss inside the mesh bounds where no
triangle exists, and grounded character motion. The CLI regression rejects
out-of-range indices, degenerate faces, empty meshes, and meshes attached to
dynamic, kinematic, or sensor bodies.

The [Signal Vault route](../fixtures/signal-vault/tests/escape.json) checks 32
assertions, including a rejected out-of-order pickup, collision while the gate
rises, cleared targeting and passage at the end of the lift, and a reset after
completion. The [packaged browser probe](../tools/test-signal-vault.mjs) checks
the full route with real input, portrait focus feedback and a sampled view of
the closed and open gate. Runtime invariants check activation across reload,
reactivation, and rollback when a patch also contains an invalid ID.

The [Pocket Arcade browser test](../tools/test-arcade.mjs) passed in Chrome on
macOS on both WebGPU and WebGL2. It upgraded a seeded v1 checkpoint before
gameplay, preserved the record while clearing and retrying stages, and
restored all nine clears after reload. That was before the arcade moved into
the gallery. The games now have levels. In Chrome on Linux the test plays the
whole of Cloudstep and the first tower of Sky Steps, visits the other seven games
and restores the progress after reload, on WebGPU and WebGL2. The pixel grid
was compared on WebGL2 only there. The nine replays clear every level natively. The quick lane verifies migration
idempotence and rejects newer versions and invalid stage IDs.

The [Pocket Orchard sample](../samples/gallery/game/pocket-orchard/README.md) runs six controlled-calendar replays for growth and orders, a full game up to the fair, capped offline growth, fake provider results, clock rollback, and v1 save migration. Its browser test restores a legacy checkpoint, advances time without waiting, picks a tree with a mouse click, persists a sale across reload, checks that a tree holds three fruits after a long absence, and rejects cancelled, failed, unavailable, unsolicited, and duplicate rewards. The probe runs against exported WebGPU and WebGL2 builds and is included in CI. This verifies save and progression behavior; it does not measure sustained physical-device performance.

The [Target Run sample](../samples/gallery/game/target-run/README.md) has four
headless scenarios. The five-wave [round](../samples/gallery/game/target-run/tests/round.json)
checks 46 hits on 36 monsters, combo increases, scoring on the third hit
of a brute, three stars and the best-score checkpoint. On macOS at
`cc271e8` with local changes, `python3 tools/test-parity.py samples/gallery
--scenario round` passed all 80 assertions and compared 95 snapshots on
each Chrome backend with the native preview. The other routes
check wood, bullseye and owl hits, pause and retry, and versioned best-score restore.
The [browser probe](../tools/test-target-run.mjs) uses mouse clicks, hits a
moving monster, pauses and restores a stored best score on WebGPU and WebGL2.

The [Instance Grid profile](../fixtures/instance-grid/report.md) ran 300 measured release frames after 30 warmups at 1280 × 720 on Apple M3 Max/Metal, with positive GPU intervals on all frames. It recorded 256 instances in two main-view mesh draws, 5,120 changed-transform upload bytes per frame, and 7,732 GPU asset bytes. The [browser counter probe](../tools/test-instance-grid.mjs) also verified zero uploads for a frozen workload and 240-instance compaction on WebGPU and WebGL2. This is a desktop smoke workload, not a mobile performance or sustained thermal result.

On 2026-12-16, `tools/check` passed formatting, the permissive Cargo license allow-list (211 active packages), Clippy with warnings denied, 11 CLI unit tests, 15 runtime contract tests, CLI build, and the generic stdio MCP contract. The MCP contract covers the project guide and indexed scene, prefab, asset and replay discovery; scene and prefab field edits; source reads and edits; preview/reload; revision conflicts; invalid-source recovery; replay; and profiling. The project-workspace test confirms `.rgine/` creates ignored `cache`, `builds`, `captures`, `logs`, `profiles`, `temp`, and `transactions` directories while preserving existing ignore rules. The itch HTML5 export produced and validated an 18-file contract ZIP with root `index.html` and 10,179,631 expanded bytes. Browser automation on the extracted ZIP passed on WebGPU and WebGL2 for rendering, keyboard, audio, touch, reflow, and save behavior. `python3 tools/test-codex-host.py` passed through Codex app-server discovery, edit/reload, replay, CPU profile, requested render profile with graceful no-adapter reporting, asynchronous profile cancellation/completion, and release itch export/manifest reading. It was rerun after stream-index metadata changes. The sandboxed run covered no-adapter behavior. A [second run with Metal access](#codex-gpu-profiling) covered direct and queued GPU timings. No upload to an itch.io draft has been performed. Hosted CI and mobile and desktop export readiness also remain unverified. Cargo reports a non-fatal future-compatibility warning from `block` 0.1.6.

### macOS and WebGPU run of 2026-12-23

A separate Codex run checked commit `2b99357` on an Apple M3 Max. No replay was recorded again and no code changed. Its report lists these results:

- `tools/check` passed, with 36 native replays and 402 assertions.
- The macOS player and four web players built: default, 2D physics, 3D physics and both.
- The web suite passed in Chrome on WebGPU and WebGL2. It includes the 16 gallery replays, the playable Sunwake and Instance Grid tests and the live preview.

Earlier WebGPU failures of the gallery and the live preview came from a host without a GPU and did not occur there. The run does not cover later commits, such as animation blending. On Linux, `tools/check` passed on `06e0abd` with 37 replays and 421 assertions.

## Audio cue variation

The standalone audio cue case replays eight occurrences from two streamed
WAV assets. It checks clip selection, volume and pitch bounds, the selected
asset lease, a different seed, unchanged single-clip playback, and rejection
of missing scene declarations and reversed pitch ranges. The native replay
from cooked web assets returns the same clip and mix as the authored replay.
The native PCM test checks that doubling pitch halves a four-sample clip's
duration and that the configured gain scales its output.

A local development HTML5 ZIP passed package validation with both recordings
and the updated Web Audio host. The [packaged browser probe](../tools/test-audio-variation.mjs)
now passes on Chrome WebGPU and WebGL2. It compares eight Web Audio buffer
starts with the seeded native replay's chosen recording, gain and pitch,
checks that both streamed WAV assets play, and rejects duplicate playback
when the same frame is drawn again. Native device output remains a separate
acceptance gate.

## Named build profiles

The CLI acceptance case exports a named static web and itch.io ZIP pair,
checks that hardening applies only to the ZIP, and reads build profile
provenance from both package indexes. It builds a selected target, then
rejects an unselected target, invalid options and an unpinned release.
A package-size failure during the second export leaves the published build
list unchanged.

A local profile also published a macOS application and an itch.io ZIP in
one build. The bundled macOS executable advanced three ticks from a separate
working directory, and the ZIP passed the HTML5 package checks.

The MCP job test discovers the same project-owned settings, queues a
revision-pinned target and checks the immutable artifact manifest. An
identical request keeps its job ID after a source edit. A new request for
the stale revision fails before publication.

## Desktop build manager

The catalog case builds and discovers both web formats, ignores in-progress
and incomplete builds, and reports when sources have changed since export.
The localhost HTTP case serves both formats, delivers WebAssembly with the
correct MIME type, and rejects parent paths and foreign hosts. The macOS Tk
smoke test opened a project using the window controls, built its profile,
selected the resulting artifact and launched the packaged native player.
Windows and Linux window and native launch checks remain open.

## Blender and FBX model cooking

Blender 5.0.1 on macOS converted the original test meshes from both FBX
and Blender source files. Independent cold cooks produced byte-identical
GLBs and the same runtime bundle digest. The export verified transformed
runtime geometry and contained neither original source nor authoring settings.

Editing a declared dependency changed the relevant conversion key.
Preview retained its last good mesh after a corrupt Blender file and
published a new mesh when the source was repaired and its geometry moved.
The local WebKit test removed both original model files after export and
rendered the 24 packaged triangles on WebGL2 and WebGPU. It served only the
packaged runtime files.

## Sprite transforms and atlases

On an Apple silicon Mac with local changes over `cc271e8`, the debug CLI
and the development package built with the optimized Wasm host ran the
[three sprite probes](../tools/acceptance/test_sprites.py). The first replay
originally stopped at an unknown `sprite_filter` in the manifest.

- `python3 tools/test-next.py m2_33_sprite_contract` mixes old rectangles
  and maps, checks a separate view function, and replays after cooking all
  sheets down to one pixel. It rejects out-of-bounds sources, duplicate and
  undeclared sheets, invalid fields and an 87-byte GPU limit for 88 bytes
  of textures. A separate stdio MCP check read both schemas, rejected a
  reload with opacity 1.5, kept the previous tick, revision and sprites,
  then applied opacity 0.25 at the same tick.
- `python3 tools/test-next.py m2_33_sprite_capture` checks one 1280 × 720
  Metal capture. It samples an asymmetric four-colour pattern after a pivot
  rotation, unequal scales and both flips. Overlap pixels check draw order,
  tint and opacity across sheets. A black-to-white ramp checks interpolation.
- After `tools/build-web`, `python3 tools/test-next.py m2_33_sprite_package`
  serves the package locally. Both backends compare the entry and two step
  snapshots to the native MCP preview. Chrome WebGPU and WebGL2 each present two
  160 × 120 frames from an 80 × 60 grid. Six sprites on three sheets
  produce four draw calls. The [browser probe](../tools/test-sprites.mjs)
  checks the colours, a one-pixel camera move and uniform 2 × 2 blocks.

On both Chrome backends a live 320 × 240 preview showed a replacement PNG
on the second sheet. An invalid opacity opened the error window. A corrected
script changed the tint and closed the window while keeping the replacement
sheet. The existing `jump` replay matched the native preview at all seven
snapshots per backend. The live Two Views check also returned to the same
GPU payload and render-target byte counts after repeated scene switches.

The quick suite passed 54 acceptance tests and 47 authored routes with
602 assertions. The GPU and web acceptance lanes passed 12 and 20 tests
respectively, including their controls. The 28 offscreen renderer tests
also passed on Metal. These are correctness checks without warmup or
timing samples. Vertex
storage now includes four bytes of colour per vertex, increasing the upload
from 96 to 120 bytes per changed quad, including tiles and particles.
Other native backends, physical mobile devices and hosted itch.io remain
untested for this change.

## 2D lighting

The authoring case installs a radial light in a revisioned batch, checks the
cooked scene, and rejects invalid light values and tilemap-space lights without
a map. The Metal pixel test verifies the point of strongest light moves with
the tilemap, an unlit foreground stays white over a lit background, and a
sprite beyond the light's range receives ambient illumination.

Local WebKit runs submitted the mixed lit and unlit geometry on WebGL2 and
WebGPU. An unchanged tile and sprite batch uploaded zero vertex bytes.
Run the native pixel check with
`tools/cargo test --locked -p rgine-render radial_light_moves -- --ignored`.

## Point and spot lights

The revisioned authoring case adds a point light and a spotlight, reopens
the cooked scene, and rejects invalid range, cone, direction, and light
count. On Apple M3 Max with Metal, the offscreen pixel test observed red
diffuse light inside the point light's range and black pixels beyond it.
The spotlight lit the PBR test surface blue inside its cone and left
pixels outside the cone black. Run the test with
`tools/cargo test --locked -p rgine-render point_range_and_spot_cone -- --ignored`.

Packaged WebKit runs on WebGL2 and WebGPU submitted the lit test mesh.
A separate Metal capture exercised the existing directional shadow and
planar reflection paths. Browser pixel comparisons and the cost of scenes
with many lights remain open.

## Layered tilemaps

The replay acceptance case edits cells on both sides of the map origin,
checks per-chunk revisions and repeated edits, compares authored and cooked
snapshots, and rejects out-of-range tiles and undeclared chunks. It also
installs a map and atlas through a revision-checked authoring batch.

A local Metal capture verified foreground and background pixel colors
where tiles overlap a sprite. Packaged tests in local WebKit on WebGL2 and
WebGPU submitted three visible tiles and skipped the distant chunk. Erasing
the foreground tile left two tiles and one sprite. The updated batch
uploaded 288 bytes, and the next unchanged draw uploaded zero.

## CPU particles

The CPU replay checks bounded occupancy, overflow and reuse after expiration,
suspension, seeded motion and invalid bursts. The replay uses both the source
project and its web-cooked bundle. Run
`python3 tools/test-next.py m2_12_cpu_particles`.

The offscreen debug probe on arm64 macOS 27.2.1 used Metal at 160 by 120
pixels. It verified lit and unlit particle colors over script sprites,
foreground tiles over particles, and restoration of the original pixels
after expiry. Run `tools/cargo test --locked -p rgine-render
cpu_particles_draw_between_sprites_and_foreground_tiles -- --ignored`.

The 160 by 120 packaged development probe used a release Wasm host, built
from the tilemap and lighting baseline with the particle changes, and Chrome
159.0.8154.113 on the
same macOS host. It verified those pixels on WebGPU and WebGL2, four added
triangles for two particles, a stable tile count and zero vertex upload on
the unchanged idle frame. Run `tools/build-web` and
`python3 tools/test-next.py m2_12_cpu_particle_rendering`. The probes check
frame output and upload counters.

On 2026-12-23 a release CLI on a shared cloud host (Intel Xeon at 2.30 GHz,
Linux x86-64) measured the particle step with a full pool. One emitter
replaced a sixteenth of the pool on every tick. Each of three runs took 4,000
samples after a warmup of 120 ticks.

| Live particles | Median (µs) | p95 (µs) |
| --- | --- | --- |
| 256 | 0.6 to 0.7 | 0.7 to 0.8 |
| 1,024 | 2.0 to 2.4 | 2.1 to 2.8 |
| 4,096 | 7.6 to 11.0 | 7.8 to 16.3 |

These times cover the CPU update only. The cost of drawing particles and
times on other devices remain unmeasured.

## Screen-space mesh LOD

The Metal acceptance case keeps the object at the same distance while
changing its mesh size and the camera field of view. It submits one
triangle for the small projected bounds, two for the large bounds, and one
when a wider field of view makes the large mesh smaller on screen. The
packaged WebKit probe submits two, one, then two triangles as the viewport
aspect changes and returns to its original size on WebGL2 and WebGPU.
Renderer unit tests verify hysteresis and near-plane fallback.

## Terrain foot placement

The standalone replay covers two actors sharing a rig over a fixed box and
a triangle mesh, a sensor above the surface, an unreachable drop, a missed
probe, clip-timed contact weights, and disabled IK. It checks that the
solved legs retain both segment lengths and that cooked replay matches source
replay.

Metal captures on Apple M3 Max showed the enabled feet landing on separate
step heights. The WebKit probe on WebGL2 and WebGPU placed the same feet at
world Y 0.29 and 0.55. Each browser uploaded 1,512 bytes of skinned vertices
for the posed mesh and zero bytes on an unchanged draw.

## Rebindable controls

The package case verifies both authored and engine defaults and rejects
duplicate key assignments and invalid controller button indices.

`InputMapper` unit tests cover presses between two ticks, repeats after a loss
of focus, analog triggers, sticks, raw joysticks, both join modes,
reconnection in another order, conflicts, both remapping styles, preference
round trips, records from the earlier format, prompts and menu navigation.
Native menu tests change a key, save it to SQLite, restore it, and check the
layout on phone and tablet sizes. Pointer order, limits and invalid player
input are runtime contracts.

`tools/test-players.mjs` plays the packaged `fixtures/players` project in
Chrome with two synthetic controllers and the keyboard. It passed on WebGL2.
The host had no WebGPU adapter that could present a canvas, so WebGPU ran the
replays of this project only.
Each device moves its own box, the second controller opens the menu and the
first one uses it. The test also reconnects a controller, sends six touch
events in one frame, remaps a key, a mouse button, an axis and a controller
button, and reads the changes back after a page reload. The packaged Linux
player runs the same project with scripted controllers.

Every replay from before this format passed with its recorded input and
expectations, except `fixtures/contracts/reflow.json`. Its `pointer` field
became a `pointers` list and its expectations did not change.

Physical controllers and joysticks were not tested on any platform.

## Match state and view

`two_screens_of_one_match_reach_the_same_shared_state` runs the
[arena fixture](../fixtures/players/arena.rhai) in two sessions for 240 ticks.
Both receive the same player input. One session has a shared landscape screen.
The other has a portrait screen that follows player 2, another locale and
clock, its own taps and a rotation during the match. The shared state is equal
after every tick, while the cameras and view maps differ. The comparison also
detects one extra tick.

`view_keeps_screen_values_out_of_shared_state` covers each screen value that
`update` may not read, results that belong to the other function, changes to
the copied state, and a failed `view` that leaves the tick uncommitted.

The `wide` and `tall` replays play the same match on two screens in the native
player and in the browser. The packaged browser test on WebGL2 opens the match
in a second locale and reads its HUD.

## Console boundary

Run `tools/cargo test --locked -p rgine-host --no-default-features`. The [mock console](../crates/host/tests/console.rs) is a separate crate target, so it can only use public interfaces. It has its own clock and keeps pictures, sound and saves in memory. The tests cover:

- a controller press, a touch on a HUD button, audible sound, a save on suspend before the next event, resume, and a restored save in a second run
- a script error and a lost renderer, with the error window operated by a controller through continue, copy and restart, in development and release
- play without sound or storage, with a visible notice
- a console whose graphics cannot start, which reports through the system instead

`python3 tools/test-next.py m2_29_console_host_has_no_desktop_dependencies` checks the dependency list for every target. It rejects window, GPU, audio device, controller, database and system binding libraries.

## Development scene inspector

The runtime test moves a parent and follows the resulting child position,
verifies targeting and built-in collision, and checks that a scene change
discards the edits. The package test checks explicit opt-in, named profile
options, release rejection, disabled browser saves, and the absence of the
inspector module and bindings in ordinary exports.

The local WebKit probe opened a standalone development package on WebGL2 and
WebGPU. In both backends, moving the parent shifted the child's inspected
world X from 0 to 4. Disabling and resetting the child changed the main mesh
draw count from one to zero and back to one. This verifies the render
submission path. Pixel-level comparison remains open.

Runtime tests edit Rapier bodies in 2D and 3D scenes. A ball rests on a floor
and falls after the floor is disabled or lowered. A moved ball starts from
rest and lands again. A character moved into a trigger raises one event and
keeps its script commands. Reset restores the authored pose, and invalid
coordinates are rejected. The [packaged inspector probe](../tools/test-inspector.mjs)
repeats these edits through the sidebar on Chrome WebGPU and WebGL2. The local
run used SwiftShader on Linux.

## Android device inspection

With Android Platform Tools available, run `rgine android-device` to list
attached devices and running emulators. Use `rgine android-device --package
org.example.game --serial emulator-5554` for an already running app. Omit the
serial when there is one authorized device. Set `RGINE_ADB` to select a
different local ADB executable. The report includes recent PID-filtered logs,
CPU snapshots, memory details, and available Android UI frame statistics.
Engine GPU execution times and native surface frame pacing require separate
instrumentation. Use a physical device for release performance budgets.
[ADB](https://developer.android.com/tools/adb) · [Logcat](https://developer.android.com/tools/logcat) · [dumpsys](https://developer.android.com/tools/dumpsys).

## Failure handling and logs

Milestones M2.20 and M2.25 are complete. The code for M2.21 to M2.24 is written, and those items stay open only for the runs listed below. The contract is in [Failure handling](architecture.md#failure-handling).

### Where the code is

| Part | Files |
| --- | --- |
| Error codes, reports, panic hook and stack addresses | `crates/runtime/src/failure.rs` |
| Script errors, `print` output and line maps | `crates/runtime/src/script.rs`, `crates/runtime/src/log.rs` |
| Browser window | `web/errors.js`, `web/player.js` |
| Native window, log file and crash notice | `crates/host/src/native_failure.rs`, `crates/host/src/native_host.rs` |
| System dialog and clipboard | `crates/render/src/native_system.rs` |
| Symbol archives and `rgine explain-error` | `crates/rgine/src/symbols.rs`, `tools/strip-wasm.py` and the `tools/build-*` scripts |
| Logging cost | `rgine profile --logs` in `crates/rgine/src/profile.rs`, `crates/runtime/tests/logging.rs` |
| Failure probes | `fixtures/failures` |

### What has run

| Check | Browser | Linux | macOS | Windows, iOS, Android |
| --- | --- | --- | --- | --- |
| Script error opens the window, copies and logs | Yes | Yes | Yes | No |
| Play resumes and repeats are counted | Yes | Yes | Yes | No |
| Failure on every tick, missing asset and full pool | Yes | Yes | No | No |
| Restart loads the last save | Yes | Yes | No | No |
| Panic opens the window | Yes | Yes | Yes | No |
| Restart after a panic | Yes | Yes | No | No |
| Notice after a killed process | Not applicable | Yes | Yes | No |
| System dialog when the renderer fails | Not applicable | Yes | Yes | No |
| Release error lookup | Yes | Yes | Automated | No |

On 2026-12-23 the web and Linux tests passed on commit `48ecb12`. The macOS keyboard run used a development and a release profile on macOS 27.2 (arm64), built from `b3c7032` plus two fixes that `48ecb12` also contains. The macOS symbol lookup now runs in the `native-macos` acceptance lane. It exports stripped players with separate symbol archives, provokes a script error on scene entry and a panic on the first frame, then resolves the authored script function and line and Rust stack from their logs. It also rejects a wrong or missing build ID. No keyboard automation or Accessibility permission is required. The Windows, iOS and Android players only pass Clippy for their targets.

### Run it again

```sh
tools/build-web && node tools/test-errors.mjs
tools/build-linux
python3 tools/test-next.py m2_21_linux_development_errors
python3 tools/test-next.py m2_22_linux_release_errors
python3 tools/test-next.py m2_24_linux_error_lookup
```

The Linux cases need `Xvfb` and `xdotool`. Run them without other heavy work, because the player can miss the first key on a busy host and the case then stops at "no checkpoint".

macOS blocks scripted keys and screen captures without a permission, so its window needs a person. Give the player its own home folder to keep test saves and logs apart:

```sh
tools/build-macos
target/debug/rgine --project fixtures/failures export --development --target macos \
    --symbols target/kept --output target/probes.app
HOME="$PWD/target/probe-home" target/probes.app/Contents/MacOS/rgine-player
```

| Key in the game | Effect |
| --- | --- |
| 1 | Script error once |
| 2 | Script error on every tick |
| 3 | Missing property |
| 4 | Play `tone.wav`. Delete its file from the package first to test a missing asset |
| 5 | Full particle pool |
| 6 | Save a checkpoint |
| 7 | Print a line |

In the window Enter continues, R restarts, C copies and Q quits. `RGINE_PANIC_TICK=30` makes the player panic at tick 30. Quitting after an error returns 1 in development and 0 in release.

### What is left

The checklist lists the [pending runs](checklist.md#pending-runs-for-finished-code) for each device.

Release exports need the player symbols, so rebuild the players with the `tools/build-*` scripts after updating the engine. Keep each release's `symbols/<build ID>/` folder outside version control and do not publish it.

## Native macOS package

The macOS acceptance case inspects the app's property list and resources.
It runs the bundled executable for three ticks from a different working
directory, then removes a required payload and checks the startup error.
The local window smoke test ran the exported high-resolution scene for 12
presented Metal frames on an Apple M3 Max. The probe checks startup and
presentation. A gallery export opened through Finder on this Mac. Its original
bundle failed `codesign --verify --deep --strict` because the executable
signature did not seal the added resources. The exporter now signs the complete
staged bundle ad hoc, before publication and package-size accounting. The
`native-macos` acceptance case verifies the signature has no team ID and that
changing a packaged resource invalidates it. Developer ID signing and
notarization remain separate distribution gates.

## Linux desktop package

Cross-linked the ARM64 Linux player with its ALSA dependency and exported it
from a Mac against a disposable game project. Checks verified that the staged
ELF matched the input bytes, the executable permission and resource layout,
Linux-specific WAV cooking, notices, and budget rejection without publishing.
The exporter rejected a Mach-O player with the same filename. The Ubuntu
workflow is configured for isolated executable startup, a missing-resource
probe, and an Xvfb Vulkan presentation check. Those Linux runtime checks still
need a hosted run.

## Windows desktop package

Cross-linked an x86-64 Windows player and exported a development package on
macOS. The seven-file package passed checks for the PE executable, installed
layout, notices, and cooked resources. The exporter rejected a Mach-O file
named `rgine-player.exe` without publishing an output. The Windows CI lane
builds the host and runs its package and startup case. Windows startup and
presentation still need verification on a Windows runner.

## Compact exports and native protection

The required ZIP test checks repeatable output, removal of a synthetic source
comment, and an equivalent native replay from the packaged scripts. An MCP
contract checks that the export result and artifact manifest agree on the
packaged script bytes. A local native run replayed all 30 authored routes
against extracted hardened web content and passed 304 assertions. The
packaged browser startup, input, audio and save probes pass on WebGPU and
WebGL2 as recorded in the M2.11 checklist item.

On macOS 27.2.1 arm64, `tools/build-macos`, `tools/check` and the eight-case
`native-macos` acceptance lane passed. The new M2.11 case compared an ordinary
development app's readable Rhai with a hardened app's compact copy, checked
that the original script and line map were only in the external symbol archive,
and resolved a real packaged script error to its authored function and line.
The existing M2.24 case confirmed the packaged player has no DWARF or public
engine symbols, resolved a panic with the external debug image, and rejected a
wrong build ID. A hardened development app, ad hoc signed without a developer
account, opened through Finder; its exact player process owned one onscreen
window. Its script shrank from 997 to 722 bytes. A separate clean-pinned
release export, without `--harden`, compacted the same script by default,
passed strict ad hoc signature verification and played two ticks. A second
release app with a synthetic script failure resolved its authored function and
line through its external archive. The release packages held neither the
original script nor the debug image. `tools/build-ios` also produced an iOS
Simulator player without signing credentials. An explicitly hardened iOS
Simulator development export contained compact Rhai, with the original script
and player debug image outside its app. It was inspected as a package but not
installed or launched. Windows and Linux runtime checks, iOS installed
runtime, and Android implementation and device checks remain open.

The encrypted-media acceptance case verifies a static export and an extracted
itch.io ZIP. It checks that a second export has a fresh key, that the CLI
rejects changed payload bytes or the wrong key, and that the shipped loading
module can decrypt local media using Node Web Crypto. The module rejects
modified ciphertext and authenticated metadata. The MCP integration case
checks the protection report and encrypted archive contents.

## Scene import and reward callbacks

The migration lane verifies the Godot format-3 text adapter on a synthetic
scene. It checks plan and apply, local translations, parent references,
actionable reports, malformed input, repeatable output, re-import conflicts
and rollback of an interrupted scene registration.

The Unity adapter acceptance case exercises the CLI on a synthetic text
prefab. It checks local file ID and hierarchy mapping, deterministic
re-import, actionable component findings, asset GUID retention, and safe
rejection when the source or its sidecar changes after planning.

The Unreal interchange cases cover text glTF and binary GLB, selection of
the declared scene, translation from a matrix, malformed hierarchy and GLB
length rejection, and source ID retention across node reordering. They also
check Blueprint findings and that failed re-imports preserve the last scene.

The reward replay checks attempt correlation and filters early, late and
duplicate confirmations. The native session contract retries a confirmation
after a rejected tick and verifies a single credit. The exported browser
player also restores the fully committed balance and ignores a confirmation
from the previous session.

The `m2_3_fake_review_and_service_diagnostics` quick case requests a fake
review prompt, ignores a wrong attempt and a late duplicate, then delivers
acceptance and closure without granting a reward. It compares the authored
and cooked-web CLI snapshots, including provider availability, pending
attempts and ignored-callback diagnostics. MCP preview reads the same session
snapshot. The Pocket Orchard package exposes fake review controls and the last
callback diagnostic in its HUD. Its Chrome probe passed on WebGPU and WebGL2;
`tools/check` also passed. No platform SDK or account was used.

## Asset cooking and memory checks

The browser audio contract spies on decoded buffers and playback starts. Repeated rendering of a frame must not replay its sound event, and one cue decodes once before playback. The probe passes on Chrome WebGPU and WebGL2.

Run `tools/check` for the 100-cycle lease test, budget rejection, six target cook profiles, selective invalidation, corrupt cache recovery and MCP discovery. With a web host built, `python3 tools/test-cook.py` also compares ZIPs from a warmed cache and a fresh copy of the same fixture after removing its generated workspace. Both ZIPs matched byte for byte locally.

For an interactive check, use **F3** or `?stats=1` on the live preview. Every 30 frame intervals the panel shows FPS, p95 frame time, CPU time for simulation plus UI, CPU time for render submission, triangles, CPU residency and GPU asset bytes. WebGPU also reports render pass p95 when timestamp queries are supported. Each result counts positive, zero and missed intervals separately. Only positive intervals enter the percentile. Four asynchronous readback slots bound pending work. The renderer skips samples if all slots are busy. Results may arrive in the next window. Switching scenes, resizing, reloading or hiding the panel discards the old window. WebGL2 and devices without timestamp queries display an explicit unavailable status. Only the preview host serves the panel. Run `node tools/test-arcade.mjs http://127.0.0.1:8731` against the gallery preview to exercise the panel on WebGPU and WebGL2.

Run `node tools/profile-web.mjs EXTRACTED_DIRECTORY REPLAY.json [OUTPUT.json]` to measure an exported player in Chrome. Pass an unused output path in the project's ignored profiles directory. The [standalone report](../samples/gallery/game/sunwake/report.md) records the results for an extracted ZIP. The tool prefetches content, warms the starting view for 30 frames, advances one fixed tick per animation frame, checks replay assertions and drains outstanding queries. CPU times include the Wasm step and render submission respectively. The harness excludes network transfer, DOM UI, audio playback and save writes. Browser timer quantization and device load can affect short intervals.

On 2026-12-16, four cycles from the menu to Sky Steps and back on each browser backend returned to 917,600 and 75,228 active GPU asset bytes respectively with the current vertex layout. Renderer-owned fallback bindings are excluded. The menu previously used 5,767,264 bytes. Splitting the artwork by scene saved 84% of the menu's GPU payload. The menu and five 2D scene screenshots matched the previous PNGs byte for byte. The web cook reused all eight media variants on a warm run, and the development ZIP passed the package check and all nine Chrome routes. The earlier streaming build contained 45 files and measured 2,381,030 bytes compressed and 10,679,419 expanded. Two exports had identical SHA-256 digests. The extracted files matched the browser-tested static directory.

Run `node tools/test-stream.mjs EXTRACTED_GALLERY_DIRECTORY` against a gallery export. The Chrome probe compares requested content hashes with the startup inventory. When the arcade was its own project, the initial 16 files on WebGPU and WebGL2 accounted for 44,793 of 722,517 cooked game bytes. That defers about 94% of game content. The figures exclude the engine, player scripts, index, notices, and transport compression. They measure body sizes from the requested files and do not predict startup latency.

The same probe checks actual worker messages, transfer sizes and digests. It cancels a completed decode before scene activation and verifies the old scene stays playable and the worker is released. It also delays a request, cancels it and enters a different scene, then corrupts a response and retries it successfully. It checks reuse on restart and a fresh request after leaving and re-entering the course. A runtime test compares 100 cycles of deferred loading against the eager simulator, including failed digest verification, canceled staging, explicit retention and release. A separate test checks hot reload with stale bytes. The browser preview probe verifies that an inactive asset stays deferred, 22 scene parameter edits reuse the resident mesh, and changing that mesh causes exactly one new fetch and decode while preserving selection. It also checks that a scene without a sky retains its background when directional lighting changes.

## Project layout and generated files

On 2026-12-24, with `m2-35-project-tools` at `4de5bea6` plus uncommitted
scaffold, ignore-rule and documentation changes, `tools/check` passed 42 quick
acceptance cases and 40 authored routes. The layout cases cover project
creation, registered file moves and IDs, interrupted move recovery, and Git
warnings for an untracked and then tracked generated package. The migration
lane passed refresh after a move for Godot, Unity and Unreal text fixtures.
After `tools/build-web`, `m2_35_hud_images` passed packaged canvas, browser
and live HUD images on Chrome WebGPU and WebGL2.

`tools/build-macos` produced the arm64 native host on macOS 27.2.1. A
development export of the gallery in the recommended layout contained 104
files and 46,421,588 expanded bytes. `codesign --verify --deep --strict`
accepted the ad hoc signature. Its packaged player completed a two-tick probe
in the entry scene. Windows, iOS and Android gallery exports were not run here.

## View styles

On 2026-12-23 the renderer gained separate state for each [camera](architecture.md#view-styles). Captures of 29 scenes from the fixtures and samples, taken before and after the split with the same software Vulkan driver, are byte-identical. The nine Pocket Arcade stages also kept their exact pixels after the move into the gallery.

```sh
tools/cargo test --locked -p rgine-render --lib view:: -- --ignored
target/debug/rgine --project fixtures/views test --scenario two_views
node tools/test-views.mjs
```

- The GPU tests need a graphics adapter. One draws a pixel-perfect camera alone and then beside a realistic one, and compares its output. One puts pixel sprites over a realistic backdrop. One switches scenes 20 times and expects the starting asset and target bytes.
- The browser probe checks that each logical pixel of the map in [Two Views](../fixtures/views/README.md) covers an even 4 × 4 block while the main view uses the full 1280 × 720. It then switches styles repeatedly and compares the GPU counters. It passed on WebGL2 and WebGPU with software rendering.
- `tools/check`, the packaged Linux player cases and every web probe that has a WebGL2 mode passed after the change. The gallery was also played in the Linux player, switching between both scenes of Two Views and the arcade. Metal, Windows and mobile players were not run, nor WebGPU on a GPU.
- Moving the optional shaders into the package kept the 29 captures unchanged. `python3 tools/test-next.py m2_34_pixel_package_has_no_realistic_shaders` builds a pixel-perfect game of sprites and searches every file of its web package, including the player, for a line that identifies each shader. It finds none. Adding a realistic camera to the same scene brings the solid, outline and sky shaders. The release Linux player contains none of them either.
- WebGPU runs in a container without a GPU when Chrome starts with `--enable-unsafe-webgpu --use-webgpu-adapter=swiftshader --enable-features=Vulkan,UseSkiaRenderer --use-vulkan=swiftshader --use-angle=vulkan`. It draws slowly there, so the probes of views, players, Sunwake, streaming, the arcade, Verdant Walk and the preview ran with longer waits than in the repository. With them, every web probe that also has a WebGL2 mode passed on `BrowserWebGpu`. The web lane of acceptance cases passed there too. Its live catalog case failed once, when the preview read `game.toml` while the test was still writing it, and passed when repeated. The instance grid probe was not run on WebGPU.

Touch controls on 2026-12-24: `node tools/test-touch.mjs EXTRACTED_GALLERY_DIRECTORY`
opens seven gallery games on a simulated phone of 390 x 844 and 844 x 390. It checks
that every button is in reach, that the floating stick starts where the finger lands,
and that a second finger turns the camera at the same time. It passed on Chrome
WebGL2 with software rendering. Prism Rush, Ember Depths and Lantern Isles passed on
WebGPU with software rendering too. The Sunwake, arcade, Target Run, Verdant and orchard
probes passed on WebGL2. The native stick and camera drag pass host tests. WebGPU on a
GPU and physical phones were not run.

Mac follow-up on 2026-12-23 at `c269f93`, before the optional shaders moved
into the package: `tools/build-web`, `tools/build-macos`, and `tools/check` passed.
The `native-macos` lane passed 5 cases. The three ignored `view::` GPU tests
passed on the Apple M3 Max Metal adapter when run with graphics access.
`tools/test-views.mjs` and `tools/test-instance-grid.mjs` passed on Chrome
WebGPU and WebGL2; the packaged arcade browser probe also passed on both.
The full web lane passed gallery parity, orchard, arcade, streaming, and live
preview, then stopped in `tools/test-errors.mjs`: its old graphics-error text
did not match the camera size-limit diagnostic.

On 2026-12-24 at `e417c46`, the full web lane passed in 378 seconds on macOS
27.2.1 with Chrome 159, including the WebGPU and WebGL2 view probe. All four
ignored `view::` GPU tests passed on the Apple M3 Max Metal adapter. The Two
Views replay and pixel-only shader package acceptance case passed. The
`native-macos` acceptance lane also passed all seven cases after
`tools/build-macos` rebuilt the player for the current project schema; a first
run against a stale player had rejected the new memory budget field. The
native Pocket Arcade HUD layout gap was open at that commit and is closed by
[document layout](#native-document-layout). Windows and mobile
view runs remain open.

Chrome WebGPU opened Pocket Arcade from gallery key 7 and Two Views from key 8.
The macOS player opened both scenes from temporary direct-entry copies because
macOS denied synthetic keystrokes from the test process. Offscreen Metal and
Chrome captures at 1280 × 720 show the same Two Views world layout and sampled
colors; minor moving details differ because the browser had advanced ticks.
The Pocket Arcade world art is present on Metal, but its native HUD renders
the CSS grid text at the upper left instead of the browser's centered stage
menu, and the full-screen overlay darkens the background differently.
[Document layout](#native-document-layout) closes this gap. These temporary
captures stay under the project's ignored `.rgine/visual` directory.

`rgine profile --render` now draws a pixel-perfect scene at its logical resolution. Earlier versions drew it at 1280 × 720, so their GPU times are not comparable.

## Native document layout

The 14 sample HUDs were drawn by the native renderer and by Chrome at 1280 × 720, 390 × 844 at 2× density and 844 × 390, over black and with the bundled Noto Sans in both. No sample uses unsupported CSS. Boxes agree within 5 pixels except in two menus. Labels in Japanese are narrower natively, because the bundled fonts lack those characters. The gallery menu at 2× is 9 pixels shorter in total, because Chrome rounds the height of small text up. The remaining differences come from kerning.

On 2026-12-24 the captures of all sample and fixture scenes were also inspected on Linux with the lavapipe software adapter. Pocket Arcade now shows its centred stage grid. In the exported Linux player, clicks opened Pocket Arcade from the gallery menu and then Cargo Cove, the back button returned, and a narrow window switched to the portrait layout. macOS, Windows and mobile have not been run.

### Native languages and controls

On 2026-12-24 the native renderer and Chrome drew the Pocket Arcade menu in English, Arabic and Japanese at 1280 × 720, 844 × 390 and 390 × 844. Chrome used the same font files with the line height of native players. The layouts, joined letters and reading order were compared by eye, side by side, and agree. At 1280 × 720 the Arabic title starts and ends at the same pixel columns in both. A page with wrapped Arabic and Japanese, inline boxes, marks, letter spacing, numbers and brackets agreed as well, in both directions. Chrome sets some Japanese closing punctuation closer together, which native players do not do.

The Linux export of the gallery contains 142,140 bytes of Noto Sans Arabic and 5 KB of Noto Sans JP. In that player, driven by an X11 pointer on the lavapipe software adapter, a click on AR mirrored the menu, a restart kept Arabic, and a click on 日本語 selected Japanese. With the touch controls shown on the desktop, a drag on the stick moved the player of Cloudstep, and holding Gas drove the car of Pine Circuit. Both controls returned to their normal look on release. On the gallery of 0.1.6, the stick and the held Fire button of Ember Depths and the direction pad of Sunwake also worked there. Real touch screens, macOS, Windows and mobile have not been run.

## Gallery games

On 2026-12-24 the replays of the gallery and of the instance grid, light puzzle and view fixtures passed on Linux. They play Sunwake, a round of Target Run, Lantern Isles and Ember Depths from start to end. Browser probes ran in Chrome with WebGL2 on a software adapter. They cover the menu and its covers, saves across games, Sunwake, Target Run with real mouse clicks, Pocket Arcade, Pocket Orchard and Verdant Reach, and the three fixtures. The Target Run probe also checks that pausing frees the mouse and that **Resume** captures it again. A host unit test checks the same for native players.

`rgine profile --scenario escape` measured a median update of 1.4 ms and a p95 of 2.1 ms for Ember Depths, with a release CLI on the Linux cloud machine. WebGPU, macOS, Windows and mobile have not been run for these games.

## Object outlines

`tools/test-outline.mjs` draws the [outline fixture](../fixtures/outline/stage.rhai) in Chrome on WebGPU and WebGL2. It checks the line around a static box and a moving mesh, that the image returns to its first state when the highlight ends, and that the mask is allocated once. The ignored `outline::` tests of `rgine-render` check exact line positions for static, movable, skinned and cutout meshes, an entity half behind another, the default look, fill, view volumes, a pixel-perfect camera and two cameras. The runtime contract tests cover rejected lists and settings.

On 2026-12-23 these checks passed on Linux with the lavapipe software adapter, through Vulkan and through Chrome's WebGPU and WebGL2. They also passed at `353e96c` on macOS 27.2.1 with an Apple M3 Max, on Metal and in Chrome 159 on WebGPU and WebGL2. Windows and mobile have not been run.

## Game material shaders

The [materials fixture](../fixtures/materials/shaders/water.wgsl) draws two water surfaces with a shader that belongs to the project. It tints and turns the hue of the image behind each surface. The left surface repeats the `view_volumes` box of the second scene, so both scenes must show the same colours there.

- The ignored `materials::` tests of `rgine-render` compare the surface with the view volume, check that the copy changes no pixel, that only a visible reading surface allocates it, that alpha surfaces blend without it, and that a rejected shader is reported once and recovers after a reload.
- `tools/test-materials.mjs PACKAGE` repeats the colour and memory checks in Chrome on WebGPU and WebGL2. It then makes the browser reject the shader and checks the error window and that play continues.
- The `m3_7` acceptance cases check that a package contains only the shaders that its scenes use, and that validation, cooking and capture name the wrong line.

On 2026-12-24 these checks passed on Linux with the lavapipe software adapter, through Vulkan and through Chrome's WebGPU and WebGL2. The packaged Linux player drew the same colours, and with a rejected shader it reported the file and line and resumed. They also passed on macOS 27.2.1 with an Apple M3 Max, on Metal and in Chrome 159 on WebGPU and WebGL2. The macOS package was built but not opened. Windows and mobile have not been run.

The copy was measured on the same Mac with `rgine profile --render` at 1280 × 720, in three release runs of 600 frames each. The comparison used the same surfaces with a shader that does not read the scene:

| | With the copy | Without it |
| --- | --- | --- |
| GPU time of the render passes, median of each run | 0.070, 0.100 and 0.081 ms | 0.049 ms in all three |
| Render submission on the CPU, median of each run | 64 to 68 µs | 40 to 42 µs |

The colour image adds 3.5 MiB at that size. These times do not predict a phone, where storing and loading the images between passes costs more memory bandwidth. Measure on physical phones before relying on `reads_scene` there.

## Rendering tiers

- `m3_8_rendering_tier_exports` checks the default tier, a `standard` web package, and that `advanced` is refused for web, itch.io, Android and iOS before any file is written.
- `m3_7_shaders_of_other_tiers_stay_out` checks which material shaders a package contains, that a moved shader keeps its reference, and that a broken one names its line. The ignored test `each_tier_draws_with_its_own_shader` compares the images of the three tiers.
- `tools/test-materials.mjs` checks that Chrome uses `standard` on WebGPU and `portable` on WebGL2.
- `m3_8_pixel_view_is_the_same_on_every_tier` captures the Two Views fixture on each tier and compares the files byte for byte.

On 2026-12-25 these checks passed on Linux, on Vulkan with the lavapipe software adapter and in Chrome 159 with SwiftShader. The quick lane, the 29 ignored GPU tests of `rgine-render` and `tools/test-views.mjs` passed on the same code. macOS, Windows and mobile have not been run.

## Memory soak

The [memory fixture](../fixtures/memory/room.rhai) changes scenes every half second without input. Its three rooms preload each other's assets, retain a banner for one scene change and keep a map until its space is needed. The [asset budget](architecture.md#memory-rules) is tight enough that every round evicts something.

```sh
target/release/rgine --project fixtures/memory soak --scenario cycle --minutes 30 --render --fault knot
target/release/rgine --project fixtures/memory export --development --output /tmp/memory
node tools/soak-web.mjs /tmp/memory --minutes 30 --backend BrowserWebGpu
```

`rgine soak` plays the scenario in one session as fast as it can. With `--render` it also draws every tick. `--fault` presses an action after each round that the script has to reject. In this fixture `knot` builds a reference cycle that holds 64 KiB.

Both tools take 200 samples or more. They skip the first tenth of the run, take the highest value of the second tenth as the warm level and fail when a later sample is more than 5% above it. `gpuPayload` counts the assets that the renderer holds or that a submitted frame still uses. `gpuAllocated` counts the memory behind all buffers and textures, which only Vulkan and Direct3D 12 report. The browser total covers all Chrome processes without shared program files and needs Linux.

On 2026-12-24 three runs of 30 minutes passed at the same time on x86-64 Linux with the lavapipe software adapter. The two browser runs used Chrome 159:

| Run | Scene changes | Rejected cyclic scripts | Measure | Warm level | Highest later | Growth |
| --- | ---: | ---: | --- | ---: | ---: | ---: |
| Native release, Vulkan | 5,699 | 1,899 | Process | 131,051,520 B | 131,158,016 B | 0.08% |
| | | | GPU payload | 90,380 B | 90,380 B | 0% |
| | | | GPU allocated | 9,051,008 B | 9,051,008 B | 0% |
| Chrome, WebGPU | 3,068 | not run | All processes | 251,715,584 B | 259,835,904 B | 3.23% |
| | | | Script heap | 2,353,652 B | 2,409,780 B | 2.38% |
| Chrome, WebGL2 | 3,264 | not run | All processes | 234,274,816 B | 242,018,304 B | 3.31% |
| | | | Script heap | 2,530,180 B | 2,590,832 B | 2.40% |

An earlier pair of browser runs failed, with 9.99% growth on WebGPU and 16.13% on WebGL2. The probe then used Playwright, whose network recording grows Chrome's page process with every request. The current probe speaks to Chrome directly and leaves that recording off. With it on again, the same page grew; with it off, the page process stayed level from 500 to 1,007 rooms.

The software adapter keeps GPU memory in ordinary process memory. Short Mac smoke runs on 2026-12-24 used an Apple M3 Max and Chrome 159. The native Metal development build completed 3,057 ticks, 101 scene changes and 33 rejected cyclic scripts in 6.00 seconds. Process resident memory grew from 42,303,488 B at warmup to 42,582,016 B later (0.66%); GPU payload stayed at 90,380 B. Metal does not report `gpuAllocated`. macOS reads process resident memory through the Mach task API, so the probe works when `ps` is unavailable. Six-second browser runs changed scenes 12 times on each backend; script heap grew 4.50% on WebGPU and 4.32% on WebGL2. These were smoke checks.

Later on 2026-12-24 three runs of 30 minutes passed at the same time on that Mac, at `e8dff03` with macOS 27.2.1 and Chrome 159.0.8154.113, on AC power:

| Run | Scene changes | Rejected cyclic scripts | Measure | Warm level | Highest later | Growth |
| --- | ---: | ---: | --- | ---: | ---: | ---: |
| Native release, Metal | 40,129 | 13,376 | Process | 28,475,392 B | 25,739,264 B | 0% |
| | | | GPU payload | 90,380 B | 90,380 B | 0% |
| Chrome, WebGPU | 3,527 | not run | Script heap | 2,354,300 B | 2,405,160 B | 2.16% |
| Chrome, WebGL2 | 3,527 | not run | Script heap | 2,560,596 B | 2,603,860 B | 1.69% |

The native run completed 1,203,879 ticks. Its process shrank from about 28.4 MB to 24.3 MB between minutes 5.5 and 6.6, so the 0% compares with a warm level from before that drop. The report prints only part of the samples. From minute 6.6 to the end, the printed ones stayed between 24,248,320 B and 24,428,544 B, and the highest was 0.47% above the first.

These runs did not measure total browser memory, WebAssembly memory or `gpuAllocated` on macOS. Runs on Windows and phones remain open.

`node tools/test-preload.mjs PACKAGE` slows the same fixture down and checks that a preloaded room starts without a wait, and that a failed preload only writes a warning. `node tools/test-sounds.mjs` checks the browser's sound cache against its budget.

## Native background loading

`BundlePlayer` reads cook-indexed documents on the caller and moves the digest reader to a bounded native dispatcher. Independent files in a batch are read, verified or decoded across the CPU parallelism reported by the OS; the dispatcher gathers results in request order and imports them only after the simulation's full transition budget passes. The `Poll` API lets a native host keep presenting the last committed session while startup or a tick waits. Cancellation drops pending scene changes and staging. A single job queue bounds batches, and per-batch channels prevent a canceled reply from leaking into a later request. `bundleStreaming` reports source and decoded bytes, worker time, available worker capacity, and peak or remaining staging. Existing `bundleReads` totals remain available.

Run `python3 tools/test-native-stream.py` to compare every authored route across the six cook profiles. On 2026-12-16, all 19 routes matched authored assertion counts and gameplay state on every profile. The local macOS release CLI completed each replay. Media tests check worker affinity, stalled reads, cancellation, queue backpressure, corrupt sources, budget rejection, invalid vertices, recovery, and 100 load/release cycles against eager simulation. `tools/check` and `python3 tools/test-cook.py` exercise contracts and MCP/job reports. Native UI integration and other operating systems remain unverified.

Run `node tools/test-decode.mjs EXTRACTED_GALLERY_DIRECTORY` to compare concurrent workers, a missing worker API and a blocked worker constructor. The probe checks overlapping decode workers when the browser reports more than one logical CPU. The [browser sample report](../samples/gallery/game/verdant-walk/report.md#browser-decoding) records the earlier single-worker event-loop responsiveness and frame equality. Runtime contracts cover budget rejection before decode, stale results, worker vertices with nonfinite values, negative RGB or out-of-range UV, legacy UV rejection, partial cancellation, both mesh layouts and texture reload. The separate `profile-web.mjs` harness drives the Wasm player directly with synchronous decoding.

All nine arcade routes passed native cooked replay for each of the six profile names. For example, `target/release/rgine --project samples/gallery test --scenario kart --target web` read 299,352 bytes during the route before the arcade moved into the gallery. A profile selects data conversion. Device launch, native distribution and platform-specific graphics require separate checks.

The table records local release CLI profiles for arcade source revision `55155e7f613184bfec54c1765120efddcde40a828d167ab3e7e4fd4de5e2e01c`. Each run used Metal on an Apple M3 Max, three warmup ticks and 70 measured ticks at a fixed 426 × 240 logical render size. These are short samples of each route. The final column shows the limited number of positive GPU timestamp intervals. Timing comparisons need wider coverage.

| Scenario | Peak resident CPU bytes during samples | CPU high-water bytes including transition | Peak active GPU asset bytes | Peak triangles | Valid timestamps |
| --- | ---: | ---: | ---: | ---: | ---: |
| jump | 980,769 | 1,900,982 | 950,464 | 4 | 46/70 |
| leap | 80,609 | 1,000,822 | 50,172 | 696 | 48/70 |
| kart | 259,025 | 1,179,238 | 228,568 | 3,174 | 36/70 |
| grove | 226,337 | 1,146,550 | 195,940 | 2,616 | 36/70 |

For example, run `target/release/rgine --project samples/gallery profile --scenario jump --warmup 3 --frames 70 --render`. The `gpuAssetsAtPeak` categories sum to `peakGpuAssetBytes`. These count the renderer's active vertex, pose and sprite buffers and uncompressed atlas textures. They exclude attachments, driver overhead, pipeline state, upload staging and allocations retained by submitted GPU work. CPU asset bytes follow the [runtime lease contract](architecture.md#runtime-leases). Process memory and device-wide GPU memory require separate measurements.

## Coordinated edits and recovery

- [The stdio test](../tools/test-mcp.py) plans and applies a five-file edit across two scenes, a prefab, a script and a HUD. It verifies local and world positions, prefab inheritance, the live tick and revision, targeting, invalid light settings, missing parents, cycles, stale requests, and retries after a later change. The [runtime contract](../crates/runtime/tests/contracts.rs) also moves a nested collider through reload.
- [The CLI test](../tools/test-batch.py) races four processes with the same operation, checks a stale writer, reconstructs interrupted journals in a temporary project, verifies byte-exact rollback and receipt recovery, and confirms preservation of an unexpected external modification. A 90-entity batch with fractional coordinates checks numeric round trips. These simulations cover process interruption, without testing power loss or filesystem failure.
- [The live browser probe](../tools/test-preview.mjs) applies scene and prefab changes from a second CLI process. At 400 × 800, the center pixel changes to red under a front light, black under a reversed light, then the background after the parent moves off center. Chrome WebGPU and WebGL2 both passed within two channel levels. The unlit fixture retained its baseline colors. The nine arcade routes, streaming checks and Sunwake playthrough passed on both backends with this renderer.

## Asynchronous jobs and high-resolution showcase

- The engine CLI passed Clippy and the 10 CLI plus 13 runtime contract tests. The new [MCP job probe](../tools/test-jobs.py) passed queued and running cancellation, same-operation retries, stale-revision rejection, play preview during a long profile, revision-pinned replay/profile/cook, local web and itch exports, immutable manifests, exact archive extraction, output cleanup and server disconnect cleanup.
- [Verdant Reach](../samples/gallery/game/verdant-walk/report.md) runs at 1280 × 720 without a pixel grid. Its 396-tick route reaches the overlook and requests audio. The Chrome probe checks cloud contrast, shadow across the trail, animated water pixels and textured surfaces on WebGPU and WebGL2. Native offscreen Metal profiles cover a route cycle and query slot reuse. Timestamps span all enabled passes from the sun depth map through the reflection, sky and main view. Triangle counts include the additional submissions. GPU asset bytes exclude depth maps and other render targets.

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

## Native game modules

The [fixture](../fixtures/modules/game.toml) belongs to the engine. Its
`counter` module keeps a saved number, `probe` uses scene state, poses and
presentation and can fail on request, and `idle` is never declared. The check
builds the fixture in `target/test-modules` and never changes the source copy:

```sh
tools/cargo build --locked -p rgine            # the checks use this command line tool
python3 tools/test-modules.py                  # the program behind rgine test, part of tools/check
python3 tools/test-modules.py --web --desktop  # also the browser player and this system's player
```

| Recorded | Value |
| --- | --- |
| Engine | 0.1.8, the change that added modules on top of `eb7ffaf` |
| Game | The fixture at that engine revision, copied to `target/test-modules` without a commit of its own |
| Modules | `counter` with saved version 1 and then 2, `probe` with saved version 1, all interface v1 |
| Profile | Development export of a release player. The program behind `rgine test` is a development build |
| Targets | Linux x86-64 with Vulkan, and Chrome for Testing 159 with WebGPU and WebGL2 |
| Package | 11,284,392 bytes for the web directory and 22,132,705 bytes for the Linux folder |
| Machine | A Linux container without a GPU, with software rendering on every backend |

What passed on 2026-12-24:

- The replay takes one snapshot after each of its 120 ticks. The native
  program, WebGPU and WebGL2 produce equal snapshots, including saved values:
  242 comparisons. Web and native cooks give the same results as the authored
  project.
- The packaged Linux player and the browser restore a save in a new session.
  Version 2 of the game migrates it to the same result every time. Version 1
  then rejects the newer save and leaves it unchanged.
- An error and a panic in a module discard the whole tick. A live session
  continues from the last good tick. The Linux player ends with an error that
  names the module, and the browser opens its error window. Before this work,
  a panic during a tick in a development browser build did not open that window.
- Games without modules keep their player. The browser player is less than 1%
  larger than before this work in each of its four physics variants.
- Builds stop on a capability that the target lacks, for all six targets, and
  on a crate made for another interface version. The error names the cause.
  Validation asks for a new build after a change in the Rust source.
- Packages hold the code of the two declared modules, their versions, and the
  notices of their dependencies. They hold no Rust source, no path of the
  build machine and nothing from `idle`.
- The live preview asks for a new build when the Rust source changes, and
  accepts changes to scripts and scenes without one.

The same day `python3 tools/test-modules.py --web --desktop` also passed at
`a69f8e9` on a MacBook Pro with an Apple M3 Max, macOS 27.2.1 and Chrome 159,
which drew with the GPU on WebGPU and WebGL2. The 242 comparisons matched, and
the macOS app passed the checks listed above for the Linux player. The packages
held 11,279,193 bytes for the web and 18,097,729 bytes for the app.

Fourteen other browser tests could not pass in the container at that time: its
WebGPU screenshots were blank, and software rendering exceeded several time
limits. [Software rendering](#browser-tests-without-a-gpu) for the web lane has
fixed that since. On the Mac, twelve of them
passed and two failed, in the same way at `eb7ffaf` without this change. Both
causes are fixed since, and both tests pass on the Mac:

- `tools/test-parity.py samples/gallery` differed in 4 of 28 replays, because
  [math functions](architecture.md#portable-math) rounded differently in the
  Mac's system library and in Wasm.
- `tools/test-target-run.mjs` missed all of its shots. When the game opened
  without a loading panel, the test's own mouse movement turned the view 36
  degrees away from the range.

These runs do not cover Windows, the iOS Simulator, Android, a release export
from a committed game, or a real game's bottleneck. They measure no performance
gain: the counter is too small for that.

## Browser tests without a GPU

The CI runner has no GPU, and Chrome then offers no WebGPU adapter, so the web
lane stopped at its first replay. With `RGINE_SOFTWARE_GPU=1` the
[browser host](../tools/browser-host.mjs) draws WebGPU with Chrome's own SwiftShader
and WebGL2 with Mesa's lavapipe. Every probe of the lane that opens the default
backend now fails unless it gets WebGPU, instead of accepting WebGL2.

On 2026-12-24 the complete lane passed in 2,253 seconds in a Linux container with
four CPU cores, Chrome for Testing 159 and lavapipe with LLVM 20.1.2, on engine
0.1.10 with the [portable math](architecture.md#portable-math) change. That
includes the 28 gallery replays on both backends and the 19 acceptance cases.
At 0.1.14 every step passed again, in two parts because the first run
was interrupted after the gallery. After the move onto the sprite animation work
that followed, the gallery replays, the acceptance cases and the probes of sprites,
the arcade and five fixtures passed again. At 0.1.16, with the new arcade, orchard
and Rush Hour games, all 31 gallery replays and the probes of the gallery passed,
run one by one. The lane has not run on the hosted CI runner yet.

A slow page load could also make a test lose its first tick: its clock advanced by
1000 / 60 ms, which rounding left just short of a tick. The clocks now advance by
16.667 ms.

These runs say nothing about speed or about the drivers of real GPUs.

## Profiling interface

### Codex GPU profiling

On 2026-12-16 the [app-server probe](../tools/test-codex-host.py) built an independent engine checkout, linked its full Git commit to a temporary trusted project, and exercised the MCP workflow on Apple M3 Max. Codex app-server 0.178.0-alpha.5 returned Metal intervals for 30 of 30 direct frames and 5 of 5 queued frames. A pinned release ZIP passed the local checker and its manifest matched the MCP resource. A dirty checkout correctly failed release export. The app-server logged a Responses WebSocket connection error. This probe uses local RPC without a model turn.

### Logging cost

`rgine profile --logs` runs three copies of a scenario in step: without logging, as a release game and as a development game. It times each tick 15 times in rotating order and keeps the shortest time, because one pass varies by more than the 1% limit. On 2026-12-23 a release CLI on a Linux container gave these p95 update times for 600 ticks. The change is the range over three runs.

| Scenario | Off (µs) | Release change |
| --- | --- | --- |
| Gallery `walk` | 13.0 | -0.45% to -0.09% |
| Gallery `field` | 1,196.3 | -0.18% to 0.01% |
| Gallery `combat` | 40.6 | -0.32% to 0.13% |
| Gallery `escape` | 24.9 | -0.44% to -0.28% |
| Arcade `kart` | 29.7 | -0.41% to 0.12% |
| Arcade `grove` | 45.3 | -0.19% to 0.08% |

These are CPU update times on one host. They do not replace a frame profile on a physical phone.

### Script state cost

Measured on 2026-12-25 with `rgine profile` on 4 virtual x86-64 CPUs under Linux,
release build, 120 warmup ticks and 300 samples, the better of two runs. The time
is one whole simulation tick.

| Gallery scenario | Median before | Median after | p95 before | p95 after |
| --- | --- | --- | --- | --- |
| `growth` | 775 us | 342 us | 818 us | 371 us |
| `fair` | 770 us | 367 us | 859 us | 416 us |
| `fallen` | 964 us | 550 us | 1030 us | 617 us |
| `escape` | 947 us | 560 us | 1038 us | 627 us |
| `finish` | 451 us | 258 us | 482 us | 284 us |
| `quest` | 832 us | 614 us | 908 us | 676 us |
| `grove` | 644 us | 502 us | 706 us | 547 us |

Most of the time went into copies inside the interpreter, not into the conversion
between ticks. Arrays and maps now [share their content](../vendor/rhai/PATCHES.md)
until a copy changes, and the state that a script returns goes back to it in the
next tick without a conversion. Snapshots, saves and the HUD still read JSON, so
the conversion of the result remains, as does the one of the event.

All 31 gallery scenarios gave the same report before and after. So did 150,000
random scripts in both interpreters, including errors and operation counts.

### Music and checkpoint writes

Measured on 2026-12-25 on the same machine, release build.

| Work on the simulation thread | Before | After |
| --- | --- | --- |
| Start three minutes of 44.1 kHz stereo music | 21 ms | 2 us |
| Start the largest gallery sound, 220 KB | 93 us | unchanged |
| Store a checkpoint of 0.2 KB | 343 us, up to 698 us | on its own thread |
| Store a checkpoint of 151 KB | 479 us, up to 976 us | on its own thread |

Music plays from the bytes of its asset instead of a decoded copy. Sounds stay
decoded, because their cost is small. The disk was a virtual one, so writes on a
phone or a hard disk need their own measurement. Leaving the game still waits for
the last checkpoint. A write that fails shows the notice in a later tick.

### Static geometry rebuilds

A static object that appears or disappears makes the renderer rebuild the geometry
of the scene. On the same machine with a software GPU, one such rebuild took 5.0 ms
in the orchard (8.1 MB of vertices), 3.1 ms in the depths (4.8 MB), 1.3 ms in the
grove (2.1 MB) and under 0.5 ms in the smallest scenes. The first 400 frames of
`escape`, `grove`, `quest`, `crossing` and `growth` had none after a scene loaded,
because objects that come and go are movable there. The rebuild is therefore
unchanged. A game that hides static objects during play needs the renderer to skip
their vertex ranges instead.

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

## Loading indicator verification

The gallery uses the [loading bar](architecture.md#loading-indicator).
On 2026-12-25, an isolated macOS arm64 worktree passed `tools/check` and
`tools/build-web`. Development exports of the gallery and `fixtures/contracts`
passed `test-loading`, `test-stream`, `test-decode`, `test-web`, `test-preview`
and `test-errors` in headless Chrome 159 on WebGPU and WebGL2. The browser
tests exercised progress during transfer, retry, cancellation, live preview
and error recovery. `tools/build-macos` and a development macOS gallery export
also completed. No Unity batch mode was used.

After integration at `ed61bad` (0.1.30), a clean detached worktree passed
`tools/check`, `tools/build-web`, and the same six browser scripts in Chrome 159
on WebGPU and WebGL2. A macOS development app exported, and an MCP
`preview_snapshot` capture rendered the gallery entry scene with Metal on an
Apple M3 Max. That MCP image captures the committed scene; it does not show the
native host's loading overlay.

Remaining verification: open the macOS app and observe a delayed startup and
scene transition, including whether the indicator overlays the previous scene
without an empty frame. The native unit test covers a delayed file read and
indicator timing, but the packaged app has not been visually inspected. Other
native platforms and physical mobile devices have not been tested for this
change.
