# Pocket Orchard

A tiny time-based progression sample. It earns a harvest while open or away,
caps storage, lets the player claim and upgrade, and includes deterministic fake
reward-provider outcomes and fake review-prompt callbacks. The HUD shows the
last provider diagnostic. It uses no external services or credentials.

Run the authored scenarios from the engine checkout:

```sh
target/debug/rgine --project samples/gallery validate
target/debug/rgine --project samples/gallery test --scenario growth
target/debug/rgine --project samples/gallery test --scenario offline
target/debug/rgine --project samples/gallery test --scenario provider
target/debug/rgine --project samples/gallery profile --scenario growth --warmup 3 --frames 120
```

The scenarios supply calendar time directly, so large elapsed periods run in a
few simulation steps and clock rollback is reproducible. Browser progress is
stored in the `orchard` record of the [gallery checkpoint](../../README.md#saves). The fake provider buttons
exercise accepted, confirmed, cancelled, failed and unavailable outcomes.
Select **Request**, then **Accept** and **Confirm** to grant credit. The replay
also tries early, stale and repeated confirmations to verify that each accepted
attempt grants credit at most once. The packaged browser test restores the
credited balance after reloading.

The sample is a rules and save-workflow probe, not a mobile performance result.
It does not yet represent an instanced rendering workload or replace a sustained
physical-device run.
