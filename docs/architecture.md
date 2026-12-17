# Architecture specification

Status **Proposed** · Names, interfaces, and examples describe intended contracts.

## Runtime and tooling boundaries

```mermaid
flowchart TD
    MCP[Codex or another MCP client] --> Server[Local MCP server]
    CLI[CLI and future editor] --> Commands[Project and session commands]
    Server --> Commands
    Commands --> Source[Versioned project files and schemas]
    Commands --> Cook[Import, cook, and export tools]
    Commands --> Runner[Preview or test runner]
    Cook --> Pack[Target manifest and cooked asset packs]
    Runner --> Runtime[Rust game runtime]
    Export[Exported game] --> Runtime
    Pack --> Runtime
    Runtime --> Modules[Script, assets, UI, render, audio, saves and other modules]
    Modules --> Platform[Native or browser host adapters]
```

Use a Cargo workspace. Start with a compact Rust runtime, project tooling, a CLI with an MCP subcommand, and a native/browser host. Split crates where independent platforms, compile-time features, or stable boundaries justify it. Use safe Rust by default and isolate native or C/C++ bindings behind narrow interfaces. Benchmark representative code paths and track allocations and retained resources explicitly.

| Boundary | Owns | Contract |
| --- | --- | --- |
| Runtime core | World, entity/component storage, simulation schedule, time, input actions, module registration | Fixed-tick simulation with an explicit step order. Runtime entity handles remain separate from stable authored IDs. Use a mature ECS through engine-facing APIs after a footprint and throughput check. |
| Runtime modules | Script VM, asset management, scene activation, UI, renderer, audio, physics, animation, saves, platform services | A module declares dependencies, target capabilities, hooks, configuration schema, and its test doubles. The build selects modules. Startup validates the dependency graph and device capabilities. |
| Platform hosts | OS or browser lifecycle, surface/device creation, input, storage paths, backgrounding, SDK callbacks | Keep main-thread and platform-specific work here. Headless hosts implement the same service interfaces with fixtures or fakes. |
| Project toolchain | Source schemas, migrations, validation, import adapters, cooker, build profiles, export packaging | Run separately from shipped games. Produce structured diagnostics and target manifests. CLI, MCP, and a future editor share typed commands. |

Module configuration and platform capability requirements are explicit in the project and target profiles. Use compile-time Rust modules and Cargo features first. Publish versioned interfaces for scripts and config. Revisit external plugins and runtime loading when a consumer needs them. Build each profile independently. Check its dependency and package manifests against the declared modules, SDKs, and asset lists.

## Engine and project repositories

Keep the engine and each game in separate repositories. One engine checkout can serve multiple game projects pinned to the same commit; each game stores its own lock and local path, and each MCP session targets one game root. If projects need different commits at the same time, use separate Git worktrees or a future side-by-side version launcher. For local development, a developer may check them out as sibling directories and configure Codex to launch the CLI/MCP server from the engine checkout with the game directory as `--project`. The server reads and writes only the selected project root; it does not copy game content into the engine repository. `rgine link` generates the project pin, local checkout path, and project-scoped Codex MCP configuration.

Every game commits an `rgine.lock` that records the canonical engine repository and the full Git commit object ID. The commit ID is the authoritative engine version; a semantic version or tag can be shown for readability but must not replace the commit pin. For example, the lock records `repository` and `commit` fields, with the latter containing the complete object ID rather than an abbreviated hash. Record selected module revisions and the toolchain/importer versions in this lock as they become independently versioned. Export manifests include the engine commit, selected modules, target profile, and content revision for build provenance.

The sibling checkout path is machine-local configuration, stored in ignored `.rgine/local.toml` and `.codex/config.toml` files. These do not affect the committed pin. Before using a checkout, tooling checks that its repository and `HEAD` match `rgine.lock`. Pinned project commands reject a different commit or dirty engine checkout by default. A deliberate development override must pass `--allow-engine-override`; reports include the actual commit and a hash of uncommitted changes. Release exports require a lock and a clean matching checkout, even when development overrides are enabled elsewhere. Mark local playtests with `export --development`; a dirty engine can be used for them only with the explicit override. The engine does not have to be installed globally. A future launcher may cache multiple commit-pinned versions side by side and select the project's locked version. Exported games bundle the runtime and selected modules, so players do not need the developer CLI or engine checkout.

### Browser runtime provenance

Run `tools/build-web` from the pinned engine checkout. It invalidates any previous receipt before compilation. A clean checkout with the same commit at the beginning and end of the build produces `target/web-host/rgine-host.lock`. The first line holds the full engine commit. The next three lines hold Git blob IDs for the JS bindings, Wasm and notices, in that order. The builder and exporter use the engine repository's object format and hash bytes without Git filters. Dirty and unversioned builds remain available for development.

The release exporter verifies the staged copies before writing a ZIP or publishing a directory. A missing or mismatched receipt requires rebuilding the browser runtime. The receipt stays local. This catches stale or mismatched outputs within a trusted build environment. It provides no cryptographic proof of who built the runtime.

## Per-project generated workspace

