# Rgine Gallery

One project with six engine samples behind a menu. Use it to try the engine and
check features together, including scene changes, saves and asset release from
one sample to the next. All content is original to the engine.

From the engine checkout, build once and open the URL printed by preview.

```sh
tools/cargo build --locked -p rgine
tools/build-web
target/debug/rgine --project samples/gallery preview --port 8731
```

Click a card or press its number. **Escape** or the **Menu** button returns to
the menu. If the browser captured the mouse, the first Escape releases it.

| Key | Sample | Scenes | Replays |
| --- | --- | --- | --- |
| 1 | [Sunwake](game/sunwake/README.md), exploration with sound and a saved crossing | `sunwake-title`, `court`, `sunrise` | `crossing`, `resume` |
| 2 | [Signal Vault](game/signal-vault/README.md), an ordered puzzle with a moving gate | `vault-title`, `vault`, `vault-complete` | `escape` |
| 3 | [Target Run](game/target-run/README.md), aiming, cooldowns and a best score | `range` | `aiming`, `combat`, `pause_retry`, `save_restore` |
| 4 | [Pocket Orchard](game/pocket-orchard/README.md), offline progress and fake services | `orchard` | `growth`, `offline`, `provider`, `clock_rollback`, `save_migration` |
| 5 | [Verdant Reach](game/verdant-walk/README.md), full-resolution lighting and water | `meadow` | `walk` |
| 6 | [Instance Grid](game/instance-grid/README.md), 256 instanced moving meshes | `field` | `field`, `controls` |

The `tour` replay opens every sample in turn. It checks that the menu keeps one
live asset after each visit and that saved progress survives the other samples.

```sh
target/debug/rgine --project samples/gallery test --scenario tour
python3 tools/test-native-stream.py --quick --project samples/gallery
```

## Folders

Each sample has its own folder in `game/` with its code, assets, replays and
notes. Inside it, files are grouped by type.

```text
game.toml          IDs and paths of every sample
game/
  menu/            the menu and the tour replay
  shared/          code and assets used by more than one sample
  sunwake/
    README.md      controls, notes and commands
    scenes/  scripts/  ui/  prefabs/  tests/
    assets/        models/, audio/, textures/
    source/        generators and original images
  signal-vault/  target-run/  pocket-orchard/  verdant-walk/  instance-grid/
.rgine/            builds, exports, captures and caches, ignored
```

No file is used by two samples yet, so `shared/` does not exist. Create it with
the same type folders when one is. This is the
[layout for several small games](../../docs/architecture.md#recommended-project-layout).

## Saves

The engine stores one checkpoint per project and delivers it to the entry scene.
The menu receives it as `{"version":1,"games":{...}}` and passes the records on
in `state.saves`. A sample changes only its own record: `sunwake`, `target_run`
or `orchard`. The menu rejects the whole checkpoint if any record is newer than
its sample supports, so an unsupported save is never overwritten.

## Add a sample

1. Put its files in `game/NAME/`, and files it shares with another sample in
   `game/shared/`.
2. Register its scenes, assets and replays in `game.toml`. IDs are shared by the
   whole project, so add the sample's name if one is taken.
3. Add its first scene to `game/menu/scripts/menu.rhai`, a card to `game/menu/ui/menu.html`
   and its number to `actions`.
4. Handle `Escape` in each script, return to `menu` and keep `state.saves`.
5. Start each replay with the menu action. A replay cannot choose its scene.
   Add a visit to `tour`.

## Pocket Arcade is separate

[Pocket Arcade](../arcade/README.md) needs the `[pixel]` grid, which applies to
the whole project. Adding it here would draw the other samples at 256 × 224. It
can move once the engine supports [view styles](../../docs/architecture.md#view-styles)
per camera ([M2.34](../../docs/checklist.md)).
