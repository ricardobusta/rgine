# Rgine Gallery

One project with sixteen games behind a menu. Use it to
try the engine and check features together, including scene changes, saves and
asset release from one game to the next. All content is original to the engine.

Browse the [17 music loops](audio.md) and [64 sound effects](sounds.md)
to listen, replace a WAV or reuse a cue. In the browser, press an arrow
key to hear the menu theme or select a game to start its music.

From the engine checkout, build once and open the URL printed by preview.

```sh
tools/cargo build --locked -p rgine
tools/build-web
target/debug/rgine --project samples/gallery preview --port 8731
```

The menu shows every cover in one grid. Choose a tag such as **2D**, **3D**,
**Puzzle** or **Racing** to narrow it; choose the same tag or **All** to show
every game again. Click a cover to play it, or choose with the arrow keys and
press **Enter**. The keys 1 to 7 open the larger games at once.
**Escape** or the **Menu** button returns to the menu. If the browser captured
the mouse, the first Escape releases it.

The **Settings** button opens a screen with the list of languages. The choice
stays after a restart.

| Key | Game | Scenes | Replays |
| --- | --- | --- | --- |
| 1 | [Sunwake](game/sunwake/README.md), light puzzles, exploration and a saved crossing | `sunwake-title`, `hall`, `court`, `sunrise` | `crossing`, `resume`, `first_save` |
| 2 | [Target Run](game/target-run/README.md), a shooting stall with moving monsters | `range` | `round`, `blocked`, `pause_retry`, `save_restore` |
| 3 | [Lantern Isles](game/lantern-isles/README.md), a 3D platformer with a pixel-perfect map | `isles` | `finish` |
| 4 | [Rush Hour](game/rush-hour/README.md), run the lights of a crossing with up to 4,232 people | `city`, `city-noon`, `city-evening` | `traffic`, `evening`, `gridlock` |
| 5 | [Verdant Reach](game/verdant-walk/README.md), the graphics benchmark | `meadow` | `walk` |
| 6 | [Pocket Orchard](game/pocket-orchard/README.md), a small island with trees to tend, offline growth and fake services | `orchard` | `growth`, `fair`, `offline`, `provider`, `clock_rollback`, `save_migration` |
| 7 | [Ember Depths](game/ember-depths/README.md), a fast shooter with three keys, three guns and enemies that fight back | `depths` | `escape`, `fallen` |
| — | [Pocket Arcade](game/pocket-arcade/README.md), nine small games with levels on a pixel grid | one per game, or one per level in Prism Rush, Sky Steps and Grove Quest | `arcade_migration` and one per game |

The `filters` replay checks tag selection, visible covers and navigation. The
`tour` replay moves through the menu and opens several games in turn. It
checks that the menu returns to the same live assets after each visit and that
saved progress survives the other games.

```sh
target/debug/rgine --project samples/gallery test --scenario tour
python3 tools/test-native-stream.py --quick --project samples/gallery
```

## Folders

Each game has its own folder in `game/` with its code, assets, replays and
notes. Inside it, files are grouped by type.

```text
game.toml          IDs and paths of every game
game/
  menu/            the menu, its covers, the settings and the tour replay
  shared/          code and assets used by more than one game
  sunwake/
    README.md      controls, notes and commands
    scenes/  scripts/  ui/  prefabs/  tests/
    assets/        models/, audio/, textures/
    source/        generators and original images
  target-run/  lantern-isles/  rush-hour/  verdant-walk/  pocket-orchard/
  ember-depths/  pocket-arcade/
.rgine/            builds, exports, captures and caches, ignored
```

This is the [layout for several small games](../../docs/architecture.md#recommended-project-layout).

The meshes in Ember Depths, Lantern Isles, Pocket Orchard, Rush Hour, Target Run and the new parts
of Sunwake come from each game's `source/placeholders.py` and the shared
[mesh builder](game/shared/source/shapes.py). Most covers are captures of the games.

## Saves

The engine stores one checkpoint per project and delivers it to the entry scene.
The menu receives it as `{"version":1,"games":{...}}` and passes the records on
in `state.saves`. A game changes only its own record: `sunwake`, `target_run`,
`lantern_isles`, `rush_hour`, `ember_depths`, `orchard` or `arcade`. The menu rejects the whole checkpoint if
any record is newer than its game supports, so an unsupported save is never
overwritten.

## Add a game

1. Put its files in `game/NAME/`, and files it shares with another game in
   `game/shared/`.
2. Register its scenes, assets and replays in `game.toml`. IDs are shared by the
   whole project, so add the game's name if one is taken.
3. Add its first scene and tags to `game/menu/scripts/menu.rhai`, a cover and
   its texts to `game/menu/ui/menu.html` and its action to `actions`. Each
   tag button needs a declared action and a visible match in the grid.
4. Handle `Escape` in each script, return to `menu` and keep `state.saves`.
5. Start each replay with the menu action. A replay cannot choose its scene.
   Add a visit to `tour`.