Treat `<game>/.rgine/` as the game's disposable engine workspace, similar to Unity's `Library` directory. The engine creates and adds `/.rgine/` to the game's `.gitignore` when it first writes generated state. Keep authored scenes, scripts, UI, original assets, import settings, target profiles, and `rgine.lock` in their normal version-controlled project locations. Keep generated import data, cooked asset variants, temporary build staging, edit journals, logs, captures, profiles, and build packages under `.rgine/`:

| Directory | Contents | Safe to remove? |
| --- | --- | --- |
| `cache/` | Derived import metadata and cooked-asset cache, keyed by source hashes, importer versions, settings, and target profile | Yes; regenerated from tracked sources and settings |
| `builds/` | Native/web build trees and upload packages | Yes; rebuild when needed |
| `captures/` | Preview and CLI screenshots | Yes; evidence can be regenerated |
| `logs/`, `profiles/` | Local diagnostics and performance results | Yes; retain separately when they are regression evidence |
| `temp/` | In-progress importer/exporter staging | Yes, when no engine job is running |
| `transactions/` | Revisioned edit journals used for retry-safe MCP writes | Yes after no operation is in flight; lost journals only discard retry history |
| `local.toml` | Machine-specific engine checkout path | Regenerate with `rgine link` |

Only remove generated workspace data while the project is not building or editing. Deleting cache/build data must never delete or rewrite a game's original sources. Explicitly retained runtime assets are a separate in-memory residency policy and do not make the local disk cache permanent.

## Simulation, scripting, and reload

- Platform input becomes timestamped actions. Each fixed tick consumes its input, dispatches scripted behavior in stable order, applies system and physics updates, and commits queued changes. Rendering reads an extracted snapshot and can interpolate independently. Scene activation and script reload happen at a safe tick boundary. Asynchronous I/O and GPU work hand results back explicitly.
- Expose fixed simulation time, monotonic elapsed time, and calendar time separately. Test sessions can advance the simulation at arbitrary speed and supply a controlled calendar for suspend/resume and offline progression. Use monotonic time for timing and calendar time for saved timestamps. Games own elapsed-time limits and economy policy.
- Pausing gameplay stops its ticks and timers while the UI can continue to handle input. Real-time scenarios can check ordered trigger and overlap events, scheduled waves, and cooldowns through game commands. When a pooled gameplay object is reused, reset its state and issue a fresh handle generation so stale callbacks cannot affect the new object.
- Let game scripts compose interaction conditions and ordered actions using entity handles, inventory state, and scheduled timers or tweens. Entity activation, removal and transform commands update their render and collision state at a defined tick boundary. Preview snapshots can report the targeted entity and the outcome of a blocked or completed action. The escape-room fixture checks that a reload preserves completed steps and one-time actions.
- Support relative pointer motion for camera controls and absolute pointer positions with stable IDs for UI and board controls. The host reports coordinate transforms, focus changes, and cancellation. UI capture routes a drag to its owner through release or cancellation. Replays record the input actions and viewport or lifecycle changes needed to reproduce the route.
- For the first 3D sample, the physics module exposes static collision, kinematic capsule movement and ray queries. Scripts own movement rules, inventory, interaction outcomes and progression. Record normalized movement, look, jump, inspect and interact actions for replay. Hosts translate pointer capture, focus and platform input into those actions.
- The optional `physics-2d` and `physics-3d` runtime features expose fixed 60 Hz Rapier worlds with fixed/dynamic/kinematic bodies; ball, box, and capsule colliders; contact materials; impulses; kinematic targets; scoped body handles; removal; pose/velocity access; and ray queries. Both use Rapier 0.36.1 with enhanced determinism enabled and are covered by standalone native tests plus WebAssembly compilation. Projects do not yet declare physics bodies in scene files or drive these worlds from Rhai; scene-schema integration, contact/sensor events, debug drawing, mesh colliders, and cross-platform replay guarantees remain open.
- The first working runtime uses interpreted **Rhai** because the candidate Luau/mlua build did not compile with the installed WebAssembly toolchain. The host limits operations, recursion, string, array, map and serialized-state size. JSON state crosses the runtime boundary. The same scripts compile in native and browser hosts. This is a prototype choice, not a final scripting-language decision. Measure script size, instruction costs, reload compatibility and iOS packaging before locking the API.
- Hot reload compiles and validates the candidate script, UI, or data revision before activation. Transfer versioned, serializable script instance state at a safe boundary. A failed validation or state migration keeps the previous live revision and reports the failing location. Structural changes can request a scene restart with a clear diagnostic. Keep per-session applied revisions and distinguish the last valid preview from current source files.
- The runner can pause, advance a fixed number of ticks, inject input, and export a bounded view of state. Preview and headless test runners execute the same gameplay schedule. Include test controls in development runners and bundle gameplay scripts with the normal runtime bindings for release builds.

### Physics module contract

