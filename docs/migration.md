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

## Deterministic imports and agent assistance

- Plan scans produce source inventory, missing dependencies, expected outputs, target schema version, and fidelity findings. Each mapping reports whether it was preserved, approximated, omitted, or requires custom work. Include identifiers, source paths, and a suggested action. Only import content the project is entitled to move and use. Preserve provenance for re-import and review.
- Keep conversion reproducible. Pin the adapter, settings, and mapping definitions. Track stable IDs and source hashes. Re-import preserves IDs and staged user overrides, and reports an explicit conflict if a new source revision touches an overridden field. Apply validated plans transactionally. Invalid or partial files must leave the last successful outputs available.
- An agent can propose component mappings, replace incompatible shader graphs with supported materials, or translate game-specific C#, GDScript, or Blueprint behavior into scripts or Rust modules. Persist mapping decisions as reviewable project files. Validate generated output against schemas and run authored equivalence checks. A normal build reuses those checked-in decisions.
- Use project migration fixtures with named pivots, bounds, material properties, skeletal poses, clip timing, entity references, and scene screenshots. Conversion reports should make small visual or behavioral differences visible to the person deciding whether the port is acceptable.

## Porting a whole game

1. Inventory authored content, scenes, dependencies, runtime behavior, plugins, quality profiles, build targets, and save compatibility needs. Select a representative scene and its core gameplay loop.
2. Capture expected screenshots, input sequences, scores, collisions, animations, and relevant timing from the source project or available build. Import the representative scene and fix mappings with repeatable rules.
3. Translate the core gameplay and replace engine-specific systems with Rgine APIs or service adapters. Run equivalent tests and compare outputs on the target platform.
4. Expand to remaining scenes and content, record fidelity gaps, and verify a real export. Treat bespoke save migration, online services, and source-engine plugins as scoped work with their own acceptance tests.
