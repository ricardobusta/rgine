# Gallery sound catalog

The 64 effects below were made for the gallery with OpenAI Sound. Each link
opens the mono 32 kHz PCM16 WAV used by the player. These are edited game
assets. We isolated individual takes, trimmed and faded the edges, balanced
levels and combined layers such as the cork and its impact. The level and
mesh generators do not rewrite audio. See the [17 music loops](audio.md)
for scores, gain settings and a description of the action in each game.

## Find a sound

Use the **script ID** in Rhai. If it differs from the file ID, it names a
group of takes in [game.toml](game.toml). Scene IDs below show which
scenes load each file. A base name includes its numbered levels and
`city` includes all three shifts. Lengths are rounded to milliseconds.

| WAV asset | Script ID | ms | What to hear | Scenes |
| --- | --- | ---: | --- | --- |
| [orchard-pick-a](game/pocket-orchard/assets/audio/orchard-pick-a.wav) | `orchard-pick` | 1210 | Stem snap and leaf rustle with a soft basket tap | orchard |
| [orchard-pick-b](game/pocket-orchard/assets/audio/orchard-pick-b.wav) | `orchard-pick` | 1084 | Stem snap and leaf rustle with a soft basket tap | orchard |
| [orchard-pick-c](game/pocket-orchard/assets/audio/orchard-pick-c.wav) | `orchard-pick` | 1250 | Stem snap and leaf rustle with a soft basket tap | orchard |
| [plant-seed](game/pocket-orchard/assets/audio/plant-seed.wav) | `plant-seed` | 1050 | Short soil scrape and pat | orchard |
| [sale](game/pocket-orchard/assets/audio/sale.wav) | `sale` | 740 | Loose coins dropping into the till | orchard |
| [water-sound](game/shared/assets/audio/water.wav) | `water-plot` | 1180 | Water patter on soil, sustained pour | orchard |
| [water-short](game/pocket-orchard/assets/audio/water-short.wav) | `water-plot` | 920 | Second, lighter pour | orchard |
| [caw](game/shared/assets/audio/caw.wav) | `caw` | 668 | Crow warning and takeoff | orchard |
| [falls](game/verdant-walk/assets/audio/falls.wav) | `falls` | 5000 | Close waterfall splashing over stones | meadow |
| [menu-back](game/menu/assets/audio/menu-back.wav) | `menu-back` | 637 | Muted wooden return tap | menu |
| [menu-tick](game/menu/assets/audio/menu-tick.wav) | `menu-tick` | 129 | Single muted selection click | menu |
| [turn](game/shared/assets/audio/turn.wav) | `turn` | 446 | Brass ratchet detent | settings, hall, court, orchard, command |
| [relay](game/rush-hour/assets/audio/relay.wav) | `relay` | 462 | Signal relay click | city |
| [whistle](game/shared/assets/audio/whistle.wav) | `whistle` | 1230 | Short referee whistle for shift start | city |
| [horn](game/shared/assets/audio/horn.wav) | `horn` | 453 | Single traffic horn | city |
| [siren](game/shared/assets/audio/siren.wav) | `siren` | 1443 | Passing ambulance | city |
| [chime](game/sunwake/assets/audio/chime.wav) | `chime` | 1757 | Three ascending glass notes for the artifact | hall, court |
| [awaken](game/sunwake/assets/audio/awaken.wav) | `awaken` | 1321 | Plucked strings and bright ringing victory flourish | sunrise, range, orchard, city, aim, grove, isles, depths |
| [coin-sound](game/shared/assets/audio/coin.wav) | `coin-sound` | 338 | Small brass pickup ping | city, jump, quest, leap, kart, grove, isles, depths |
| [light-sound](game/shared/assets/audio/light.wav) | `light-sound` | 1310 | Bright glass reward | all arcade |
| [pop](game/pocket-arcade/assets/audio/pop.wav) | `pop` | 433 | Short double wooden tick | all arcade |
| [clear](game/pocket-arcade/assets/audio/clear.wav) | `clear` | 1065 | Quick plucked level finish | all arcade |
| [oops](game/shared/assets/audio/oops.wav) | `oops` | 660 | Two low hollow knocks for an error or collision | orchard, city, jump, aim, command, drive, quest, leap, kart, grove, isles, depths |
| [hop](game/shared/assets/audio/hop.wav) | `hop` | 597 | Soft paw push-off | jump, leap, isles |
| [boing](game/shared/assets/audio/boing.wav) | `boing` | 650 | Metal board twang | jump, leap, isles |
| [grass-a](game/shared/assets/audio/grass-a.wav) | `grass-step` | 561 | Footfall in grass and loose earth | meadow, isles |
| [grass-b](game/shared/assets/audio/grass-b.wav) | `grass-step` | 650 | Footfall in grass and loose earth | meadow, isles |
| [grass-c](game/shared/assets/audio/grass-c.wav) | `grass-step` | 469 | Footfall in grass and loose earth | meadow, isles |
| [wick-one](game/lantern-isles/assets/audio/wick-one.wav) | `wick-one` | 973 | Wick catching with a rising lantern bell | isles |
| [wick-two](game/lantern-isles/assets/audio/wick-two.wav) | `wick-two` | 796 | Wick catching with a rising lantern bell | isles |
| [wick-three](game/lantern-isles/assets/audio/wick-three.wav) | `wick-three` | 677 | Wick catching with a rising lantern bell | isles |
| [wood](game/shared/assets/audio/wood.wav) | `wood` | 304 | Hard wooden tap | quest, leap, isles |
| [splat](game/shared/assets/audio/splat.wav) | `splat` | 334 | Wet slap on a soft target | jump, aim, command, quest, grove, depths |
| [door](game/shared/assets/audio/door.wav) | `door` | 1164 | Heavy sliding steel gate | aim, quest, grove, depths |
| [boom](game/shared/assets/audio/boom.wav) | `boom` | 1407 | Low rumbling impact and debris | aim, quest, grove, depths |
| [shot](game/shared/assets/audio/shot.wav) | `shot` | 306 | Quick projectile snap | aim, command, quest, grove |
| [blast](game/shared/assets/audio/blast.wav) | `blast` | 661 | Scatter blast with heavy low impact | depths |
| [zap](game/shared/assets/audio/zap.wav) | `zap` | 588 | Compressed air launch | aim, depths |
| [key-ring](game/shared/assets/audio/key-ring.wav) | `key-ring` | 1261 | Metal keys rattling on a ring | quest, grove, depths |
| [bolt-a](game/ember-depths/assets/audio/bolt-a.wav) | `bolt-fire` | 334 | Single bolt mechanism with a low impact | depths |
| [bolt-b](game/ember-depths/assets/audio/bolt-b.wav) | `bolt-fire` | 339 | Single bolt mechanism with a low impact | depths |
| [bolt-hit](game/ember-depths/assets/audio/bolt-hit.wav) | `bolt-hit` | 334 | Bolt crack followed by a target strike | depths |
| [lift](game/ember-depths/assets/audio/lift.wav) | `lift` | 1594 | Motor brake and metal latch | depths |
| [range-miss-a](game/target-run/assets/audio/range-miss-a.wav) | `range-miss` | 185 | Cork launcher only | range |
| [range-hit-a](game/target-run/assets/audio/range-hit-a.wav) | `range-hit` | 268 | Cork and padded target impact | range |
| [range-board-a](game/target-run/assets/audio/range-board-a.wav) | `range-board` | 299 | Cork and hollow plank knock | range |
| [range-miss-b](game/target-run/assets/audio/range-miss-b.wav) | `range-miss` | 174 | Cork launcher only | range |
| [range-hit-b](game/target-run/assets/audio/range-hit-b.wav) | `range-hit` | 249 | Cork and padded target impact | range |
| [range-board-b](game/target-run/assets/audio/range-board-b.wav) | `range-board` | 305 | Cork and hollow plank knock | range |
| [range-bell](game/target-run/assets/audio/range-bell.wav) | `range-bell` | 781 | Cork pop with a brass bullseye bell | range |
| [range-owl](game/target-run/assets/audio/range-owl.wav) | `range-owl` | 1354 | Cork pop followed by startled wings | range |
| [splash](game/pocket-arcade/assets/audio/splash.wav) | `splash` | 916 | Splash and scattered drops | push, drive |
| [crate-slide](game/pocket-arcade/assets/audio/crate-slide.wav) | `crate-slide` | 578 | Dragging wood with a solid stop | push |
| [shatter](game/pocket-arcade/assets/audio/shatter.wav) | `shatter` | 633 | Brittle glass breaking | aim |
| [crumble](game/pocket-arcade/assets/audio/crumble.wav) | `crumble` | 1007 | Stone fragments falling | leap |
| [march](game/pocket-arcade/assets/audio/march.wav) | `march` | 583 | Two quick boots marching | command |
| [swing](game/pocket-arcade/assets/audio/swing.wav) | `swing` | 406 | Single blade swing | quest, grove |
| [spin](game/pocket-arcade/assets/audio/spin.wav) | `spin` | 690 | Longer spinning sweep | grove |
| [count-in](game/pocket-arcade/assets/audio/count-in.wav) | `count-in` | 145 | Mechanical starter click | drive, kart |
| [race-start](game/pocket-arcade/assets/audio/race-start.wav) | `race-start` | 1134 | Flag and engine kick | drive, kart |
| [rev](game/pocket-arcade/assets/audio/rev.wav) | `rev` | 1783 | Motor acceleration burst | drive, kart |
| [skid](game/pocket-arcade/assets/audio/skid.wav) | `skid` | 1478 | Tire squeal | drive, kart |
| [suspension](game/pocket-arcade/assets/audio/suspension.wav) | `suspension` | 1869 | Heavy landing with gravel scatter | kart |
| [lap](game/pocket-arcade/assets/audio/lap.wav) | `lap` | 711 | Bell marks a lap | drive, kart |

