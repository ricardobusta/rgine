# Asset import and game migration

Status **Proposed** · Coverage is earned and published per source engine, version range, asset type, and conversion fidelity.

Adapters target explicit source-engine versions and asset types. Validate each route with isolated, engine-owned serialized fixtures covering scene and prefab mapping, mesh import, interactions, data schemas, stable IDs, and save conversion. Publish support only for the versions represented by those fixtures.

Keep content conversion separate from installed-player save migration. The source project and application identity are inputs to a migration plan, not dependencies of Rgine or its shipped tests. Each save adapter consumes a sanitized fixture and reports converted values, unmapped data, and retry behavior.

For node-based formats, resolve scene-relative paths in their owning instance and map them to stable entity references. Preserve shared versus instance-local resources. Test packed scenes, collision shapes, referenced materials, custom shaders, scripts, and serialized references with minimized fixtures. Use standard interchange sources for geometry where available, and record unsupported behavior with an actionable mapping report.

## Conversion pipeline

```text
Source files or source-editor export
    -> versioned adapter and dependency inventory
    -> canonical import record with glTF/GLB and original media where appropriate
    -> validated Rgine scene, prefab, assets and conversion report
    -> target-specific cook
```

Start with glTF/GLB as 3D interchange, lossless source images, and common audio formats. Add KTX2 texture outputs as target support and performance warrant. Use a canonical import record to retain source IDs, hierarchy, transforms, material assignments, animation clips, camera and lighting metadata, dependencies, and data outside the interchange format. Normalize units, axes, color spaces, and texture semantics. Record each transformation that affects fidelity. [glTF 2.0 specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html), [KTX 2.0 specification](https://registry.khronos.org/KTX/specs/2.0/ktxspec.v2.html).

| Source | Proposed first routes | Coverage gate |
| --- | --- | --- |
| Unity | Read existing text-serialized scenes/prefabs and `.meta` GUIDs for explicitly tested subsets. Consume exported GLB, original media, and an optional sidecar emitted by the matching interactive editor. The project has no Unity batch-mode license. Rgine and its CI use checked-in fixtures or existing exports. | Test built-in components, references, prefab overrides, and materials per selected Unity generation and render pipeline. Map unknown types into reports. [Unity serialization settings](https://docs.unity.cn/Documentation/Manual/class-EditorManager.html), [Unity glTFast editor export](https://github.com/Unity-Technologies/com.unity.cloud.gltfast/blob/main/Packages/com.unity.cloud.gltfast/Documentation~/ExportEditor.md). |
| Godot | Parse supported text `.tscn` and `.tres` resources for metadata and nonmesh nodes. Use GLB or editor tools for 3D interchange. | Test node properties, scene instances, external resource references, and animation metadata for selected version families. [Godot GLTFDocument](https://docs.godotengine.org/en/latest/classes/class_gltfdocument.html). |
| Unreal | Consume a matching Unreal editor glTF export plus project-sidecar metadata. Use editor adapters for selected version ranges and features. | Test levels, asset references, transforms, supported material properties, skeletons, and animation. Report Blueprint logic and engine-specific graphs as behavior to port. [Unreal glTF support](https://dev.epicgames.com/documentation/unreal-engine/gltf-file-format-support-in-unreal-engine). |

Maintain an adapter matrix with exact tested versions, required plugins/export paths, mapped features, and fixtures. When an older or unknown format lacks an adapter, offer original media, a standard interchange export, or export from a compatible source editor as inputs. The long-term aspiration is broad version coverage, with support determined by fixtures and real pilot projects.

### Godot text scenes, adapter version 1

The CLI imports the hierarchy and explicit local translations of plain
format-3 `.tscn` scenes. It accepts source files up to 4 MiB inside the
project and stops if the report of any adapter would exceed 64 MiB. The
adapter maps `Node2D.position`, `Node3D.position`, the origin of the
`Node3D.transform` that the Godot editor saves,
and the inherited `position` on common sprite, camera, marker, physics body,
collision, light and tilemap nodes. It retains a finding for each specialized
node's unmapped rendering or behavior, even when its position is imported.
Simple string group lists also become `components.properties.sourceGroups`.
Group-driven behavior is not automatically translated.

2D positions keep Godot's pixel units and downward Y axis, which the report
states once per scene. Rgine adds the positions of all ancestors. Godot stops
at a parent without a position of the same kind, so the report names the nodes
whose placement may differ for that reason. A rotated or scaled `transform`
imports its origin and reports the rest.

It uses node paths as stable keys within the scene. Rename or reparent a
source node and its key changes. The report includes every mapped path in
`sourceIds` and provides name aliases in `ids` for unique names.

```sh
rgine --project . import --adapter godot --adapter-version 1 --source originals/stage.tscn --scene imported --plan
rgine --project . import --adapter godot --adapter-version 1 --source originals/stage.tscn --scene imported --apply
```

Plan returns the proposed batch and actionable findings without modifying
project files. Apply registers the scene and its stub Rhai script in a
recoverable transaction. A project that uses the
[recommended layout](architecture.md#recommended-project-layout) gets
`game/scenes/imported.json` and `game/scripts/imported.rhai`. Others get
`import-imported.json` and `import-imported.rhai` at the root. Pass
`--folder game/puzzle` to use the `scenes/` and `scripts/` folders inside it.
The result reports `scenePath` and `scriptPath`. Pass `--source-hash` and `--revision`
from the plan to require that exact input. Re-import preserves the stub script
and refuses to overwrite a scene that has been edited since the last import.
The existing entry scene and source assets stay intact.

You can move or rename the scene and its script, with
[`rgine move`](architecture.md#creating-and-moving-files) or by hand, and run
the same import again. It follows the registered paths and ignores `--folder`.
The original can move too. The import accepts its new path when the old file is
gone and the bytes are unchanged, so refresh once before editing the original
again. Unity originals are recognised by their asset GUID and can change at the
same time. These rules apply to all three adapters.

Scene instances, resource dependencies, groups, scripts, additional transform
properties, and specialized node behavior require manual mapping. The report
identifies unsupported sections and properties, including multiline values.
It also lists unmapped scene-header attributes and properties inside resource
or connection sections; their values do not disappear without a finding.
Full resource conversion and source release coverage remain open.

### Unity serialized scenes and prefabs, adapter version 1

The CLI reads text `.unity` and `.prefab` files with Python 3.11 or later and
PyYAML 6.0.3. It uses the same parser as the synthetic prefab fixtures. Install
PyYAML in the interpreter's environment or under the checkout's
`.toolchain/python` directory. Set `RGINE_IMPORT_PYTHON` to select a different
interpreter.

```sh
rgine --project . import --adapter unity --adapter-version 1 --source originals/stage.prefab --scene imported --plan
```

Apply with `--apply` using the same transaction and conflict checks as the
Godot adapter. Review the plan and pass its `--source-hash` and `--revision`
when applying it. The source digest covers an adjacent `.meta` file when
present. The import retains the asset GUID and rejects a refresh from a
different GUID. Entity IDs derive from GameObject file IDs. Supported
Transform and RectTransform records supply the local position and parent.

Findings identify nontrivial rotation or scale, UI layout, unresolved prefab
instances and stripped parents, and unsupported components such as game
scripts. They also list other serialized GameObject and transform fields,
component fields, and missing component references. A child of a stripped
prefab parent is imported as an unparented
entity with its original local coordinates. Review that placement before
using it. Asset dependencies, prefab overrides, meshes, colliders, and
behavior are outside this adapter version's conversion scope.
String `m_TagString` and layer indices from 0 to 31 become
`components.properties.sourceTag` and `sourceLayer`. These values remain
source metadata; they do not configure Rgine physics or behavior.
Positions keep Unity's left-handed axes. The report says so when a node has a
nonzero Z, because the scene is mirrored until the project converts it.

### Source metadata in the project

All three adapters write `components.properties` in the imported scene. The
keys are `sourceName`, `sourceGroups`, `sourceTag`, `sourceLayer` and
`sourceExtras`. The engine does not act on them. A script reads them through
`event.target.components.properties`, only for the entity the player targets.
They are not part of the scene state, so replays and saved games do not store
them unless a script copies them. A refresh replaces them with the source
values. It stops without writing if the scene was edited, including these keys.

### Unreal glTF interchange, adapter version 1

The CLI accepts an exported glTF 2.0 scene as `.gltf` or `.glb` up to 4 MiB.
It imports the declared default scene and uses the first scene if no default
is declared. It preserves the parent hierarchy and local translations,
including translation in a column-major matrix. Unknown resources and fields,
required extensions, and nontrivial rotations or scales appear in the report.
The report names asset metadata, the selected scene name, and nodes outside
the selected scene when these cannot be mapped.
Each selected node's glTF `extras` value becomes
`components.properties.sourceExtras`. Its custom meaning remains a finding
for the game to review.
Check descendant placement where a parent had rotation or scale. The adapter
does not decode geometry or open external buffers or images.
[glTF 2.0 scene and container definitions](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html).

```sh
rgine --project . import --adapter unreal --adapter-version 1 --source originals/stage.glb --scene imported --plan
```

An optional sibling `stage.json` supplies export metadata. The sidecar is a
project interchange format. Set `version` to `1` and list known actors in
`nodes`. A record such as `{"node":1,"sourceId":"actor-01","blueprint":"OpenDoor"}`
maps a glTF node index to a stable source ID and records the Blueprint as
behavior to port. Stable source IDs survive node reordering. Nodes without
sidecar entries use IDs based on their glTF indices. A source digest supplied
to `--apply` checks the scene file and sidecar together. Imported scenes use
the shared transaction and re-import conflict checks.

Mesh and material conversion, cameras and lighting, skins, animation, and
real Unreal editor export coverage remain open.

## Deterministic imports and agent assistance

FBX and Blender are planned source formats under M2.16. Include the converter
or installed Blender version, export settings, source digest and resolved
dependency digests in the cook key. Use a pinned, permissively licensed FBX
converter after testing representative exporter versions. Blender integration
uses Blender's maintained glTF exporter from a configured installation and
invokes it with a fixed export profile. Keep paths machine-local and version
the profile in each game. Regenerate on source or dependency changes and
validate the candidate GLB before replacing the last working cooked output.
Playing the exported game uses the cooked assets without the source tools.

- Plan scans produce source inventory, missing dependencies, expected outputs, target schema version, and fidelity findings. Each mapping reports whether it was preserved, approximated, omitted, or requires custom work. Include identifiers, source paths, and a suggested action. Only import content the project is entitled to move and use. Preserve provenance for re-import and review.
- Keep conversion reproducible. Pin the adapter, settings, and mapping definitions. Track stable IDs and source hashes. Re-import preserves IDs and staged user overrides, and reports an explicit conflict if a new source revision touches an overridden field. Apply validated plans transactionally. Invalid or partial files must leave the last successful outputs available.
- An agent can propose component mappings, replace incompatible shader graphs with supported materials, or translate game-specific C#, GDScript, or Blueprint behavior into scripts or Rust modules. Persist mapping decisions as reviewable project files. Validate generated output against schemas and run authored equivalence checks. A normal build reuses those checked-in decisions.
- Use project migration fixtures with named pivots, bounds, material properties, skeletal poses, clip timing, entity references, and scene screenshots. Conversion reports should make small visual or behavioral differences visible to the person deciding whether the port is acceptable.

## Porting a whole game

1. Inventory authored content, scenes, dependencies, runtime behavior, plugins, quality profiles, build targets, and save compatibility needs. Select a representative scene and its core gameplay loop.
2. Capture expected screenshots, input sequences, scores, collisions, animations, and relevant timing from the source project or available build. Import the representative scene and fix mappings with repeatable rules.
3. Translate the core gameplay and replace engine-specific systems with Rgine APIs or service adapters. Run equivalent tests and compare outputs on the target platform.
4. Organize the ported files in the [recommended project layout](architecture.md#recommended-project-layout). Imported scenes can still be refreshed from the source after their files move.
5. Expand to remaining scenes and content, record fidelity gaps, and verify a real export. Treat bespoke save migration, online services, and source-engine plugins as scoped work with their own acceptance tests.

### UI and full-frame parity gate

Before committing to a full port, inventory the source game's title, menus,
HUD, dialogue and overlays. For every claimed target, check support for their
layout, text, images, state bindings, input, focus and safe-area behavior in
the presented player. Shared UI files and passing gameplay replays do not
establish that the UI is drawn or usable on every target. Record unsupported
presentation as an engine blocker before expanding the port. Keep its status
at prototype until the affected target passes, and reproduce reusable gaps
with engine-owned fixtures.

Compare source and port captures of the **complete presented frame**, including
world and UI, at matched scene state, camera, viewport and aspect ratio. Record
the source and engine revisions, target, renderer, resolution and capture path
with each image. A world-only image cannot verify title or HUD parity. The
current MCP `preview_snapshot` GPU capture draws the scene without the browser
HTML layer and needs a host graphics adapter; report either limitation rather
than treating an incomplete or unavailable capture as visual acceptance.