The current Rust physics APIs are optional foundation modules. Select
`rgine-runtime/physics-2d` or `rgine-runtime/physics-3d` when building the
runtime; each uses Rapier 0.36.1 with the enhanced-determinism feature. Worlds
advance exactly one 1/60-second step per `step()` call. Dimensions, positions,
velocities, impulses, gravity and ray distances use world units; 3D body
rotations use normalized `[x,y,z,w]` quaternions and 2D rotations use radians.
The primitive body descriptions include fixed, dynamic, position-kinematic and
velocity-kinematic modes with ball, box and capsule colliders. Query results
reflect the most recently stepped collision world. Handles are scoped to the
world that created them and become invalid after removal. Project files and
Rhai do not yet configure or command these worlds; add a versioned scene schema,
script-facing commands, collision/sensor events, and replay serialization
before presenting physics as a game-authoring feature.

## Live browser preview

`rgine --project PATH preview` runs a loopback HTTP server and prints its URL. It serves a prebuilt Wasm player and the current registered project inputs directly. The browser checks the revision every 100 ms while active. The host checks resolved paths, modification times and sizes, validates changed inputs and returns a manifest with content hashes. A save that preserves both size and modification time can escape detection. Restart the preview host in that case.

Only changed files cross into the running player. Both hosts validate the candidate graph and reuse unchanged compiled scripts. The simulation keeps its tick, player transform and compatible state. The renderer can still rebuild scene geometry after a revision. Asset count, scene complexity and script work can increase latency. A rejected candidate leaves the previous state active. Errors that occur later during gameplay can still interrupt the session.

Rhai receives scene parameters in `event.data` on `enter` and `reload`. Initialize progress on entry and refresh tunable values on both events. For example, a script can change the rate of future rewards while retaining the current balance.

```rhai
fn update(state, event) {
    if event.phase == "enter" { state.credits = 0; }
    if event.phase == "enter" || event.phase == "reload" {
        state.rate = event.data.creditsPerSecond;
    }
    #{state: state}
}
```

Refresh the tab to start again from the entry scene, for example after changing a spawn point or removing the active scene. Rebuild the affected binaries for Rust engine changes. Static exports and itch.io ZIPs capture a fixed revision and omit the preview watcher. Export again to distribute changes.

## Graphics and export targets

