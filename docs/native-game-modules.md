# Native game modules: version 1 contract

M2.30 design only. No module loader or game module is implemented yet. Rhai
remains the default for game rules. A game may opt into Rust for a bounded,
performance-critical system while the engine retains control of the fixed tick,
asset ownership, saves, replay and platform services. Game code stays in the
game repository; the engine and its samples never depend on a particular game.

## Declaration and build boundary

- `game.toml` declares a stable module ID, a crate path inside the game
  repository, a versioned interface (`v1`), a state schema version, the scenes
  that use it and any requested engine capabilities. Paths are validated under
  the game root. A scene invokes a declared module in a fixed order alongside
  its Rhai script; no module is found by scanning the filesystem at runtime.
- `rgine.lock` continues to pin the canonical engine repository and full
  commit ID. The game commits its module source, its Cargo lockfile and its
  target feature selection. Development reports an explicit engine override or
  dirty state. Release requires the exact clean engine pin and a clean game
  source revision. Build receipts name both revisions and the module IDs.
- The CLI resolves the selected project and generates build glue under the
  game's ignored `.rgine/` directory. It compiles the declared game crate and
  the pinned engine together for each requested target and profile. The game
  does not patch the engine workspace or require a global Rgine install.
  Modules are statically linked into the selected player; runtime dynamic
  libraries, downloaded code, JIT and native plugin discovery are outside v1.
- Native targets use their target triples: Windows, macOS, Linux, Android and
  iOS. The web target compiles the same Rust crate for
  `wasm32-unknown-unknown` into the player WebAssembly module. WebGPU and
  WebGL2 use that same simulation code. Conditional compilation may adapt
  presentation, but authoritative state transitions must have the same result
  on every target. A target lacking a required capability fails at build time
  with the module ID and missing capability; it is never silently omitted.
