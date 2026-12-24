# Rush Hour

You run the lights of one busy crossing. Open it with **4** in the gallery menu.
Choose who may go: Harbor Street, Garden Avenue or the people. The five marks on
each button show how impatient that side is. Whoever waits too long complains,
and three complaints end the shift. Finish without a complaint for three stars.

| Shift | What is new |
| --- | --- |
| Morning | Light traffic, to learn the lights |
| Midday | More cars and people, and ambulances that must not wait |
| Evening | The city after a match, with 4,000 people on the pavements |

| Input | Action |
| --- | --- |
| 1, 2, 3 or the buttons | Let Harbor Street, Garden Avenue or the people go |
| A, D or drag | Turn the view |
| W, S or drag | Zoom |
| P | Pause |

A light turns green only when the crossing is empty, so every change costs a
moment. People who start to cross always finish. A bus moves 30 people and grows
impatient faster than a car. The best result and the stars of each shift are
saved, and a finished shift opens the next one.

It is the engine's sample for [crowds](../../../../docs/architecture.md#crowds).
The scenes list walking paths, eight kinds of people and their meshes. The
engine places every figure from its index and one clock, and draws figures that
share a mesh together. [city.rhai](scripts/city.rhai) moves the cars and only sets
the number of people and the clock of the crossing groups, so its cost does not
grow with the crowd. Far figures use simpler meshes.

| Crowd | Figures | Moves |
| --- | --- | --- |
| `strollers` | 1,000, 2,000 or 4,000 | Always, around the blocks |
| `plaza` | 40 | Always, in the square |
| `crossers`, `diagonal` | 144 and 48 in groups | While the people cross |

```sh
target/debug/rgine --project samples/gallery test --scenario traffic
target/debug/rgine --project samples/gallery test --scenario evening
target/debug/rgine --project samples/gallery test --scenario gridlock
target/debug/rgine --project samples/gallery profile --scenario evening --warmup 5 --frames 60 --render
python3 samples/gallery/game/rush-hour/source/placeholders.py
python3 samples/gallery/game/rush-hour/source/level.py
```

`traffic` plays the morning shift to three stars, `evening` finishes the last
shift from a save, and `gridlock` pauses, loses and starts again.
[placeholders.py](source/placeholders.py) builds the meshes.
[level.py](source/level.py) writes the traffic and the light of the three scenes.
Mobile devices have not been measured.
