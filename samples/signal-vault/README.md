# Signal Vault

A small first-person puzzle with an ordered inventory and a moving gate.
Recover the pilot key and then the relay key. Use both at the gate, wait for
it to lift, then reach the relay to restore the signal.

From the engine checkout, build the CLI and browser player and run preview.

```sh
tools/cargo build --locked -p rgine
tools/build-web
target/debug/rgine --project samples/signal-vault preview
```

Use WASD to move and E to interact. Click the canvas to capture the mouse
if you want to look around and press Escape to release it. The on-screen
arrows and Use button operate the puzzle without pointer lock. R returns
to the title. The keys and gate reset on a new run.

The [escape replay](escape.json) checks the wrong pickup order, the key
inventory, the gate blocking movement halfway through its lift, the open
passage, completion and reset.

```sh
target/debug/rgine --project samples/signal-vault test --scenario escape
python3 samples/signal-vault/generate.py --check
```

See the [conversion report](report.md) for the original layout, generated
outputs and mapping choices.
