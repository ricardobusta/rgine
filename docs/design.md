# Product design

Status **Draft for interview** · A requirement comes from the project brief. A proposed default can change after the interview or a technical feasibility check.

## Requirements

- **AI-first development.** Use agents to build the engine and make agent-driven game development a supported workflow. A game exposes its conventions, scenes, module APIs, tests, and build targets through MCP. Engine interfaces should favor explicit schemas, examples, actionable diagnostics, and small changes that an agent or human can review.
- **Fast gameplay iteration.** Developers can change scripts, UI, and common scene properties during a running preview. The workflow can inspect live state, advance the simulation, replay inputs, and capture visual evidence. Engine changes can use the same CLI and automated verification.
- **Efficient and composable runtime.** Favor a Rust core, GPU backends appropriate to each target, and explicit CPU, GPU, memory, and package-size measurements. Games select the modules and quality profiles they ship. Plan for simple casual games and high-end 3D production workloads on the same project model.
- **Separate engine and game repositories.** A project pins the engine by canonical repository plus full Git commit ID. For development, the engine and game can be sibling checkouts, with Codex connected to the engine MCP server for that explicit project path. Machine-local checkout paths stay out of the portable project; exported games bundle their selected runtime and modules.
- **Commercial-friendly open source.** Prefer open-source dependencies under permissive licenses that allow commercial use and modification without requiring games or downstream changes to adopt a free-software license. Keep license metadata and required notices with each shipped target.
- **Cross-platform exports.** Target Windows, macOS, Linux, Android, iOS, and web. Validate practical device and browser coverage. Allow each target profile to declare capabilities, asset formats, and budgets.
- **Web distribution.** Produce a self-contained HTML5 ZIP that can be uploaded to itch.io and played in the browser, with relative asset paths, a root `index.html`, capability fallbacks, and a tested startup path.
- **Game systems.** Grow support for 2D and 3D rendering, lighting, input, UI, physics, audio, animation, effects, save data, and production content workflows. Provide optional engine-managed adapters for services such as Steamworks and mobile ads.
- **Scene and UI authoring.** Make scene composition easy to write, inspect, and live-preview. Use HTML and CSS concepts and source syntax for UI so agents can reuse familiar authoring patterns. Scenes declare required and streamed assets, lighting, and scene composition.
- **Predictable asset lifetime.** Release unused scene and dynamically loaded assets automatically. Make intentional retention explicit, inspectable, and subject to memory budgets.
- **Local generated data.** Keep imported/cooked caches, temporary files, profiles, logs, captures, and builds in a per-game ignored `.rgine/` workspace. Preserve originals and all settings needed to regenerate those outputs in version control.
- **Build protection.** Make shipped code and data harder to inspect through platform-appropriate stripping, obfuscation, and selective encryption, while documenting that client builds cannot be made impossible to reverse engineer.
- **Migration.** Import standard asset formats and build versioned routes from Unity, Godot, and Unreal. Use AI to assist mapping and rewriting project-specific behavior, with conversion reports and tests that show what survived the port.

## Standalone engine sample

Acceptance samples and fixtures are authored for the engine and stay self-contained. The first interactive sample should exercise scene transitions, movement, interaction, UI, audio, saves, asset ownership, and the Codex edit-preview-test-export loop using engine-owned content. Test fixtures use generated geometry, synthetic data, and permissively licensed dependencies.

The first public workflow candidate is a macOS development preview and a browser export, with Linux headless CI. Use macOS for the fastest local feedback in the current workspace. Use the web early to test portability of scripting, rendering, input, audio, and saves while the interfaces are still easy to change. Pick the next native export in the interview. The first technical milestone also compiles and runs a smoke program on Windows Vulkan, Android, and iOS so target-specific constraints surface early.

The first playable milestone passes when the standalone sample runs on the first target and a developer can use Codex to change an interaction rule or restyle the HUD, review the diff, reload the preview, replay the route, inspect the results, and export the build. Failed validation preserves the last working preview. Test save round trips and explicit asset retention in fixtures. [Implementation checklist](checklist.md).

## Standalone test portfolio

- A responsive 2D layout sample checks pointer and touch input, safe-area changes, localization, and save migration.
- [Target Run](../samples/target-run/README.md) checks aiming, cooldowns, hits, score transitions, scheduled reuse of scene entities, pause/retry, and browser score persistence.
- [Signal Vault](../samples/signal-vault/README.md) checks ordered first-person
  interactions, a gate with a lift animation and a persistent collision change,
  portrait HUD feedback, and conversion from an authored layout.
- [Pocket Orchard](../samples/pocket-orchard/README.md) checks controlled clocks, durable claims, capped offline accrual, versioned save migration, and fake service outcomes. A representative instanced workload and physical-device profiling remain open.
- A first-person interaction sample checks hierarchy, object references, inventory conditions, door motion, and feedback through a complete route.
- [Instance Grid](../samples/instance-grid/README.md) measures shared mesh/material batching and changed-transform uploads across native rendering and WebGPU/WebGL2 previews.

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
