# Product design

Status **Draft for interview** · A requirement comes from the project brief. A proposed default can change after the interview or a technical feasibility check.

## Requirements

- **AI-first development.** Use agents to build the engine and make agent-driven game development a supported workflow. A game exposes its conventions, scenes, module APIs, tests, and build targets through MCP. Engine interfaces should favor explicit schemas, examples, actionable diagnostics, and small changes that an agent or human can review.
- **Fast gameplay iteration.** Developers can change scripts, UI, and common scene properties during a running preview. The workflow can inspect live state, advance the simulation, replay inputs, and capture visual evidence. Engine changes can use the same CLI and automated verification.
- **Loud failures in development.** Treat this as a core engine behavior for the engine and its games. During development a failure crashes the game and produces readable logs, so errors cannot go unnoticed. "Loud" means impossible to miss, not audible. Never handle an error silently.
- **Graceful failures in release.** Release builds still track failures, and show the player an error message instead of closing without explanation. [Failure handling](architecture.md#failure-handling).
- **Error window.** On desktop, mobile and web, capture errors in logs and show them in a window the user can dismiss. Dismissing it resumes the game, which suits an isolated failure. If the failure persists, the window appears again. Its text can be copied to find the cause. Release builds may lack code metadata and should still identify the error as far as possible.
- **Performance before logging.** Game performance comes first. Logging must not add noticeable overhead.
- **Efficient and composable runtime.** Favor a Rust core, GPU backends appropriate to each target, and explicit CPU, GPU, memory, and package-size measurements. Games select the modules and quality profiles they ship. Plan for simple casual games and high-end 3D production workloads on the same project model.
- **Separate engine and game repositories.** A project pins the engine by canonical repository plus full Git commit ID. For development, the engine and game can be sibling checkouts, with Codex connected to the engine MCP server for that explicit project path. Machine-local checkout paths stay out of the portable project; exported games bundle their selected runtime and modules.
- **Commercial-friendly open source.** Prefer open-source dependencies under permissive licenses that allow commercial use and modification without requiring games or downstream changes to adopt a free-software license. Keep license metadata and required notices with each shipped target.
- **Cross-platform exports.** Target Windows, macOS, Linux, Android, iOS, and web. Validate practical device and browser coverage. Allow each target profile to declare capabilities, asset formats, and budgets.
- **Web distribution.** Produce a self-contained HTML5 ZIP that can be uploaded to itch.io and played in the browser, with relative asset paths, a root `index.html`, capability fallbacks, and a tested startup path.
- **itch.io first on web.** Treat itch.io as the foremost web publishing destination.
- **Consoles.** Support game consoles in addition to desktop, mobile and web. No console target exists yet. [Approach](architecture.md#closed-platforms).
- **2D and 3D range.** Support games from 2D pixel art with a pixel-perfect camera to realistic 3D with global illumination and sophisticated shaders. [Tiers](architecture.md#rendering-tiers).
- **Mixed visual styles.** One game can contain both pixel-perfect and realistic scenes. The choice does not belong to the whole game. [Contract](architecture.md#view-styles).
- **Local play.** Support local games played with mouse, keyboard and controllers.
- **Global and per-player input.** Let a game read input from all players together, for example to control menus, and read each player separately, so each controller drives its own elements in a local multiplayer game.
- **Virtual controller.** Let each game define what each input does and map those inputs to real devices such as a joystick or keyboard. Support at least two remapping styles. The "PC" style can map any input to any key or button. The "console" style supports one or more specific controllers and lets the player swap inputs between positions. [Contract](architecture.md#virtual-controller-and-remapping).
- **Online multiplayer.** Support online games over peer-to-peer connections and with dedicated servers. Implementation is [deferred until a game needs it](#deferred-until-a-game-needs-them). [Groundwork](architecture.md#players-and-online-readiness).
- **Game systems.** Grow support for 2D and 3D rendering, lighting, input, UI, physics, audio, animation, effects, save data, and production content workflows. Provide optional engine-managed adapters for services such as Steamworks and mobile ads.
- **Scene and UI authoring.** Make scene composition easy to write, inspect, and live-preview. Use HTML and CSS concepts and source syntax for UI so agents can reuse familiar authoring patterns. Scenes declare required and streamed assets, lighting, and scene composition.
- **Predictable asset lifetime.** Release unused scene and dynamically loaded assets automatically. Make intentional retention explicit, inspectable, and subject to memory budgets.
- **Platform-scheduled asset loading.** A game requests all independent resources it needs and waits for the set at an explicit synchronization point; it does not choose a worker count. The engine delegates scheduling to the platform runtime and OS where possible, while enforcing memory budgets and cancellation. Activate a scene only after all required results are ready, without blocking the active frame; preserve deterministic commits and a single-thread fallback.
- **Script scheduling.** Offer scene-owned timers and resumable sequences for gameplay timing, procedural animation and waiting for asynchronous asset requests. Let scripts start independent requests and resume after all required results arrive. Bound active work and clean up pending sequences when their owner ends.
- **No garbage collection.** Engine and game code run without a tracing garbage collector. The browser's own collector for host JavaScript is outside the engine's control.
- **No leaks.** Memory and loaded resources must not leak. Release resources when they are no longer used, and allow longer retention to optimize loading flows. [Rules](architecture.md#memory-rules).
- **Organized game files.** Let games keep assets and source files in folders by type instead of the project root. [Recommended layout](architecture.md#recommended-project-layout).
- **Local generated data.** Keep imported/cooked caches, temporary files, profiles, logs, captures, and builds in a per-game ignored `.rgine/` workspace. Preserve originals and all settings needed to regenerate those outputs in version control.
- **Build protection.** Make shipped code and data harder to inspect through platform-appropriate stripping, obfuscation, and selective encryption, while documenting that client builds cannot be made impossible to reverse engineer.
- **Migration.** Import standard asset formats and build versioned routes from Unity, Godot, and Unreal. Use AI to assist mapping and rewriting project-specific behavior, with conversion reports and tests that show what survived the port.

### Accepted decisions

- **Consoles.** Define the platform interfaces now. Port to each console after an agreement with its vendor, with platform SDK code in private repositories. [Contract](architecture.md#closed-platforms).
- **Global illumination.** Use precomputed lighting on web and mobile, and dynamic global illumination on desktop and consoles. [Tiers](architecture.md#rendering-tiers).
- **View style per camera.** Set pixel-perfect or realistic on each camera, with an optional scene default. The developer required mixing both in one game and left the granularity open. The per-camera choice is an engine design decision and can change. [Contract](architecture.md#view-styles).
- **Material shaders.** Games can supply their own material shaders. The engine still owns render passes, and user-scriptable render pipelines stay out of scope.
- **Native game modules.** Games can use Rust modules in addition to scripts. [Contract](native-game-modules.md).
- **Players and match state.** Key input by player and separate shared match state from what belongs to each screen. [Contract](architecture.md#players-and-online-readiness).
- **Failures and logs.** Follow the [failure handling contract](architecture.md#failure-handling). Rejected live edits show the error window and keep the last working version. Release logs stay on the device unless the game enables sending and the player consents.
- **Memory.** Set asset limits per platform, end conditions for retained assets and protection from script reference cycles, and run a 30-minute leak test. [Rules](architecture.md#memory-rules).
- **Sprites.** Support rotation, scale, flip, tint, opacity and multiple atlases per scene. [Contract](architecture.md#sprite-contract).
- **Realistic materials.** Support smooth normals, normal maps, multiple PBR materials per scene, HDR with tone mapping and shadows for local lights. [Contract](architecture.md#realistic-materials).
- **itch.io acceptance.** Count a web feature as complete only after it runs in a hosted itch.io draft on WebGPU and the WebGL2 fallback. Reject packages that contain a file above 200 MB.

### Open requirement details

- Choose which console families to support and in what order.
- Review the [adopted input defaults](architecture.md#virtual-controller-and-remapping), which can still change.

## Standalone engine sample

Acceptance samples and fixtures are authored for the engine and stay self-contained. The first interactive sample should exercise scene transitions, movement, interaction, UI, audio, saves, asset ownership, and the Codex edit-preview-test-export loop using engine-owned content. Test fixtures use generated geometry, synthetic data, and permissively licensed dependencies.

The first public workflow candidate is a macOS development preview and a browser export, with Linux headless CI. Use macOS for the fastest local feedback in the current workspace. Use the web early to test portability of scripting, rendering, input, audio, and saves while the interfaces are still easy to change. Pick the next native export in the interview. The first technical milestone also compiles and runs a smoke program on Windows Vulkan, Android, and iOS so target-specific constraints surface early.

The first playable milestone passes when the standalone sample runs on the first target and a developer can use Codex to change an interaction rule or restyle the HUD, review the diff, reload the preview, replay the route, inspect the results, and export the build. Failed validation preserves the last working preview. Test save round trips and explicit asset retention in fixtures. [Implementation checklist](checklist.md).

## Standalone test portfolio

The [Rgine Gallery](../samples/gallery/README.md) holds the samples below in one project with a menu. Signal Vault and Instance Grid are fixtures.

- A responsive 2D layout sample checks pointer and touch input, safe-area changes, localization, and save migration.
- [Target Run](../samples/gallery/game/target-run/README.md) checks aiming at moving meshes, cover, reuse of scene entities, waves, score transitions, pause/retry, and browser score persistence.
- [Sunwake](../samples/gallery/game/sunwake/README.md) checks puzzles, targeting, a door with a collision change, sound and saved progress through a complete route.
- [Lantern Isles](../samples/gallery/game/lantern-isles/README.md) checks platforming, mesh frames, a following camera and a pixel-perfect map beside a realistic view.
- [Ember Depths](../samples/gallery/game/ember-depths/README.md) checks fast first-person movement, mouse capture, many enemies and shots driven by one script, and meshes with baked light.
- [Rush Hour](../samples/gallery/game/rush-hour/README.md) checks crowds of thousands of figures.
- [Verdant Reach](../samples/gallery/game/verdant-walk/README.md) is the graphics benchmark. Every graphics feature must be used and measured there.
- [Signal Vault](../fixtures/signal-vault/README.md) checks ordered first-person
  interactions, a gate with a lift animation and a persistent collision change,
  portrait HUD feedback, and conversion from an authored layout.
- [Pocket Orchard](../samples/gallery/game/pocket-orchard/README.md) checks controlled clocks, durable claims, capped offline accrual, versioned save migration, and fake service outcomes. A representative instanced workload and physical-device profiling remain open.
- A first-person interaction sample checks hierarchy, object references, inventory conditions, door motion, and feedback through a complete route.
- [Instance Grid](../fixtures/instance-grid/README.md) measures shared mesh/material batching and changed-transform uploads across native rendering and WebGPU/WebGL2 previews.

Build each sample and its tests from engine-owned content. Keep acceptance criteria focused on the engine contract so individual sample themes do not become runtime dependencies.

## Scope by milestone

| Area | Initial standalone sample | Production foundation | Long-term engine scope |
| --- | --- | --- | --- |
| Gameplay | First-person kinematic movement, 3D colliders and ray queries, input actions, scripts, prefabs and scene transitions | Complete several standalone routes for data-driven puzzles, scheduled action, and accelerated progression. Extend physics, animation, audio mixing and streaming, and debug tools. | Navigation and game AI tooling, networking and replication as product needs dictate |
| Rendering | Static meshes, camera, basic forward lighting and materials, text and UI compositing | Portable sprites and tilemaps, 2D lighting, directional, point and spot lights, mobile instancing, skeletal animation and shadows, and bounded CPU particles | Area lights, baked lightmaps, light and reflection probes, global illumination, post-processing, GPU particles and VFX, large-world streaming, LOD, occlusion culling, and additional batching modes |
| Content | Text scenes, HTML/CSS UI, standard image/audio import, and basic previews | Game-defined data tables, responsive safe-area UI and international typography, asset inspectors, reusable prefabs, lighting and scene composition tools | Collaborative content workflows, world and terrain authoring, high-volume cooking and distributed builds when needed |
| Exports | macOS and web with early cross-target smoke tests | Installable or hostable builds on all six target families and hardware/browser validation | Production distribution workflows and store integrations selected per game |
| Platforms and services | Native SQLite and browser save-slot fixtures with fake host services | Save upgrades and offline transactions, accessibility, rewarded ads, platform reviews and diagnostics. Use game priorities to sequence providers, including Steamworks. | Additional SDKs, cloud saves, and commerce driven by shipping requirements |
| Migration | Standard interchange import and source-engine schema fixtures | Establish tested version adapters for Unity, Godot, and Unreal using isolated compatibility fixtures | Expand legacy versions and project migration support through versioned adapters |

The rendering capabilities in this table are part of the engine roadmap. The
engine owns the render pipeline. Games and MCP clients configure lighting,
materials, effects and quality through typed project data and commands.
User-scriptable render pipelines and dedicated visual graph editors for
shaders, render passes and VFX are outside the current scope.

The AAA goal informs module boundaries, asset identity and streaming, profiling,
and content tooling from the start. A representative pilot will determine
algorithms, target profiles, budgets and implementation order for the advanced
features.

### Engine features in scope

- **Character IK.** Add runtime inverse kinematics for 3D characters, with
  foot placement on uneven ground as the first acceptance case. Cinematic
  timelines, visual animation graphs, and broader procedural rigging can wait
  for a game requirement.
- **Audio variation.** An audio entry can reference one clip or multiple
  alternative recordings. Games can set volume and pitch ranges. The runtime
  chooses the clip and playback values for each cue and exposes the choices
  to previews and replays.
- **Reusable UI.** Add widgets and layout primitives when a game first needs
  them. Put reusable behavior in the engine with standalone tests. Keep
  styling, specific layout and game rules in the game.
- **Physical controls.** Publish a tested gamepad and joystick compatibility
  matrix. Add in-game rebinding for gameplay actions using keyboard keys and
  controller buttons, with saved player preferences.
- **3D source assets.** Accept FBX models and convert supported content through
  a pinned converter to GLB. Let projects configure installed Blender to
  export registered `.blend` files to GLB. A source change invalidates and
  regenerates the derived asset for preview or cooking.

### Deferred until a game needs them

- Multi-window display management and VR input.
- Interactive profiler timeline, allocation snapshots, draw-call stepping,
  a physics debugger, filterable stack traces, and native debugger attachment.
- Compound colliders, authorable joints and constraints, general shape casts
  and overlap queries, cloth and soft bodies, and physics material combine modes.
- Gameplay navigation and perception, including NavMesh baking and dynamic
  updates, A*, steering and avoidance, off-mesh links, and vision and hearing
  sensors.
- Real-time multiplayer, including transports and relays, spawning and RPCs,
  state synchronization, prediction and rollback, dedicated and listen servers,
  peer hosting, lobbies, matchmaking, leaderboards, and voice chat. Use an online
  game to define the first transport, authority model and determinism targets.
  Both peer-to-peer and dedicated-server play are required capabilities once this
  work starts. The first game chooses which one ships first.

### Build and debug tooling

- Use ADB to inspect the running game on an authorized Android device or
  emulator. Capture app-scoped logs, CPU and memory data, and available timing
  evidence. Use physical devices for release performance budgets.
- Define named build profiles in each game project. Profiles select target
  platforms, development or release mode, optional features, and per-target
  settings. The CLI, MCP, and a future desktop build manager share one build
  API. The manager opens a project, lists its build artifacts and settings,
  launches a compatible build, and starts a new build from a selected profile.
- Add an opt-in debug build with a live scene hierarchy sidebar. Select an
  object to inspect its parameters and make temporary changes to its position
  or active state. Keep runtime changes distinct from authored source edits.
  Ordinary packages omit the inspector and its runtime hooks.

## Design principles for agent-built code

- Schemas and maintained examples define what agents can change. Generate schema references, script API declarations, and MCP descriptions from the same definitions where practical.
- Changes to engine behavior carry a regression fixture at the layer that observes it. Changes crossing runtime, tool, or export boundaries are verified through the relevant public entry point.
- Keep editable project files in version control. Build and import outputs are generated from pinned inputs. Preview changes should be traceable to a source revision.
- Resolve an engine checkout from the project's commit pin. Never silently substitute a newer engine commit; show deliberate local overrides in preview, test, and export provenance.
- Keep the shipped runtime runnable offline for local-only games. AI models and MCP tooling belong to development. A game may opt into online services through its own modules.

The first milestone uses Codex/CLI and live preview for project changes; a visual editor is deferred. When added, the editor should expose scene and UI authoring through the same schemas, validation, revision control, and MCP commands rather than creating a separate project format.
