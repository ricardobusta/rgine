# Native game modules, interface version 1

A game can move a bounded, performance-critical system from Rhai to Rust. The
engine compiles the game's crates into every program that runs the game: the
test runner, the browser player and the native players. Rhai remains the
default for game rules. Modules live in the game repository, and the engine and
its samples never depend on a particular game.

Measure first with `rgine profile`. A module costs a Rust toolchain, longer
builds and a player build for each target, so use one only for a system that
a script cannot run fast enough.

The project owner [accepted the decisions](interview.md#native-game-module-decisions)
behind this contract on 2026-12-24.
[What has run](verification.md#native-game-modules) lists the evidence and the
targets that nobody has tested yet.

## Add a module

1. Create a crate in the game, for example `game/modules/counter`, that depends
   only on the version of the interface:

   ```toml
   [package]
   name = "counter"
   version = "0.1.0"
   edition = "2024"
   publish = false

   [dependencies]
   rgine-module-api = "1"
   ```

2. Implement the rules in `src/lib.rs`:

   ```rust
   use rgine_module_api::{
       GameModuleV1, ModuleErrorV1, StateV1, TickInputV1, TickOutputV1, export_module, json,
   };

   #[derive(Default)]
   struct Counter;

   impl GameModuleV1 for Counter {
       fn update(&self, input: TickInputV1, state: StateV1) -> Result<TickOutputV1, ModuleErrorV1> {
           let count = state.whole("count").unwrap_or(0) + u64::from(input.action("increment"));
           let mut output = TickOutputV1::state(json!({"count": count}));
           if input.action("save") {
               output.request_checkpoint()?;
           }
           Ok(output)
       }
   }

   export_module!("counter", state_version = 1, Counter);
   ```

3. Declare it in `game.toml`:

   ```toml
   [[modules]]
   id = "counter"
   crate = "game/modules/counter"
   interface = "v1"
   state_version = 1
   scenes = ["room"]
   capabilities = ["checkpoint"]
   ```

4. Run `rgine modules build`, then `rgine test --scenario NAME`.
5. Before an export or `rgine preview`, run
   `rgine modules build --target web`, or name another target.

Read a module's state in Rhai with `event.modules.get("counter")`. The HUD binds
script values, so the script copies what the HUD shows. That copy is one tick
behind.

## Declaration and build

- `id` is the stable name in saves and replays. `scenes` lists where the
  module runs. Modules run in the order of `game.toml`. A scene can set another
  order with `"module_order": ["b", "a"]`, which names each of its modules once.
  Nothing scans the file system for modules, and an undeclared crate never enters
  a player.
- `rgine modules build` writes a small Cargo workspace to `.rgine/modules/` and
  compiles the declared crates with the engine checkout that the project uses.
  Without `--target`, it makes the program that `validate`, `test`, `capture`,
  `profile`, `soak` and `mcp` hand over to. With `--target`, it makes the player
  of that target with the engine's own build script. The engine checkout stays
  unchanged. The folder can take several gigabytes and is safe to remove.
- Modules are linked statically. Version 1 has no dynamic libraries, downloaded
  code or plugin discovery.
- Each program carries the hash of its modules, of the game crates that they use
  and of the lock file, and the test runner also carries the engine revision. A
  command stops when any of them changed after the build and names the build
  command. A module is never skipped.
- `rgine.modules.lock` pins every crate in the game's programs. Commit it.
  Crates that the engine uses always have the engine's versions, so the file
  also changes after an engine update.
- A crate can depend on other crates in the game by `path`, and on published
  crates. Paths outside the game and symbolic links are rejected. Every
  published crate passes the [license check](architecture.md#dependency-licenses)
  and appears in the notices of the package.
- A release export needs the exact engine pin, and `game.toml`,
  `rgine.modules.lock` and all module sources in a clean Git commit of the game.
  The export report and the symbol archive keep the source hashes and that
  commit. The package lists only ID, interface and state version.
- A [console port](architecture.md#closed-platforms) can link the same crates
  through its private toolchain. No console toolchain has built the engine yet.

Cargo builds outside `.rgine/modules` do not know the pinned interface crate. For
`cargo test` or an editor, add this to `.cargo/config.toml`, and keep the file
out of Git because the path differs between computers:

```toml
[patch.crates-io]
rgine-module-api = { path = "/path/to/rgine/crates/module-api" }
```

## Interface and tick

```rust
trait GameModuleV1 {
    fn update(&self, input: TickInputV1, state: StateV1)
        -> Result<TickOutputV1, ModuleErrorV1>;
    fn migrate(&self, from_version: u32, saved: StateV1)
        -> Result<StateV1, ModuleErrorV1>;
}
```

`TickInputV1` has the tick, the phase (`Enter`, `Reload` or `Step`), the scene,
the controls of all players together and of each player, the stable IDs of the
scene's entities, a random stream and what the capabilities add. Its random
stream depends only on the session seed, module, phase and tick. It has no clock,
path, screen size, locale, GPU handle or engine reference.

| Capability | Adds |
| --- | --- |
| `scene-state` | Reads the state of the scene script |
| `poses` | Reads the poses of movable entities |
| `checkpoint` | Can request a save |
| `presentation` | Can set the pose of a movable entity, the camera and one sound |

A capability is denied unless the module declares it. A build fails with the
module, the capability and the target when the target does not provide it. In
version 1 all targets provide the same four.

One tick is one transaction:

1. Every module and then the scene script read the values that the last tick
   committed. No participant sees the results of another one in the same tick.
2. The engine checks the outputs. Two participants cannot set the same pose, the
   camera or a sound in one tick, so their order never decides a result.
3. Everything commits together, or nothing does. After a rejected tick the
   states, the save and the presentation are those of the tick before.

In a scene with a [`view` function](architecture.md#match-state-and-view), a
module cannot set the camera or a sound, because these differ between players.
When a tick leaves the scene, requests for poses, camera and sound are dropped.
A module's state outlives the scene, and the module continues with it in the next
scene that lists it. Modules do not run while the game is suspended.

Fixed limits reject a tick the same way on every device:

| Limit | Value |
| --- | --- |
| Modules in a game | 32 |
| State of one module | 64 KiB of JSON, 32 nested levels |
| Commands of one module in a tick | 256 |
| Whole numbers | up to 2^53 − 1, as a browser save keeps them |

The engine stores a decimal without a fraction, such as `2.0`, as the whole
number `2`, because a save returns it like that. Read it with `state.number`.

A module must be a function of its input and state. Do not read clocks, files,
threads or the network, and keep nothing in statics or cells. Use `Map` and `Set`
from the crate in place of `HashMap`, whose order varies, and `math` in place of
`f32::sin` and similar functions, whose last digits differ between systems.

`rgine profile` reports `modules` with the time, largest state and command count
of each module, and `moduleUpdateUs` for all of them. Limit the latter with
[`max_module_update_p95_us`](architecture.md#performance-budgets). Time varies
between devices, so it never decides a tick. The engine cannot interrupt a module
that does not return.

## Failures

| Failure | Result |
| --- | --- |
| Returned `ModuleErrorV1`, invalid output, exceeded limit, failed migration | `RG-MODULE` with module, phase and reason. The tick is dropped and play can continue. |
| Panic on a native target | `RG-PANIC` with module, phase and source line. The engine catches it at the module boundary and drops the tick. The session cannot continue. |
| Panic in the browser | `RG-PANIC` with the source line. WebAssembly cannot unwind here, so the whole player stops. |

After a panic the error window offers restart and quit, and the last save is
still there. A panic is a defect, so return a `ModuleErrorV1` for expected cases.
Paths in messages start with `/game` in place of the folder on your computer.

## Saves and replays

- A checkpoint holds `modules.ID` with `interface`, `version` and `state` beside
  the fields of the scene script. The script cannot use the field `modules` in
  these games, and does not see it in `event.input.saved`.
- A save that a module requests keeps the script's part of the previous
  checkpoint.
- Raise `state_version` in `game.toml` and in the crate when the shape of the
  state changes, and convert older states in `migrate`. The engine calls it once
  before the tick that reads the save.
- A save from a newer version, with another interface or for a module that the
  game no longer has is rejected and stays on disk. A module that the save does
  not mention starts empty, so an update can add a module.
- Snapshots contain `modules` and `moduleDigest`. The digest covers the state and
  commands of every module call so far, so equal digests mean that every tick
  was equal. Test reports list the module set with source hashes.
- Scripts, scenes and HUDs still reload live. A changed module needs a new build
  and a restarted session.

## Security

A module is compiled into the player and runs with all of its rights.
Capabilities keep the interface small, but they do not sandbox Rust code or its
dependencies. Use only code that you trust, and keep secrets out of it. Mods from
other people need a separate design with real isolation.

## Test fixture

[fixtures/modules](../fixtures/modules/game.toml) is the engine's own example. Its
`counter` counts and saves, its `probe` computes with the engine's math and
random numbers and fails on request, and its `idle` crate is not declared, so no
package may contain it. Run it with:

```sh
python3 tools/test-modules.py                   # test runner
python3 tools/test-modules.py --web --desktop   # and the players
```
