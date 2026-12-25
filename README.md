# Rgine

[![Engine checks](https://github.com/ricardobusta/rgine/actions/workflows/check.yml/badge.svg?branch=main)](https://github.com/ricardobusta/rgine/actions/workflows/check.yml)

Rgine is an AI-first game engine. Codex or another MCP client should be able to inspect a project, make reviewed changes, preview them, run standalone scenarios, profile performance, and export a build. The runtime is written in Rust and is designed to grow from small 2D projects to high-end 3D workloads through optional modules and platform profiles.

The engine owns its schemas, fixtures, samples, documentation, and tests. The design documents record proposed defaults and open decisions. Read the [contributor and agent rules](AGENTS.md) before changing the engine.

| Document | What it covers |
| --- | --- |
| [Product design](docs/design.md) | Requirements, standalone samples, and staged feature scope |
| [Architecture](docs/architecture.md) | Runtime, module boundaries, scripting, graphics, scenes, UI, assets, saves, and builds |
| [Agent workflow and MCP contract](docs/mcp.md) | Project discovery, edits, preview, tests, profiling, and export through MCP |
| [Asset import and migration](docs/migration.md) | Format conversion, versioned adapters, and behavior mapping |
| [Testing and profiling](docs/verification.md) | Test layers, replay guarantees, profiling commands, and proposed performance budgets |
| [Test suite and implementation handoff](docs/test-plan.md) | Required checks, pending acceptance cases, and a coverage map for every milestone |
| [Implementation checklist](docs/checklist.md) | Ordered work and acceptance gates |
| [Design interview](docs/interview.md) | Open engine decisions and proposed defaults |

Each game project keeps generated local engine data under its ignored `.rgine/` directory, like Unity's `Library`. This includes import/cook caches, temporary staging, build packages, captures, profiles, logs, and MCP edit journals. Original assets and import/build settings stay in the game repository. See the [generated-workspace and asset-cooking contract](docs/architecture.md#per-project-generated-workspace).

Start with the [product design](docs/design.md) and the [design interview](docs/interview.md).

Open the [Rgine Gallery](samples/gallery/README.md) to try seven games and nine small Retro games from one menu. Each game keeps its code and assets in its own folder.

Open [Pocket Arcade](samples/gallery/game/pocket-arcade/README.md) for nine small games, each with its own levels, on a configurable 256 × 224 pixel grid. For a standard-resolution 3D showcase, try [Verdant Reach](samples/gallery/game/verdant-walk/README.md), a first-person walk through a sunlit meadow with a pond, flowers, trees and a waterfall overlook. It is the engine's graphics benchmark and will grow with the renderer. Each scene and camera chooses its own [view style](docs/architecture.md#view-styles), and [Lantern Isles](samples/gallery/game/lantern-isles/README.md), a 3D platformer, draws a pixel-perfect map beside its realistic view.

Play [Sunwake](samples/gallery/game/sunwake/README.md) to try a complete first-person puzzle game with light beams, checkpoints, sound and a deterministic replay. The [sample report](samples/gallery/game/sunwake/report.md) includes export sizes, image checks and CPU timings.

Try [Pocket Orchard](samples/gallery/game/pocket-orchard/README.md) to grow fruit and fill orders on a small island. It also covers capped offline growth, versioned save migration, and deterministic fake service outcomes. Its browser probe checks persistence and reward handling on WebGPU and WebGL2.

Try [Target Run](samples/gallery/game/target-run/README.md) for a shooting stall with moving monsters, wooden obstacles, a combo and a saved best score.

Play [Rush Hour](samples/gallery/game/rush-hour/README.md), and run the traffic lights of a crossing with thousands of people that the engine moves and draws in shared draw calls.

Run [Instance Grid](fixtures/instance-grid/README.md) to measure 256 compatible moving meshes, instanced draw calls, and per-frame transform uploads in native and browser profiles.

Use `rgine --project PATH cook --target web` to prepare [target-specific PNG and WAV variants](docs/architecture.md#project-profiles) in the project's ignored cache. The MCP equivalent is `asset_cook`. Browser exports use these settings automatically. Preview and web builds [fetch scene media on demand](docs/architecture.md#loading-a-bundle-on-demand). Run `rgine --project PATH test --scenario NAME --target web` to replay against cooked files in the native simulator.

Try [scene physics](docs/architecture.md#physics-module-contract) with
`target/debug/rgine --project fixtures/physics test --scenario crossing`.
For browser preview of this fixture, run `tools/build-web physics-2d,physics-3d`
once. The script moves a 2D character through a sensor and observes a 3D
ball landing on an indexed triangle mesh in the next scene.

## Develop against the tests

Run `python3 tools/test-suite.py quick` for the development checks or
`python3 tools/test-suite.py all` for all required local checks. Use
`python3 tools/test-next.py --list` to find a pending feature and run
`python3 tools/test-next.py CASE_NAME` to reproduce it. Pending cases
describe proposed behavior and intentionally fail until implemented.
See the [test plan](docs/test-plan.md) for setup and remaining device checks.

## Start a project

Build the CLI and the browser host as shown below, then create a project next to the engine checkout.

```sh
target/debug/rgine new ../my-game --name "My Game"
target/debug/rgine --project ../my-game preview
```

The new project keeps authored files in `game/`, grouped by type, and generated files in the ignored `.rgine/`. The engine recommends this [layout](docs/architecture.md#recommended-project-layout) and accepts others. `rgine create` adds scenes, scripts, prefabs and HUDs, and `rgine move` moves a file and updates its references.

## Try a scene change while playing

From the engine checkout, build the CLI and browser host once, then open the local URL printed by the preview command.

```sh
tools/cargo build --locked -p rgine
tools/build-web
target/debug/rgine --project fixtures/contracts preview
```

For a game, substitute its directory for `fixtures/contracts`. The preview checks registered files every 100 ms. Save a scene, prefab, Rhai script or HTML HUD to update the running tab. For example, in a portrait window select the fourth column of the sample, then change `data.columns` in `board.json` from 4 to 5. The center coordinate changes and the selection stays put. Restore the value to 4 when done.

For [coordinated edits](docs/mcp.md#editing-several-files-together), use `project_plan_batch` and `project_apply_batch` in MCP or `rgine plan` and `rgine apply` on the CLI. One revision can cover entity placement, parenting, [3D lighting](docs/architecture.md#scene-transforms-and-lighting), prefabs, scripts and HUDs.

Both the web preview and exported player load scene assets on demand. They decode textures and meshes in a worker when supported. Press **Escape** to cancel a pending scene transfer and stay in the previous scene.

Press **F3** in a live preview or add `?stats=1` to see frame timing, GPU pass timing on supported WebGPU devices, triangle count and active CPU/GPU asset sizes. Use `--port 8000` for a stable local URL. Ctrl+C stops the host. The [reload contract](docs/architecture.md#live-browser-preview) explains how to refresh script parameters while preserving player progress. [Local measurements](docs/verification.md#scene-edit-latency) cover the browser and MCP workflows.

## Using an engine checkout with a game project

Keep the game and engine in separate repositories. For local development, sibling checkouts work: configure Codex's MCP server to run the CLI from the engine checkout and pass the game directory as `--project`. The project lockfile pins the canonical engine repository and full Git commit ID; local filesystem paths are ignored. The engine tools operate on that game project without moving its files into the engine repo. See [the MCP connection setup](docs/mcp.md#connection-and-discovery) and [version resolution design](docs/architecture.md#engine-and-project-repositories).

From the engine checkout, `rgine --project ../game link --engine-path .` creates the pin and local Codex MCP configuration. Use `--update-pin` only when intentionally upgrading the engine commit. A dirty checkout needs the explicit `--allow-engine-override` flag for development work. Mark local browser playtests with `export --development`; release exports require the exact clean commit in `rgine.lock`.

`rgine engines list` shows every engine version on this computer, its size and the projects that use it. `rgine engines clean --apply` frees the space of old builds without breaking those games, and `rgine engines prune --apply` removes the versions that no project uses. See [installed engines](docs/architecture.md#installed-engines).

Run `tools/check` for formatting, license review, Clippy, runtime contracts, and MCP integration. Use `tools/build-web` to build the portable browser runtime. For local iteration, `rgine export --development` writes to `.rgine/builds/web` by default; add `--itch` to create `.rgine/builds/itch-html5.zip` with `index.html` at the ZIP root. See the [web and itch.io target](docs/architecture.md#graphics-and-export-targets) and [license policy](docs/architecture.md#dependency-licenses) before adding a dependency.

Run `python3 tools/build-manager.py ../game` to browse and launch built games
or start a build with a named profile or custom options. See the
[desktop build manager](docs/architecture.md#desktop-build-manager).
