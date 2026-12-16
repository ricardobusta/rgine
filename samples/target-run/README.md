# Target Run

A small first-person action sample for the fixed-tick gameplay contract. Aim at
three target slots, fire through a cooldown, let disabled slots return on their
scheduled ticks, pause the simulation, retry a round, and keep a versioned best
score across browser reloads. Target geometry stays authored in the scene; the
script reuses those stable entities instead of creating a new object per hit.

Run the standalone checks from the engine checkout:

```sh
target/debug/rgine --project samples/target-run validate
target/debug/rgine --project samples/target-run test --scenario aiming
target/debug/rgine --project samples/target-run test --scenario combat
target/debug/rgine --project samples/target-run test --scenario pause_retry
target/debug/rgine --project samples/target-run test --scenario save_restore
target/debug/rgine --project samples/target-run profile --scenario combat --warmup 3 --frames 120
```

The browser probe checks aim/fire input, pause behavior, reload persistence and
retry on WebGPU and WebGL2. It uses no external service, credentials, or
third-party game content. The minimal workload validates gameplay behavior; it
does not represent a production combat, animation, or performance benchmark.