## Replace or reuse an effect

1. Check the scene column for other users of the clip. To replace it for
   every consumer, swap the WAV in place or update its path in the existing
   `[assets]` table. Keep the asset ID. For example, `coin-sound` points to
   `coin.wav`. Changing it affects both pickups and ambulance rewards.
2. To use it elsewhere, add the clip IDs to the destination scene's
   `required` list and use the script ID in its `sound` field. Edit the
   level generator too when it owns the scene. When sharing files across
   games, put them under `game/shared/assets/audio/` and update the path once.
3. For a different project, copy the WAVs, manifest entries, cue table if
   present, dependencies and any applicable credits. Update this catalog
   when you change a sound. Keep test paths aligned if moving clips.

## Give one action its own sound

The orchard uses `orchard-pick` for individual and bulk harvests. The
[script](game/pocket-orchard/scripts/orchard.rhai) requests one cue per
action. The [scene generator](game/pocket-orchard/source/level.py)
declares three WAV assets for that cue. Here is the existing entry in
[game.toml](game.toml).

```toml
[audio_cues.orchard-pick]
clips = ["orchard-pick-a", "orchard-pick-b", "orchard-pick-c"]
volume = [0.78, 0.86]
pitch = [0.98, 1.02]
```

To change only the bulk harvest, create a new cue with its own ID and
change the assignment inside the `claim` branch. It can share recordings
with the current cue. Declare any new files in the manifest and the scene.
Replay snapshots report the selected clip as `sound` and its gain and pitch
as `soundPlayback`. See [cue variation](../../docs/architecture.md#audio-cue-variation).

## Change a score

Each [scene score](audio.md#score-and-cue-sheet) is a single WAV. Edit
the existing path under `[assets]` to replace a whole game's music. To
adjust the level in one scene, edit its top-level `music` object, for
example `"music": {"asset": "music-orchard", "gain": 0.2}`. Match the
generator when applicable. The [music player](../../docs/architecture.md#scene-music)
requires the asset automatically and loops the entire file. Trim silence
and blend the tail into the opening before export.

Run these checks from the engine root after an orchard edit. The
[gallery guide](README.md) lists the other replay names.

```sh
target/debug/rgine --project samples/gallery test --scenario growth
target/debug/rgine --project samples/gallery test --scenario fair --target web
target/debug/rgine --project samples/gallery test --scenario tour
target/debug/rgine --project samples/gallery preview --port 8731
```