Use **wgpu and WGSL** first. Give Vulkan priority on Windows, Linux, and supported Android hardware. Use Metal on Apple platforms, and allow a Windows D3D12 fallback through the same abstraction. Use WebAssembly with WebGPU first on the web, and a deliberately constrained WebGL2 path for the portable profile. Detect features and limits before selecting a profile. Profile real workloads before deciding if any backend needs lower-level integration. [wgpu backend features](https://wgpu.rs/doc/wgpu/documentation/features/index.html), [MDN WebGPU](https://developer.mozilla.org/en-US/docs/Web/API/WebGPU_API), [MDN WebGL2](https://developer.mozilla.org/en-US/docs/Web/API/WebGL2RenderingContext).

| Target | Initial graphics policy | Build output |
| --- | --- | --- |
| Windows | Vulkan preferred, D3D12 fallback when allowed | Executable and cooked content in a redistributable folder or archive |
| macOS | Metal | `.app` bundle with cook output, with signing and distribution paths validated separately |
| Linux | Vulkan | Native executable and cooked content with tested runtime requirements |
| Android | Vulkan on reference devices | Installable APK for testing and signed AAB for store delivery |
| iOS | Metal | Xcode package/archive and provisioned device build |
| Web | WebGPU, with WebGL2 fallback for portable games | Static HTML, JS, Wasm, and asset packs with browser capability detection |

The web export must also run from a self-contained directory and as an HTML5 game ZIP on itch.io. `rgine export --itch` packages a root `index.html` and its relative assets as a ZIP. Keep the package within itch.io's published file-count, path-length, and extracted-size limits; avoid requiring external network resources for startup. Select itch.io's HTML game/browser-playable settings when uploading. Test the same build in browser automation and in a real itch draft before treating the target as validated. [itch.io HTML5 upload requirements](https://itch.io/docs/creators/html5).

The Android and iOS export adapters follow the platform packaging tools. Test installation and signing on reference devices with the project's credentials. [Android App Bundles](https://developer.android.com/guide/app-bundle), [Apple app distribution](https://developer.apple.com/documentation/xcode/distributing-your-app-for-beta-testing-and-releases/).

Use one renderer boundary with two build-time profiles. **Portable** starts with static 3D mesh rendering, depth, UV-mapped PNG material atlases (RGM2), legacy vertex-colour meshes (RGM1), basic forward lighting, and 2D UI compositing for the standalone sample. It uses a conservative shader feature set and small memory budgets. **Advanced** can add higher-quality lighting, shadows, compute passes, and larger streaming budgets as benchmarks justify them. A portable build can omit advanced passes, shaders, and related assets. The exporter validates required features, cooks textures and assets for the target, and reports declared substitutes or incompatibilities. The preview displays the actual backend and feature profile. Start web delivery with an HTTPS static host, single-threaded baseline and feature detection. Set concrete browser and device floors after running standalone workloads.

The portable renderer batches movable entities that share a mesh and material into one instanced draw. It compacts visible instance transforms and uploads only changed contiguous ranges. Native and preview statistics report main-view mesh draw calls, visible instances, changed transform bytes, submitted triangles, and GPU payload sizes. [The generated instance-grid sample](../samples/instance-grid/README.md) exercises this path and records a [release Metal profile](../samples/instance-grid/report.md). The runtime also exposes a fixed-capacity `PresentationPool<T>` for short-lived, non-authoritative effects and feedback. Construction reserves slot and free-list storage; inserts reject on overflow, generation-checked handles prevent stale access, and stats report occupancy, high-water use, and rejected inserts. Pool operations do not grow their buffers. Gameplay outcomes stay in the simulation. Build portable 2D projects with the sprite/atlas and UI modules they use. [Standalone samples](design.md#standalone-test-portfolio).

Use the first-person interaction fixture to validate an optional portable object highlight. Evaluate a small mask pass and screen-space composite, resize its render target with the viewport, and measure it independently. Interaction state supplies the selected entity, and the renderer owns the highlight implementation. [Testing and profiling](verification.md).

## Project, scenes, and UI

Use `game.toml` for entry scene, modules, and target profiles. Commit `rgine.lock` beside it to pin the engine repository and full commit object ID. Use formatted JSON for scenes and prefabs so edits are reviewable and the schema can be validated. Keep original assets and editable scripts/UI in the project. Give entities, scenes, assets, and prefab instances stable IDs. Engine-generated metadata records version and source provenance. Field additions and changes use explicit schema versions and migrations.

Asset import settings and platform profiles are source-controlled. The [portable cooker](#project-profiles) currently prepares PNG textures and PCM WAV audio. Target-specific GPU compression remains planned, including ASTC/ETC2 on mobile, BC on desktop and browser-compatible Basis/KTX2 variants. Each new format needs runtime capability checks and explicit fallback coverage.

Support game-defined, versioned data sets such as puzzle levels and balance tables alongside scenes. Load and validate them per revision, index by stable ID, and report references and field errors through the shared project commands. Keep gameplay rules and schema declarations in the game module. The test runner can iterate a catalog or run one configured scenario with the same data snapshot as a preview or release build.

Each scene declares a tree of named entities, reusable prefab instances, component values, required asset references, optional streamed references, and camera, lighting, and environment settings. A scene can be prepared off the simulation thread where the platform supports it. The runtime activates it after required dependencies are ready. Explicit load, replace, and unload operations support future additive scene composition under the same identity model. Failed preparation leaves the current scene active.

### Scene transforms and lighting

In version 1 a child stores a local translation. Loading resolves the parent chain into world positions once, including forward references. The renderer, collision checks, camera targeting and script target data use those world positions. The authored JSON remains local. Static anchors can nest, and a movable visual can be a leaf. Poses supplied by scripts are absolute. Movable parents, cycles and missing parents fail validation. Inherited rotation, scale and animation are future work.

The scene's top-level `ambient` sets the linear RGB background. Optional `lighting` controls the 3D geometry pass. By default the renderer multiplies vertex colour by ambient plus directional diffuse light, using two-sided flat face normals. RGB components are in [0,1]. The nonzero direction points toward the light in world space. The default ambient multiplier is white and sunlight is black. Optional `sky` sets the top and horizon linear RGB colours for a view-dependent gradient with a directional sun highlight. Without it the renderer skips the sky pass, clears the main view to the background colour and uses that colour for the water's environment. Optional `fog` gives start and end distances in world units. Geometry blends toward the horizon colour as it reaches the fog end distance. Sprites and HTML are unaffected.

The [meadow scene](../samples/verdant-walk/meadow.json) enables three independent lighting features.

- `lighting.shadows` specifies a fixed orthographic sun camera. Set `center` in world coordinates, `radius` to half the map width (0.01 to 1,000,000), `resolution` to a power of two from 128 to 4096 and `strength` to a value in [0,1]. The device texture limit caps resolution. One depth pass uses current actor poses, foliage wind and leaf cutouts. Water and falling sheets do not cast. Main, reflected and water views share the depth texture and four filtered comparisons. Shadows fade at the volume edges. Omitting the settings, setting zero strength or disabling sunlight skips the pass and leaves a one-texel placeholder.
- `components.pbr` on solid meshes or coloured boxes switches to GGX metal/roughness lighting. Specify `roughness` and optionally `metallic` and `relief` (both default to zero). All three range from zero to one and use eight bits each. Relief estimates a normal perturbation from albedo gradients. Ambient specular uses the sky gradient. This first version supports neither normal maps nor filtered environment probes.
- Scene-level `atmosphere` requires `sky`. Set `scattering` and `clouds` independently in [0,1]. The sky and water evaluate the same approximation for single scattering and the same drifting plane of procedural clouds using simulation time. Setting both to zero preserves the gradient and sun without atmospheric effects.

A scene can name one PNG `material_atlas`. RGM2 coordinates select texels and vertex RGB applies a linear tint. RGM1 geometry and generated boxes keep vertex colour alone. `material_mips` requests 0–8 extra levels, default 0. The renderer stops when either dimension cannot be halved evenly. Downsampling averages alpha and weights linear RGB by alpha. Atlas authors must inset UVs by at least half a texel at the coarsest sampled level to prevent tile bleed.

The `foliage` material uses alpha cutouts. Scene `foliage_wind` controls lateral motion in world units and defaults to zero. Static `cascade` meshes use U across the sheet and V increasing in travel time. Static `water` meshes use linear vertex tint for pool colour. Setting `water_reflection_y` enables a single horizontal reflection plane shared by the scene. A mirrored camera renders geometry above that plane at half width and height, excluding the water and UI. Surface waves perturb projected coordinates and the shader uses the sky where reflected geometry is absent. The extra colour and depth targets exist only when the plane is enabled and water geometry is visible.

An illustrative scene uses stable IDs defined in the project catalog. `required` assets load before activation and `streamed` assets can be requested after activation.

```json
{
  "version": 1,
  "id": "scene:sample-room",
  "script": "room.rhai",
  "required": ["asset:room-meshes", "asset:interaction-hud"],
  "streamed": ["asset:ambient-effect"],
  "ambient": [0.02, 0.03, 0.05],
  "lighting": { "ambient": [0.35, 0.35, 0.4], "sunlight": [0.65, 0.6, 0.5], "direction": [1, 2, 1] },
  "entities": [
    { "id": "stand", "position": [2, 0, -3] },
    { "id": "lamp", "parent": "stand", "position": [0, 1, 0], "prefab": "prefab:lamp" }
  ]
}
```

### UI authoring

Author UI with real `.html` and `.css` files within a documented subset, compiled to the same engine UI tree on native and web. Start with semantic containers, text, buttons, images, selectors, flex layout, lengths, colors, and typography. Bind state and actions through declared attributes and script hooks. Keep HUD, overlays, and menus as scene components or prefab references. Consider Taffy for layout. The UI module owns text shaping, hit testing, focus, clipping, and draw order. Prototype keyboard/touch focus and define platform accessibility coverage before production. [Taffy](https://github.com/DioxusLabs/taffy).

Expose the full viewport and safe content insets independently so world views and scrims can fill the display while interactive UI fits the safe area. Preserve gameplay coordinates across UI reflow. The production UI needs locale variants, fallback font assets, shaping and bidirectional text. Use a modal stack with focus ownership and route Back/Escape to the topmost modal first. Allow previews to set viewport, scale, insets, locale, and pointer type for inspection and tests.

The browser HUD supports game-owned inline message catalogs in `game.toml`. Set `localization.default`, `localization.fallback`, and locale entries with `direction` and a `messages` table. Mark leaf text elements with `data-l10n="key"`; a missing key in the selected catalog uses the fallback catalog. A `?locale=TAG` query parameter selects a configured locale for previews and browser exports. HUD buttons with `data-locale="TAG"` switch languages at runtime. When `save_id` is configured, the browser stores the selected locale in the versioned `locale` slot, migrates older string values to the current record, and restores it before the first HUD frame. The host sets the HUD's `lang` and `dir` attributes so browser shaping and bidirectional layout can apply. Keep fallback entries complete for every key used by the HUD. This currently covers the browser host; native UI, bundled font selection and font fallback verification remain open.

Use a live scene/component tree, screenshot, and property schema to make world composition as easy for agents to inspect and change as HTML. A structured importer can map selected layout elements of an existing HTML prototype to UI or 2D scene entities using declared mappings. The first UI spike tests a representative existing prototype and reports CSS, JavaScript, and browser behaviors that need mapping or a different embedding strategy.

## Asset ownership and cooking

### Project profiles

Keep original files and the profile in the game repository. Run `rgine --project PATH cook --target web` to populate the ignored cache without packaging. Both browser export modes use the web profile automatically. The live preview uses the authored files. Targets are `web`, `windows`, `macos`, `linux`, `android` and `ios`. These selectors prepare content variants. Only the web target currently includes an executable host in an export.

```toml
# Optional top-level cap on active, staged and retiring CPU asset payloads.
asset_budget_bytes = 67108864

[cook.web]
png_compression = "high"
wav_max_hz = 22050
wav_mono = true
wav_bits = 16

[cook.android]
png_max_edge = 1024
png_compression = "balanced"
wav_max_hz = 32000
```

Settings apply to every matching file on the selected target. Each target is independent. With no matching settings the original bytes pass through. The converter recognizes lowercase `.png` and `.wav` paths. It rejects invalid profiles, fails on unsupported requested conversions and prunes unused assets before conversion.

| Setting | Effect |
| --- | --- |
| `png_compression` | Choose `fast`, `balanced` or `high` for lossless RGBA encoding. Keep the original file if the new file is no smaller and no resize was requested. |
| `png_max_edge` | Limit the longest edge to 1–8192 pixels, without upscaling. A box filter weights color by alpha. Cooked sprite sheets keep their source rectangle coordinates via `sprite_grid`. Reducing resolution can lose pixel detail and blend adjacent tiles. Leave this unset for pixel art. |
| `wav_max_hz` | Set a ceiling from 8000 to 192000 Hz. Resampling uses a deterministic area average. |
| `wav_mono` | Average stereo channels into mono when true. |
| `wav_bits` | Encode unsigned 8-bit or signed little-endian 16-bit PCM. The input must be mono or stereo 8/16-bit PCM WAV. Converting rewrites the PCM stream without ancillary chunks such as loop metadata. |

The asset index lists source and derived byte counts, conversion settings and keys. Keys include the target, converter fingerprint, input digest and dependency graph with effective settings. The current fingerprint covers the media converter, runtime asset decoder and pinned dependency lockfile. Under `.rgine/cache/`, lookup records point to BLAKE3-addressed blobs. Cache reads verify the record and the blob, and recover by rebuilding damaged entries. An index named by its own digest resolves the complete cooked project. Profiles and replays are removed from the runtime manifest. Machine paths, cache hits and misses stay in tool reports. A ZIP contains only the runtime and selected cooked files.

### Runtime leases

Each required asset brings in its transitive dependencies. A scene switch acquires its new set and releases the outgoing set. The script can return any of these optional fields alongside `state`.

| Rhai output | Lifetime |
| --- | --- |
| `stream: ["voice"]` | Replace the current scene's dynamic set with these IDs from `scene.streamed`. Omit the field to keep the set. An empty array clears it. Leaving the scene clears it automatically. |
| `retain: #{music: "theme"}` | Hold an asset declared in the scene's required or streamed set beyond a scene change. The tag names the owner. Reusing the tag replaces the lease. |
| `release: ["music"]` | Drop that tag. A tag cannot be retained and released in the same update. Other owners still keep the resource alive. |

For example, return `#{state: s, retain: #{music: "theme"}, scene: "lobby"}` on the outgoing step. Return `#{state: s, release: ["music"]}` when the lobby no longer needs the theme. Script changes, ownership and scene activation commit together. Failed decoding, invalid declarations and budget overruns preserve the previous state.

`asset_budget_bytes` limits decoded PNG and mesh payloads plus other resident file bytes, counted by asset ID. Admission includes both sides of a transition and pending retirements. The snapshot reports owners, current bytes, high-water bytes, retained bytes and pending retirement bytes. A resource shared by multiple tags contributes once to the retained total. The budget excludes temporary decoder allocations, source bundles, GPU buffers and the browser audio mixer. Encoded transfer buffers and browser caches are outside this lease budget.

GPU payload accounting covers active mesh vertices, pose buffers, sprite capacity and RGBA atlases. The renderer drops handles as scenes change. The GPU backend determines when in-flight allocations become reclaimable. See [profiling and memory checks](verification.md#asset-cooking-and-memory-checks).

### Loading a bundle on demand

The tooling validates a complete source project before emitting the browser index. The index lists content hashes, logical sprite grids, startup paths and startup byte totals. Both preview and static web hosts use this index. Startup reads the manifest, scene definitions, scripts, prefab data and the entry scene's transitive requirements. A registered `ui-<scene>` HUD and the scene atlas count as requirements. Preview also reads registered test documents. Scripts may request additional media during entry.

For a scene transition or dynamic request, residency identifies missing source paths. The browser fetches up to four hashes at a time, coalesces duplicates within a batch and verifies each payload against the BLAKE3 digest in the index. The last committed frame remains visible while simulation waits. A transfer lasting more than 180 ms displays a cancel button. Escape also cancels. A failed transfer offers retry and cancel. A retry processes the same input, including its original calendar value. Writes to state, audio and checkpoints occur once after the complete tick succeeds. A canceled request discards staged payloads. While a transition is pending the preview defers applying a newer revision.

WebAssembly drops transferred source buffers after activation or cancellation. Decoded meshes and images stay until the last owner releases them. HTML and audio bytes belong to active leases. A streamed sound gets a temporary lease for the triggering tick. The web host hands its own copy to the audio decoder. Re-entering a scene may read released assets again, subject to browser caching. Live preview requests only changed documents and needed media on reload.

Before requesting a decode, the runtime checks the source digest, PNG dimensions or mesh layout, and the cumulative residency budget for the requested assets. For startup, scene transitions and live reload, the browser sends admitted PNG and RGM files to a short-lived module worker. It reuses the compiled player Wasm in a separate heap. The worker returns transferable RGBA and vertex buffers with source digests. The runtime verifies each digest, media type and length against the staged source before retrying the pending operation. Cancellation terminates the worker and discards temporary buffers. The player needs no shared memory or separate decoder download.

Browsers without workers decode synchronously. If worker startup or messaging fails, the host finishes the pending batch locally and disables worker creation for the rest of the page. Invalid media still fails the load. Source copies, hashing, result imports, scene activation and GPU uploads can still interrupt the main thread. Startup and reload revalidate the staged inputs on retry. The residency limit excludes temporary copies and the worker heap.

Native cooked replay opens project documents before simulation and uses a bounded worker for on-demand digest reads and PNG/RGM decoding. `BundlePlayer::open` returns a pollable player so a native loop can present its last committed frame while a tick loads. The existing `rgine --project PATH test --scenario NAME --target TARGET` uses this path, releases the authoring project before replay, and reports `bundleReads` plus `bundleStreaming`. The test remains outside the bundle. A target selects cooking settings while simulation runs on the host CPU. Source editing and ordinary headless previews continue to use the complete authoring project.

## Dependency licenses

Rgine uses the MIT license. Runtime, toolchain and platform dependencies must use an explicitly accepted permissive license that allows commercial use, modification and redistribution without requiring downstream games to use a matching free-software license. The current Cargo allow-list is MIT, Apache-2.0, ISC, Zlib, BSD-2-Clause, BSD-3-Clause, CC0-1.0, MIT-0, 0BSD and Unicode-3.0. An unrecognized license blocks the workspace check until reviewed. Browser builds include upstream notices. Rhai's `compact_str` backend avoids its default `smartstring` backend, which is MPL licensed. A pinned check verifies that Cargo's remaining `smartstring` entry is unused by the selected Rhai feature. Review fonts, game content, native SDKs, Python import tools and future providers separately.

## Asset lifetime requirements

- The catalog maps a stable asset ID to source, import settings, dependencies, content hash, and target variants. Cook keys include source/dependency hashes and tool/profile versions. A scene load plan includes both authored required assets and their derived dependencies. Missing required assets produce diagnostics before activation.
- Strong runtime leases represent ownership by a scene, a dynamic consumer, an in-flight operation, or a declared retention policy. Dependencies stay alive while an owning resource needs them. A script-owned lease is released on explicit close or when its instance/scope ends. Weak IDs can locate an asset without retaining it. For preload across a transition, declare an owner, scope/end condition, and budget in data or code. Show every retention owner and reason to tooling.
- When the final lease ends, cancel irrelevant pending work and release CPU memory promptly. Retire GPU resources after submitted work completes and audio resources after last use. Use generation checks to discard stale asynchronous completions. Invalidate and replace cooked versions during reload while live consumers finish with the previous revision. A disk cook cache is distinct from memory residency.
- Instrument resident, pending retirement, staging, and explicitly retained bytes. When a transition temporarily needs both scenes, account for peak memory and either admit the load, stage it within budget, or fail with an explanation while preserving the current scene. Test shared, dynamic, retained, failed-load, and repeated-transition cases.

## Release protection and threat model

Release builds may strip symbols, optimize and obfuscate code, bundle scripts into a compact runtime format, and encrypt selected cooked data or asset packs. Treat these as friction against casual inspection and extraction. A client-controlled game must contain the material needed to run and the logic or key path needed to decrypt its content, so a determined player can inspect runtime behavior or recover data; encryption cannot make client-side code or content undecompilable. Do not place signing credentials, service secrets, or authoritative economy logic in a client build. Use server-side authority for valuable secrets or competitive state. Keep project sources readable and editable in the game repository; protection applies to shipped artifacts. Record enabled protection steps in the build manifest and test that each target can still load content offline where offline play is supported.

## Saves and native services

### Native audio output

The native runtime exposes `AudioMixer` as a device-independent PCM mixer. Decode WAV data and enqueue voices away from the audio callback, then call `render` with a caller-owned interleaved stereo block. Rendering allocates no memory, resamples linearly to the configured output rate, applies equal-power pan and gain, mixes a bounded number of voices, clamps output, and retires completed voices. Invalid or over-limit WAV files fail before a voice is queued. The default decoder accepts mono or stereo, uncompressed 8-bit or 16-bit PCM at 8–384 kHz. An instance bounds voice count at 256 and decoded sample memory at 128 MiB.

Enable the optional Cargo feature `rgine-runtime/audio-device` to use `AudioOutput::open`. It selects the OS default output device through CPAL, supports F32, I16 and U16 device output, and converts mono or multichannel device layouts from the stereo mix. `play_wav` decodes on its caller and hands bounded voices through a nonblocking queue. The callback accepts at most eight queued voice commands per audio block and uses a fixed stack buffer for conversion. Master gain changes apply on the next callback. `clear` schedules all active voices to stop at the next callback. Tests cover gain control, mono, stereo and multichannel output without requiring an audio device. The backend and CPAL are Apache-2.0 licensed. CPAL 0.18.2 declares Rust 1.85 support, below Rgine's 1.89 minimum, and documents Android, iOS, macOS, Windows, Linux and browser backends. This feature currently covers native OS device output. The no-default-feature runtime stays headless and has no CPAL dependency. Device selection, callback scheduling policy, suspend/resume, streaming compressed music, spatial audio, effects, bus routing and real-device checks remain open.

For browser checkpoints, set a stable `save_id` in `game.toml`. A Rhai step can return a complete `checkpoint` object of up to 256 KiB alongside `state`. The browser replaces one IndexedDB slot per save ID and origin. On the next launch, a saved object arrives through `event.input.saved` on an initial step after entry. Keep a payload version in the game and handle missing data. In headless replays, supply `input.saved` explicitly and assert the emitted `/checkpoint`. The browser reports unavailable storage and allows play to continue. This initial bridge covers one snapshot slot. Multi-slot transactions and native host integration remain separate work.

The browser save store also exposes `migrate(slot, version, update)` for atomic synchronous schema upgrades and `replace(slot, version, payload)` for complete versioned snapshots. Migrations reject newer records, and a thrown upgrade leaves the old value intact. Use stable slot names and keep migration callbacks deterministic; do not perform network or asynchronous work inside the callback.

Provide an asynchronous save-slot interface with versioned payloads, transactions, migrations, and explicit failure results. Use embedded SQLite in the app data directory for native players. Use IndexedDB in browsers for the initial save contract, with the same logical slot schema and explicit handling for unavailable/quota-limited storage. Consider SQLite WASM backed by OPFS if a game needs SQLite-specific browser behavior and the browser matrix supports it. Keep runtime saves, project metadata, and tool caches independent. [MDN IndexedDB](https://developer.mozilla.org/en-US/docs/Web/API/IndexedDB_API), [SQLite WASM persistence](https://sqlite.org/wasm/doc/trunk/persistence.md).

Expose lifecycle events and allow games to checkpoint committed state during play, with suspend as an additional opportunity to flush. When a game consumes a claim, store the resulting balance and claim consumption in one transaction, keyed by an operation ID if callbacks or retries can repeat it. Legacy data adapters read source saves, validate the converted state, and mark an import complete only after its destination commits. Keep installed-app upgrade tests tied to the original identity and signing configuration when a game needs to preserve data on upgrade.

Define services by capability, such as achievements or rewarded ads. Opt into the concrete provider per target. Tooling validates configuration and build-time SDK availability. Keep account and signing credentials outside project files. Use fake providers in preview/CI, and expose vendor-neutral status, lifecycle events, and declared fallbacks for unsupported targets. Publish adapter compatibility with engine versions. A game receives a shared adapter fix when it takes the compatible engine update and ships a rebuilt artifact. [Steamworks SDK](https://partner.steamgames.com/doc/sdk).

For rewarded ads, distinguish availability, request acceptance, closure, and confirmed reward. Return a correlated attempt ID and an explicit result for cancel, failure, or unavailable. Use controllable fake results in scripts and test sessions. The game owns its claim rules and commits any confirmed credit through its save transaction.

## Pixel grid, touch controls and scripted 3D

[**Pocket Arcade**](../samples/arcade/README.md) runs all nine scenarios through the same runtime. The sample opts into a logical pixel grid in `game.toml`. Projects that omit `[pixel]` use the ordinary drawing-buffer resolution. [Verdant Reach](../samples/verdant-walk/README.md) demonstrates filtered material atlases, foliage wind, planar water reflections, an animated cascade, directional shadows, metal/roughness lighting, atmospheric scattering and distance fog.

```toml
[pixel]
width = 256
height = 224
lock = "expand"
```

Omit this section for the standard resolution. Both dimensions are configurable positive integers. The browser chooses the largest whole number of device pixels per logical pixel that fits the constrained axes. It centres any remainder. If even 1× cannot fit, the canvas shrinks fractionally with nearest sampling. HUD text and controls use independent CSS coordinates.

| Lock | Result |
| --- | --- |
| `width` | Keep logical width, adapt height and preserve the base horizontal field of view. |
| `height` | Keep logical height, adapt width and preserve vertical field of view. |
| `fit` | Keep both dimensions and add bars where needed. |
| `expand` | Fit the full base area and reveal additional logical pixels along either axis. |

The scene's minimum horizontal field of view can widen the camera for portrait displays. Use `event.viewport` for logical coordinates and safe area insets. Surface pointers map through the same scale and offsets. Clicks in the bars can produce coordinates outside the logical view. A project controls how to fill additional space. The arcade centres the playfield with a finite decorative border around its 2D backgrounds.

Declare a PNG asset ID in the scene's `atlas` field to include it in scene residency. The portable path accepts static images up to 2048 × 2048. The script's optional `sprites` list contains up to 4096 integer rectangles in draw order, each with source x, y, width, height and destination x, y. Source rectangles must lie inside the atlas. The renderer samples nearest texels and alpha blends after opaque geometry.

Use these controls inside a scene HUD. Declare the button action in the manifest. Use CSS to position additional controls and handle safe areas.

```html
<div data-stick="move" data-deadzone="0.14" aria-label="Move"></div>
<button data-button="press" data-action="jump">Jump</button>
```

A `look` stick produces look deltas. A `hold` button repeats its action each simulation step. Each active control captures one pointer, so players can move and act simultaneously. The host clears contacts on cancellation, focus loss, resize and scene replacement.

For 3D scripts, a mesh entity with `movable: true` accepts a frame pose in `poses[entity_id]` with world x, y, z and yaw in degrees. Omitted poses fall back to the authored position and zero yaw. Set `state.hidden[entity_id]` to hide an entity. The renderer retains vertex data on the GPU, updates a small transform buffer and draws each visible moving mesh. A movable mesh requires a registered RGM asset. Its script owns collision and cannot attach static bounds.

An optional frame `camera` array sets world x, y, z, yaw and pitch in degrees. Zero yaw looks down negative Z, positive yaw turns right, and positive pitch looks up. Pitch must stay strictly between −90° and 90°. Use `fixed_camera: true` to disable built-in movement for a scripted rig. Static ray targeting uses the active camera. The sample uses these primitives for tracking jumps, driving and a fixed high-angle arena view.