- A [console port](architecture.md#closed-platforms) links the same modules
  statically through its private toolchain and the `rgine-host` crate. No
  console toolchain has built the engine yet, so v1 only keeps the interface
  free of platform types and dynamic loading.
- `rgine test`, MCP replays and previews run a project inside engine programs
  that contain no game code. The build glue must also produce a headless runner
  and a preview player with the declared modules, or these commands must reject
  the project with a clear diagnostic. They never skip a module.
- Development builds retain actionable module source locations and an
  unstripped or separate debug image. Release packages omit debug symbols and
  game source, retain notices, and report their module set. Matching symbols
  and the module source revision stay outside the package for error lookup.
  Optional systems and dependencies must disappear when no scene uses them.

## Public API and tick transaction

Introduce a small `rgine-module-api` crate at interface version 1. Its public
types use owned, bounded, serializable data rather than engine internals or
native handles. A module registers a constructor by stable ID and implements
these operations:

```rust
trait GameModuleV1 {
    fn update(&self, input: TickInputV1, state: StateV1)
        -> Result<TickOutputV1, ModuleErrorV1>;
    fn migrate(&self, from_version: u32, saved: StateV1)
        -> Result<StateV1, ModuleErrorV1>;
}
```

`TickInputV1` contains the fixed tick number, the script phase (`enter`,
`reload` or `step`), ordered player actions, the scene's stable IDs, declared read-only
observations and a deterministic random stream derived from the session seed,
module ID and tick. It has no wall clock, filesystem path, raw pointer, GPU
handle or mutable engine reference. Modules take part in `update`, so a scene
with a [`view` function](architecture.md#match-state-and-view) gives them no
viewport, pointer or locale and rejects camera and sound requests from them.
`StateV1` is a size-limited JSON-compatible
value with a schema version. `TickOutputV1` contains the next state and a
bounded list of typed commands: state changes, checkpoint requests and
presentation requests already available to scripts. The API specifies units,
ordering, numeric limits and validation errors. Engine code checks every
command and the output size before applying anything.

The engine calls modules in declared order within one fixed-tick transaction.
It snapshots the state, supplies the same committed observations to Rhai and
Rust participants, validates their outputs, then commits them together in a
documented order. A rejected output commits no module state, checkpoint,
resource lease or external effect. Presentation commands are dispatched only
after commit. A module cannot call platform services directly through this
API; requests go through optional, declared engine capabilities and test
doubles. CPU time, command count, state size and memory use are profiled per
module. Command count and serialized sizes have fixed limits that reject a tick
the same way on every device. CPU time and process memory vary between devices,
so they are reported and checked by profiling and never decide a tick's result.
The engine cannot interrupt a native module that does not return.

## Failure, saves and replay

- A returned `ModuleErrorV1` has a stable code, module ID and phase. It follows
  the existing recoverable error path and reports the build ID, scene, tick and
  seed. Invalid output, exceeded fixed limits and a failed migration reject the
  transaction and preserve the last committed state and save. Development
  reports a useful source location; release errors resolve through the
  separately kept symbol archive.
- Rust panic is a defect, never a normal module result. Native builds catch a
  supported unwind at the module boundary, discard that tick and report
  `RG-PANIC`. As with [any Rust panic](architecture.md#after-the-error-window-is-dismissed),
  the session cannot resume; restart and quit remain. A target or build that cannot unwind, including a WebAssembly
  build without tested unwind support, must fail closed: stop the current
  session, keep the last transactional checkpoint and report the build ID for
  diagnosis. It must not claim same-session recovery after a trap. No unwind
  crosses a C, platform or WebAssembly host boundary.
- Saves store the module ID, interface version, state schema version and
  bounded state value in the existing transactional checkpoint. Restore
  verifies the exact module set before play. `migrate` is deterministic,
  versioned and tested from every supported older schema; a failed or newer
  save remains untouched. Compatible Rhai and HUD edits may still hot reload.
  Changing a compiled module requires a player rebuild and session restart,
  with a save migration when its state schema changes.
- Replays record the same seed, tick inputs, ordered module IDs, interface and
  schema versions, and committed state/command digests. CLI replay rejects a
  module source or version mismatch and compares authoritative snapshots tick by tick
  across native and web. Module output cannot depend on thread scheduling,
  host locale, wall time or nondeterministic platform calls. Randomized hash
  map order and platform math functions such as `f32::sin` can also differ
  between targets, so v1 needs engine-supplied replacements and a test for them.

## Permissions and security boundary

Engine capabilities are deny-by-default and declared per module. The first
version should allow only deterministic scene observations and typed
presentation/checkpoint commands. Later storage, network or SDK requests need
separate interfaces, user-visible project configuration and offline test
doubles. A compiled native Rust crate runs in the player's process: an API
capability list does not sandbox arbitrary Rust or its dependencies. V1 accepts
trusted game-authored modules, reviews transitive licenses and forbids secrets
in client builds. Untrusted mods require a separately designed isolation
boundary. Browser sandboxing does not make module code or data secret.

## Minimal engine-owned example and acceptance gate

An engine-owned fixture declares `counter` for one scene. Its state is
`{version: 1, count: 0}`. On an `increment` action it returns `count + 1`; on
`save` it requests a checkpoint. No other tick changes state. A deliberately
invalid output returns a module error before any state or save change.

Proposed game declaration and update logic, shown to define the interface
rather than as code that compiles today:

```toml
[[modules]]
id = "counter"
crate = "modules/counter"
interface = "v1"
state_version = 1
scenes = ["room"]
capabilities = ["checkpoint"]
```

```rust
fn update(&self, input: TickInputV1, state: StateV1)
    -> Result<TickOutputV1, ModuleErrorV1> {
    let mut count = state.count()?;
    if input.action("increment") { count += 1; }
    let mut output = TickOutputV1::state(json!({"version": 1, "count": count}));
    if input.action("save") { output.request_checkpoint()?; }
    Ok(output)
}
```

The implementation milestone must demonstrate that fixture on native and web:
identical 120-tick replay snapshots and saved values, restoration in a fresh
session, deterministic v1-to-v2 migration, rejection of a newer save, failure
rollback, a panic report with the documented target-specific outcome, a
missing-capability build error, and a package that contains only the declared
module and required notices. Test both browser backends and the native targets
claimed by the build. Record build profile, engine and game revisions, target,
module set, package size and any untested devices. Do not tick M2.30 until
these gates pass.

The owner accepted the decisions behind this contract on 2026-12-24. They are in
[the design interview](interview.md#native-game-module-decisions).
