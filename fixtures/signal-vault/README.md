# Signal Vault

A small first-person puzzle with an ordered inventory and a moving gate.
Recover the pilot key and then the relay key. Use both at the gate, wait for
it to lift, then reach the relay to restore the signal.

From the engine checkout, build the CLI and browser player and run preview.

```sh
tools/cargo build --locked -p rgine
tools/build-web
target/debug/rgine --project fixtures/signal-vault preview
```

Choose **Signal Vault** in the menu. Use WASD to move and E to interact. Click the canvas to capture the mouse
if you want to look around and press Escape to release it. Escape without capture returns to the menu. The on-screen
arrows and Use button operate the puzzle without pointer lock. R returns
to the title. The keys and gate reset on a new run.

The [escape replay](tests/escape.json) checks the wrong pickup order, the key
inventory, the gate blocking movement halfway through its lift, the open
passage, completion and reset.

```sh
target/debug/rgine --project fixtures/signal-vault test --scenario escape
python3 fixtures/signal-vault/source/generate.py --check
```

See the [conversion report](report.md) for the original layout, generated
outputs and mapping choices.
